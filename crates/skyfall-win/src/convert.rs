//! Files into other kinds of files, with what the PC has: Windows itself for PDF pages, text and pictures, Office for its own files.
use crate::{apps::take, files, win};
use anyhow::{Context, Result, bail, ensure};
use skyfall_core::{FileKind, Permit, clean_path as clean};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicU32, Ordering::SeqCst}, mpsc::RecvTimeoutError},
    time::{Duration, Instant},
};
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Storage::Streams::IRandomAccessStream,
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        Storage::{FileSystem::WIN32_FIND_DATAW, IndexServer::*},
        System::{
            Com::*,
            Diagnostics::ToolHelp::*,
            Ole::DISPID_PROPERTYPUT,
            Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
            Variant::VARIANT,
            WinRT::CreateRandomAccessStreamOnFile,
        },
        UI::{Shell::{PropertiesSystem::IInitializeWithStream, *}, WindowsAndMessaging::FindWindowExW},
    },
    core::{BSTR, GUID, HSTRING, Interface, PCWSTR, PWSTR, w},
};

/// Longer than any file of a sensible size takes.
const OFFICE_TAKES: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source { Pdf, Word, Excel, PowerPoint, Picture }

fn source(p: &Path) -> Option<Source> {
    Some(match ending(p).as_str() {
        "pdf" => Source::Pdf,
        "docx" | "doc" | "docm" | "rtf" | "odt" => Source::Word,
        "xlsx" | "xls" | "xlsm" | "xlsb" | "csv" | "ods" => Source::Excel,
        "pptx" | "ppt" | "pptm" | "ppsx" | "odp" => Source::PowerPoint,
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "heic" | "jfif" => Source::Picture,
        _ => return None,
    })
}
fn ending(p: &Path) -> String { p.extension().unwrap_or_default().to_string_lossy().to_lowercase() }
fn name(p: &Path) -> String { p.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// A folder of its own for what is not finished yet.
struct Workshop(PathBuf);
impl Workshop {
    fn new() -> Result<Self> {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("skyjet-convert-{}-{}", std::process::id(), N.fetch_add(1, SeqCst)));
        std::fs::create_dir_all(&d)?;
        Ok(Self(d))
    }
}
impl Drop for Workshop { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// Makes `to` out of each of these files, several pictures into one PDF. New files beside the originals; nothing is replaced.
pub fn convert(paths: &[String], to: FileKind, permit: &Permit) -> Result<(String, Vec<PathBuf>)> {
    let paths = paths.iter().map(|p| newest(&clean(p)?)).collect::<Result<Vec<_>>>()?;
    for p in &paths {
        ensure!(p.is_file(), "{} does not exist", p.display());
        ensure!(ending(p) != to.ending() && !(to == FileKind::Jpg && ending(p) == "jpeg"), "{} is a {} file already", name(p), to.ending());
    }
    permit.check()?;
    let together = to == FileKind::Pdf && paths.iter().all(|p| source(p) == Some(Source::Picture));
    let (mut made, mut notes) = (vec![], vec![]);
    for group in if together { vec![&paths[..]] } else { paths.chunks(1).collect() } {
        let (file, note) = one(group, to, permit)?;
        notes.push(format!("Made {} from {}{note}", file.display(), group.iter().map(|p| name(p)).collect::<Vec<_>>().join(", ")));
        made.push(file);
    }
    Ok((notes.join("\n"), made))
}

/// "C:\Downloads\*.pdf" is the newest PDF there.
fn newest(p: &Path) -> Result<PathBuf> {
    if p.file_stem().is_none_or(|s| s != "*") { return Ok(p.into()); }
    let dir = p.parent().context("no folder")?;
    let when = |p: &Path| p.metadata().ok().filter(|m| m.is_file()).and_then(|m| m.modified().ok().max(m.created().ok()));
    std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?.flatten().map(|e| e.path())
        .filter(|f| ending(f) == ending(p) && !name(f).starts_with("~$")).filter_map(|f| Some((when(&f)?, f))).max().map(|(_, f)| f)
        .with_context(|| format!("there is no {} file in {}", ending(p), dir.display()))
}

/// Writes under the first name that is free.
fn keep(beside: &Path, to: &str, bytes: &[u8]) -> Result<PathBuf> {
    let p = free(beside, to, |p| std::fs::File::create_new(p).and_then(|mut f| std::io::Write::write_all(&mut f, bytes)))?;
    ensure!(p.metadata()?.len() == bytes.len() as u64, "{} was not written completely", p.display());
    Ok(p)
}
fn free(beside: &Path, ending: &str, make: impl Fn(&Path) -> std::io::Result<()>) -> Result<PathBuf> {
    let (dir, stem) = (beside.parent().context("no folder")?, beside.file_stem().unwrap_or_default().to_string_lossy());
    let mut n = 1;
    loop {
        let p = dir.join(format!("{stem}{}{ending}", if n == 1 { String::new() } else { format!(" ({n})") }));
        match make(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e).with_context(|| format!("cannot write to {}", dir.display())),
        }
    }
}

fn one(from: &[PathBuf], to: FileKind, permit: &Permit) -> Result<(PathBuf, &'static str)> {
    let first = &from[0];
    let dot = format!(".{}", to.ending());
    let kind = source(first);
    // Later versions of these are zip files. One that is not has a password, and Office would ask for it.
    if matches!(ending(first).as_str(), "docx" | "xlsx" | "pptx") { ensure!(head(first)?.starts_with(b"PK"), "{} is damaged or has a password", name(first)); }
    match (kind, to) {
        (Some(Source::Picture), FileKind::Pdf) => {
            let (from, permit, beside) = (from.to_vec(), permit.clone(), first.clone());
            let bytes = crate::timed(Duration::MAX, "", move || {
                let _sta = crate::sta()?;
                let pages = from.iter().map(|p| { permit.check()?; let (w, h, px) = picture(p)?; Ok((w, h, jpeg(w, h, px)?)) }).collect::<Result<Vec<_>>>()?;
                Ok(pdf(&pages))
            })?;
            Ok((keep(&beside, &dot, &bytes)?, ""))
        }
        (Some(Source::Picture), FileKind::Png | FileKind::Jpg) => {
            let (from, work) = (first.clone(), Workshop::new()?);
            let out = work.0.join("a");
            let bytes = crate::timed(Duration::from_secs(60), "the picture took too long", move || {
                let _sta = crate::sta()?;
                let (w, h, px) = picture(&from)?;
                if to == FileKind::Jpg { return jpeg(w, h, px); }
                png(&out, w, h, &px)?;
                Ok(std::fs::read(&out)?)
            })?;
            permit.check()?;
            Ok((keep(first, &dot, &bytes)?, ""))
        }
        (Some(Source::Pdf), FileKind::Png | FileKind::Jpg) => pages(first, to, permit).map(|p| (p, "")),
        (Some(Source::Pdf), FileKind::Txt) => {
            let t = text(first)?;
            ensure!(!t.trim().is_empty(), "{} has no text in it, only pictures of pages, as from a scanner", name(first));
            // Word tells lines and paragraphs, Windows only what is on a page.
            let t = match with_office(Source::Word, first, to, permit) {
                Ok(b) => String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_owned(),
                Err(e) => { permit.check()?; tracing::info!("text without Word: {e:#}"); t }
            };
            Ok((keep(first, &dot, t.as_bytes())?, ""))
        }
        (Some(Source::Pdf), FileKind::Docx) => {
            // Word would ask for a password, or about a damaged file.
            { let p = first.clone(); crate::timed(Duration::from_secs(20), "the PDF could not be opened", move || { let _sta = crate::sta()?; open_pdf(&p).map(drop) })?; }
            let scanned = text(first).is_ok_and(|t| t.trim().is_empty());
            let file = with_office(Source::Word, first, to, permit)?;
            Ok((keep(first, &dot, &file)?, if scanned { ". Its pages are pictures, as from a scanner, so Word has them as pictures and not as text" } else { "" }))
        }
        (Some(Source::Word), FileKind::Docx | FileKind::Pdf) => Ok((keep(first, &dot, &with_office(Source::Word, first, to, permit)?)?, unsaved(first))),
        (Some(k @ (Source::Excel | Source::PowerPoint)), FileKind::Pdf) => Ok((keep(first, &dot, &with_office(k, first, to, permit)?)?, unsaved(first))),
        _ => bail!("{} cannot be made into {}. A PDF can become Word, text or pictures; Word, Excel, PowerPoint and pictures can become a PDF; pictures png or jpg", name(first), to.ending()),
    }
}

fn head(p: &Path) -> Result<Vec<u8>> {
    let mut v = vec![];
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(p)?, 8), &mut v)?;
    Ok(v)
}

/// Office keeps a file "~$name" beside one that is open, short of the first letters if the name is long.
fn unsaved(p: &Path) -> &'static str {
    let n = name(p);
    let open = std::fs::read_dir(p.parent().unwrap_or(p)).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().strip_prefix("~$").is_some_and(|r| r == n || n.len() > 6 && n.get(2..) == Some(r)));
    if open { ", as it was last saved, because it is open" } else { "" }
}

fn open_pdf(p: &Path) -> Result<PdfDocument> {
    let file: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&HSTRING::from(p), 0) }?;
    PdfDocument::LoadFromStreamAsync(&file)?.join().map_err(|_| anyhow::anyhow!("{} is damaged or has a password", name(p)))
}

/// One page is one picture, several come into a folder of their own.
fn pages(from: &Path, to: FileKind, permit: &Permit) -> Result<PathBuf> {
    let (from, permit, work) = (from.to_path_buf(), permit.clone(), Workshop::new()?);
    crate::timed(Duration::MAX, "", move || {
        let _sta = crate::sta()?;
        let doc = open_pdf(&from)?;
        let count = doc.PageCount()?;
        let how = PdfPageRenderOptions::new()?;
        how.SetBitmapEncoderId(if to == FileKind::Jpg { CLSID_WICJpegEncoder } else { CLSID_WICPngEncoder })?;
        let page = |n: u32| -> Result<Vec<u8>> {
            permit.check()?;
            let (page, out) = (doc.GetPage(n)?, work.0.join(n.to_string()));
            // Twice the size on the screen is 192 dots per inch.
            how.SetDestinationWidth((page.Size()?.Width * 2.0).clamp(1.0, 8000.0) as u32)?;
            std::fs::File::create_new(&out)?;
            let file: IRandomAccessStream = unsafe { CreateRandomAccessStreamOnFile(&HSTRING::from(out.as_path()), 1) }?;
            page.RenderWithOptionsToStreamAsync(&file, &how)?.join()?;
            file.FlushAsync()?.join()?;
            file.Close()?;
            Ok(std::fs::read(&out)?)
        };
        ensure!(count > 0, "{} has no pages", name(&from));
        if count == 1 { return keep(&from, &format!(".{}", to.ending()), &page(0)?); }
        let first = page(0)?;
        let dir = free(&from, " pages", |p| std::fs::create_dir(p))?;
        for n in 0..count {
            let bytes = if n == 0 { first.clone() } else { page(n)? };
            keep(&dir.join(format!("page {:0w$}", n + 1, w = count.to_string().len())), &format!(".{}", to.ending()), &bytes)?;
        }
        Ok(dir)
    })
}

/// What Windows Search reads PDF files with.
const PDF_TEXT: GUID = GUID::from_u128(0x6C337B26_3E38_4F98_813B_FBA18BAB64F5);

/// The text of a PDF.
fn text(p: &Path) -> Result<String> {
    let p = p.to_path_buf();
    crate::timed(Duration::from_secs(60), "the text took too long to read", move || unsafe {
        let _sta = crate::sta()?;
        let filter: IFilter = CoCreateInstance(&PDF_TEXT, None, CLSCTX_INPROC_SERVER).context("Windows cannot read the text of a PDF on this PC")?;
        filter.cast::<IInitializeWithStream>()?.Initialize(&SHCreateStreamOnFileEx(&HSTRING::from(p.as_path()), STGM_READ.0 | STGM_SHARE_DENY_NONE.0, 0, false, None)?, STGM_READ.0)?;
        let mut flags = 0;
        ensure!(filter.Init((IFILTER_INIT_CANON_PARAGRAPHS.0 | IFILTER_INIT_CANON_SPACES.0 | IFILTER_INIT_HARD_LINE_BREAKS.0) as u32, &[], &mut flags) >= 0, "Windows cannot read the text of {}", name(&p));
        let mut out = String::new();
        loop {
            let mut chunk: STAT_CHUNK = std::mem::zeroed();
            if filter.GetChunk(&mut chunk) < 0 { break; }
            if chunk.flags.0 & CHUNK_TEXT.0 == 0 { continue; }
            if !out.is_empty() { match chunk.breakType { CHUNK_NO_BREAK => {} CHUNK_EOW => out.push(' '), _ => out.push('\n') } }
            loop {
                let mut buf = [0u16; 4096];
                let mut len = buf.len() as u32;
                let r = filter.GetText(&mut len, PWSTR(buf.as_mut_ptr()));
                if r < 0 { break; }
                out += &String::from_utf16_lossy(&buf[..len.min(4096) as usize]);
                // FILTER_S_LAST_TEXT
                if r == 0x41709 { break; }
            }
        }
        Ok(out.replace('\0', "").replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n"))
    })
}

/// Width, height and the pixels as blue, green, red and alpha, the right way up.
fn picture(p: &Path) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = wic.CreateDecoderFromFilename(&HSTRING::from(p), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).and_then(|d| d.GetFrame(0)).map_err(|_| anyhow::anyhow!("Windows cannot open the picture {}", name(p)))?;
        // Cameras save a picture as it came and note how it was held.
        let held = frame.GetMetadataQueryReader().ok().and_then(|m| ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}"].iter().find_map(|q| {
            let mut v = Default::default();
            m.GetMetadataByName(&HSTRING::from(*q), &mut v).ok()?;
            u16::try_from(&v).ok()
        }));
        let turn = match held {
            Some(2) => WICBitmapTransformFlipHorizontal, Some(3) => WICBitmapTransformRotate180, Some(4) => WICBitmapTransformFlipVertical,
            Some(5) => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0), Some(6) => WICBitmapTransformRotate90,
            Some(7) => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0), Some(8) => WICBitmapTransformRotate270, _ => WICBitmapTransformRotate0,
        };
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        ensure!(u64::from(w) * u64::from(h) <= 150_000_000, "the picture {} is too large", name(p));
        let all = wic.CreateBitmapFromSource(&WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame)?, WICBitmapCacheOnLoad)?;
        let turned = wic.CreateBitmapFlipRotator()?;
        turned.Initialize(&all, turn)?;
        turned.GetSize(&mut w, &mut h)?;
        let mut px = vec![0; w as usize * h as usize * 4];
        turned.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok((w, h, px))
    }
}

/// What can be seen through becomes white.
fn jpeg(w: u32, h: u32, mut px: Vec<u8>) -> Result<Vec<u8>> {
    ensure!(w <= 65_535 && h <= 65_535, "the picture is too large for jpg");
    for p in px.as_chunks_mut::<4>().0 { let a = u32::from(p[3]); for c in &mut p[..3] { *c = ((u32::from(*c) * a + 255 * (255 - a)) / 255) as u8; } }
    let mut out = vec![];
    jpeg_encoder::Encoder::new(&mut out, 92).encode(&px, w as u16, h as u16, jpeg_encoder::ColorType::Bgra)?;
    Ok(out)
}

fn png(to: &Path, w: u32, h: u32, px: &[u8]) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, px)?;
        crate::record::png(&wic, to, &bitmap)
    }
}

/// A PDF with one picture to a page; each page has the shape of its picture and the length of A4.
fn pdf(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = vec![];
    let mut object = |out: &mut Vec<u8>, head: String, data: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).bytes());
        if let Some(d) = data { out.extend(b"stream\n"); out.extend(d); out.extend(b"\nendstream\n"); }
        out.extend(b"endobj\n");
    };
    object(&mut out, "<</Type/Catalog/Pages 2 0 R>>".into(), None);
    object(&mut out, format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), (0..pages.len()).map(|n| format!("{} 0 R ", 3 + n * 3)).collect::<String>()), None);
    for (n, (w, h, jpg)) in pages.iter().enumerate() {
        let scale = 842.0 / f64::from(*w.max(h));
        let (pw, ph) = (f64::from(*w) * scale, f64::from(*h) * scale);
        object(&mut out, format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {pw:.2} {ph:.2}]/Contents {} 0 R/Resources<</XObject<</P {} 0 R>>>>>>", 4 + n * 3, 5 + n * 3), None);
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /P Do Q");
        object(&mut out, format!("<</Length {}>>", draw.len()), Some(draw.as_bytes()));
        object(&mut out, format!("<</Type/XObject/Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode/Length {}>>", jpg.len()), Some(jpg));
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at { out.extend(format!("{a:010} 00000 n \n").bytes()); }
    out.extend(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n", at.len() + 1).bytes());
    out
}

fn call(on: &IDispatch, name: &str, how: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT> {
    unsafe {
        let (wide, mut id) = (HSTRING::from(name), 0);
        on.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, 0x409, &mut id).with_context(|| name.to_owned())?;
        let mut args: Vec<VARIANT> = args.iter().rev().cloned().collect();
        let mut put = DISPID_PROPERTYPUT;
        let set = how == DISPATCH_PROPERTYPUT;
        let p = DISPPARAMS { rgvarg: args.as_mut_ptr(), rgdispidNamedArgs: if set { &mut put } else { std::ptr::null_mut() }, cArgs: args.len() as u32, cNamedArgs: u32::from(set) };
        let (mut out, mut why) = (VARIANT::default(), EXCEPINFO::default());
        on.Invoke(id, &GUID::zeroed(), 0x409, how, &p, Some(&mut out), Some(&mut why), None).map_err(|e| {
            let said = std::mem::ManuallyDrop::take(&mut why.bstrDescription).to_string();
            anyhow::anyhow!("{}", if said.is_empty() { format!("{name}: {}", e.message()) } else { said })
        })?;
        Ok(out)
    }
}
fn set(on: &IDispatch, name: &str, v: impl Into<VARIANT>) -> Result<()> { call(on, name, DISPATCH_PROPERTYPUT, &[v.into()]).map(drop) }
fn get(on: &IDispatch, name: &str) -> Result<VARIANT> { call(on, name, DISPATCH_PROPERTYGET, &[]) }
fn object(v: &VARIANT) -> Result<IDispatch> { Ok(IDispatch::try_from(v)?) }

/// The programs of this name that were started for another program and not by a person.
fn servers(exe: &str) -> Vec<u32> {
    let mut all = vec![];
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(win::Handle) else { return vec![] };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap.0, &mut e);
        while more.is_ok() {
            all.push((e.th32ProcessID, e.th32ParentProcessID, PWSTR(e.szExeFile.as_mut_ptr()).to_string().unwrap_or_default().to_lowercase()));
            more = Process32NextW(snap.0, &mut e);
        }
    }
    all.iter().filter(|p| p.2 == exe && all.iter().any(|q| q.0 == p.1 && q.2 == "svchost.exe")).map(|p| p.0).collect()
}

/// Ends a program of ours that hangs, unless a person has come to use it.
fn end(pid: u32) {
    if pid == 0 || win::list().iter().any(|w| w.pid == pid) { return; }
    if let Ok(p) = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map(win::Handle) { let _ = unsafe { TerminateProcess(p.0, 1) }; }
}

/// In an Office of its own that nobody sees, without macros, and closed again whatever happens. The user's windows are not touched.
fn with_office(kind: Source, from: &Path, to: FileKind, permit: &Permit) -> Result<Vec<u8>> {
    let work = Workshop::new()?;
    let out = work.0.join(format!("a.{}", to.ending()));
    let pid = Arc::new(AtomicU32::new(0));
    let done = { let (from, out, pid) = (from.to_path_buf(), out.clone(), pid.clone()); crate::start(move || office(kind, &from, &out, to, &pid)) };
    let began = Instant::now();
    loop {
        match done.recv_timeout(Duration::from_millis(50)) {
            Ok(r) => break r?,
            Err(RecvTimeoutError::Timeout) if permit.cancelled() => { end(pid.load(SeqCst)); permit.check()?; }
            Err(RecvTimeoutError::Timeout) if began.elapsed() < OFFICE_TAKES => {}
            Err(_) => { end(pid.load(SeqCst)); bail!("Office did not finish {}", name(from)); }
        }
    }
    permit.check()?;
    std::fs::read(&out).context("Office saved nothing")
}

fn office(kind: Source, from: &Path, out: &Path, to: FileKind, pid: &AtomicU32) -> Result<()> {
    let (program, id, exe, docs) = match kind {
        Source::Excel => ("Excel", w!("Excel.Application"), "excel.exe", "Workbooks"),
        Source::PowerPoint => ("PowerPoint", w!("PowerPoint.Application"), "powerpnt.exe", "Presentations"),
        _ => ("Word", w!("Word.Application"), "winword.exe", "Documents"),
    };
    let _sta = crate::sta()?;
    let class = unsafe { CLSIDFromProgID(id) }.map_err(|_| anyhow::anyhow!("this needs Microsoft {program}, which is not installed on this PC"))?;
    let before = servers(exe);
    let app: IDispatch = unsafe { CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER) }.with_context(|| format!("{program} did not start"))?;
    // PowerPoint runs only once, so this may be the one the user works in.
    let Some(mine) = servers(exe).into_iter().find(|p| !before.contains(p)) else { bail!("{program} is open. Close it and ask again, so that your open files are left alone") };
    pid.store(mine, SeqCst);
    let (from, out) = (VARIANT::from(BSTR::from(from.to_string_lossy().as_ref())), VARIANT::from(BSTR::from(out.to_string_lossy().as_ref())));
    let run = |on: &IDispatch, name: &str, args: &[VARIANT]| call(on, name, DISPATCH_METHOD, args);
    let worked = (|| {
        // msoAutomationSecurityForceDisable
        set(&app, "AutomationSecurity", 3)?;
        let files = object(&get(&app, docs)?)?;
        // A wrong password is an error, no password a question. It is ignored where there is none.
        let none = VARIANT::from("-");
        match kind {
            Source::Excel => {
                set(&app, "DisplayAlerts", false)?;
                let x = object(&run(&files, "Open", &[from, 0.into(), true.into(), 1.into(), none])?)?;
                let r = run(&x, "ExportAsFixedFormat", &[0.into(), out]);
                let _ = run(&x, "Close", &[false.into()]);
                r
            }
            Source::PowerPoint => {
                set(&app, "DisplayAlerts", 1)?;
                let x = object(&run(&files, "Open", &[from, (-1).into(), 0.into(), 0.into()])?)?;
                let r = run(&x, "SaveAs", &[out, 32.into()]);
                let _ = run(&x, "Close", &[]);
                r
            }
            _ => {
                set(&app, "DisplayAlerts", 0)?;
                let x = object(&run(&files, "Open", &[from, false.into(), true.into(), false.into(), none])?)?;
                let (no, empty) = (VARIANT::from(false), VARIANT::from(""));
                let format = match to { FileKind::Pdf => 17, FileKind::Txt => 7, _ => 16 }.into();
                // Not among the last used files; text as UTF-8.
                let r = run(&x, "SaveAs2", &[out, format, no.clone(), empty.clone(), no.clone(), empty, no.clone(), no.clone(), no.clone(), no.clone(), no, 65001.into()]);
                let _ = run(&x, "Close", &[0.into()]);
                r
            }
        }
    })();
    // A file the user opened meanwhile may have landed in this one: then it is theirs.
    let left = get(&app, docs).and_then(|d| get(&object(&d)?, "Count")).ok().and_then(|n| i32::try_from(&n).ok()).unwrap_or(0);
    if left > 0 { let _ = set(&app, "Visible", if kind == Source::PowerPoint { (-1).into() } else { VARIANT::from(true) }); } else { let _ = run(&app, "Quit", &[]); }
    worked.with_context(|| format!("{program} could not do it")).map(drop)
}

/// The files selected in the Explorer window or on the desktop in front, otherwise the one the window in front shows.
pub fn in_front(hwnd: i64, title: &str, address: impl Fn() -> Option<String>) -> Result<Vec<String>> {
    let title = title.to_owned();
    let class = win::class(win::hwnd(hwnd));
    let found = match class.as_str() {
        "CabinetWClass" | "Progman" | "WorkerW" => crate::timed(Duration::from_secs(3), "Explorer does not answer", move || { let _sta = crate::sta()?; selected(hwnd, class != "CabinetWClass") })?,
        _ => match address().and_then(|a| local(&a)) {
            Some(p) => vec![p],
            None => crate::timed(Duration::from_secs(3), "the last used files cannot be read", move || { let _sta = crate::sta()?; Ok(shown(&title, &files::known(&FOLDERID_Recent)?).into_iter().collect()) })?,
        },
    };
    ensure!(!found.is_empty(), "No file is open in front or selected. Select it in File Explorer and say it again.");
    Ok(found.into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

fn selected(hwnd: i64, desktop: bool) -> Result<Vec<PathBuf>> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let browser = |d: IDispatch| -> Result<IShellBrowser> { Ok(d.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?) };
        let mut found = None;
        if desktop {
            let mut h = 0;
            found = Some(browser(all.FindWindowSW(&VARIANT::from(0), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?)?);
        } else {
            // All tabs of a window have its handle; the one shown is the first child.
            let tab = FindWindowExW(Some(win::hwnd(hwnd)), None, w!("ShellTabWindowClass"), None).ok();
            for n in 0..all.Count()? {
                let Ok(w) = all.Item(&VARIANT::from(n)) else { continue };
                if get(&w, "HWND").ok().and_then(|v| i64::try_from(&v).ok()) != Some(hwnd) { continue; }
                let Ok(b) = browser(w) else { continue };
                if tab.is_none() || b.GetWindow().ok() == tab { found = Some(b); break; }
            }
        }
        let view: IFolderView2 = found.context("this Explorer window does not tell what is selected")?.QueryActiveShellView()?.cast()?;
        // An empty selection is an error here.
        let Ok(items) = view.GetSelection(false) else { return Ok(vec![]) };
        (0..items.GetCount()?.min(50)).map(|n| Ok(take(items.GetItemAt(n)?.GetDisplayName(SIGDN_FILESYSPATH)?).into())).collect()
    }
}

/// The file behind a browser's address, such as "file:///C:/a%20b.pdf" or "C:/a b.pdf".
fn local(address: &str) -> Option<PathBuf> {
    let a = address.trim();
    let a = a.strip_prefix("file:///").unwrap_or(a).split(['#', '?']).next()?;
    let (mut out, mut rest) = (vec![], a.as_bytes());
    while let [c, r @ ..] = rest {
        match (c, r) {
            (b'%', [x, y, r @ ..]) if let Ok(n) = u8::from_str_radix(&format!("{}{}", *x as char, *y as char), 16) => { out.push(n); rest = r; }
            _ => { out.push(*c); rest = r; }
        }
    }
    let p = PathBuf::from(String::from_utf8(out).ok()?.replace('/', "\\"));
    (a.as_bytes().get(1) == Some(&b':') && p.is_file()).then_some(p)
}

/// The last used file whose name the title of a window begins with. Programs do not tell its folder.
fn shown(title: &str, recent: &Path) -> Option<PathBuf> {
    let title = title.trim_start_matches(['*', '\u{200e}', ' ']).to_lowercase();
    let mut links: Vec<_> = std::fs::read_dir(recent).ok()?.flatten().filter_map(|e| {
        let link = e.file_name().to_string_lossy().to_lowercase().strip_suffix(".lnk")?.to_owned();
        let stem = Path::new(&link).file_stem()?.to_string_lossy().into_owned();
        // "Budget.xlsx - Excel", or "Budget - Excel" where Windows hides the endings.
        let fits = |n: &str| title.strip_prefix(n).is_some_and(|r| r.trim_start_matches('\u{200e}').is_empty() || r.trim_start_matches(['\u{200e}', ' ']).starts_with(['-', '–', '[', '(', '|']));
        let len = if fits(&link) { link.len() } else if fits(&stem) { stem.len() } else { return None };
        source(Path::new(&link))?;
        Some((len, e.metadata().ok()?.modified().ok()?, e.path()))
    }).collect();
    links.sort();
    links.into_iter().rev().find_map(|(_, _, link)| unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link.as_path()), STGM_READ).ok()?;
        let (mut buf, mut data) = ([0u16; 1024], WIN32_FIND_DATAW::default());
        l.GetPath(&mut buf, &mut data, 0).ok()?;
        let p = PathBuf::from(PWSTR(buf.as_mut_ptr()).to_string().ok()?);
        p.is_file().then_some(p)
    })
}

/// Shows the new files, selected in their folder.
pub fn show(made: &[PathBuf]) -> Result<()> {
    let made = made.to_vec();
    crate::timed(Duration::from_secs(5), "Explorer does not answer", move || unsafe {
        let _sta = crate::sta()?;
        let dir = made.first().and_then(|p| p.parent()).context("no folder")?.to_path_buf();
        let ids: Vec<_> = made.iter().filter(|p| p.parent() == Some(&dir)).map(|p| ILCreateFromPathW(&HSTRING::from(p.as_path()))).collect();
        let folder = ILCreateFromPathW(&HSTRING::from(dir.as_path()));
        let r = SHOpenFolderAndSelectItems(folder, Some(&ids.iter().map(|i| ILFindLastID(*i) as *const _).collect::<Vec<_>>()), 0);
        for i in ids.into_iter().chain([folder]) { ILFree(Some(i)); }
        Ok(r?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyfall_core::Gate;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("skyfall-convert-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        fn put(&self, name: &str, text: &str) -> String {
            let p = self.0.join(name);
            std::fs::write(&p, crate::office::build(name, text).unwrap_or_else(|| text.as_bytes().to_vec())).unwrap();
            p.to_str().unwrap().into()
        }
        /// Two halves, red and half see-through blue.
        fn picture(&self, name: &str) -> String {
            let p = self.0.join(name);
            let px: Vec<u8> = (0..40 * 20).flat_map(|n| if n % 40 < 20 { [0, 0, 255, 255] } else { [255, 0, 0, 128] }).collect();
            let _sta = crate::sta().unwrap();
            png(&p, 40, 20, &px).unwrap();
            p.to_str().unwrap().into()
        }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn go(from: &[&String], to: FileKind) -> Result<(String, Vec<PathBuf>)> { convert(&from.iter().map(|s| s.to_string()).collect::<Vec<_>>(), to, &Gate::new().permit()) }

    #[test]
    fn pictures_become_other_pictures_and_one_pdf() {
        let d = Dir::new("pictures");
        let (a, b) = (d.picture("a.png"), d.picture("b c.png"));
        let jpg = go(&[&a], FileKind::Jpg).unwrap().1.remove(0);
        assert_eq!(jpg, d.0.join("a.jpg"));
        let see = { let _sta = crate::sta().unwrap(); picture(&jpg).unwrap() };
        let at = |x: usize| see.2[(10 * 40 + x) * 4..][..3].to_vec();
        assert_eq!((see.0, see.1), (40, 20));
        assert!(at(5)[2] > 230 && at(5)[0] < 30 && at(35)[0] > 230 && (110..150).contains(&at(35)[2]), "red stays, half blue lies on white: {:?} {:?}", at(5), at(35));
        // Never over a file that is there.
        assert_eq!(go(&[&a], FileKind::Jpg).unwrap().1, [d.0.join("a (2).jpg")]);
        let made = go(&[&a, &b], FileKind::Pdf).unwrap().1;
        assert_eq!(made, [d.0.join("a.pdf")]);
        let pdf = made[0].to_str().unwrap().to_owned();
        let pages = go(&[&pdf], FileKind::Png).unwrap().1;
        assert_eq!(pages, [d.0.join("a pages")]);
        assert!(pages[0].join("page 1.png").is_file() && pages[0].join("page 2.png").is_file());
        let page = { let _sta = crate::sta().unwrap(); picture(&pages[0].join("page 1.png")).unwrap() };
        let px = &page.2[((page.1 / 2 * page.0 + page.0 / 4) * 4) as usize..][..3];
        assert!(px[2] > 220 && px[0] < 40, "{px:?}");
        let none = go(&[&pdf], FileKind::Txt).unwrap_err().to_string();
        assert!(none.contains("no text"), "{none}");
        assert!(go(&[&a], FileKind::Docx).is_err() && go(&[&a], FileKind::Png).is_err() && go(&[&d.put("x.pdf", "no pdf")], FileKind::Png).is_err());
    }

    #[test]
    fn the_file_meant_is_found() {
        let d = Dir::new("meant");
        d.put("old.pdf", "x");
        std::thread::sleep(Duration::from_millis(30));
        let new = d.put("new one.pdf", "x");
        d.put("other.txt", "x");
        assert_eq!(newest(&d.0.join("*.pdf")).unwrap(), Path::new(&new));
        assert!(newest(&d.0.join("*.docx")).is_err());
        let address = format!("file:///{}#page=2", new.replace('\\', "/").replace(' ', "%20"));
        assert_eq!((local(&address), local(&new), local("https://a.example/new%20one.pdf")), (Some(new.clone().into()), Some(new.clone().into()), None));
        let link = |to: &str, name: &str| unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(to)).unwrap();
            l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(d.0.join(name).as_path()), true).unwrap();
        };
        let _sta = crate::sta().unwrap();
        link(&new, "new one.pdf.lnk");
        for (title, found) in [("new one.pdf - Reader", true), ("New one - Reader", true), ("new one", true), ("new ones - Reader", false), ("Inbox", false)] { assert_eq!(shown(title, &d.0).is_some(), found, "{title}"); }
    }

    #[test]
    #[ignore = "starts Word, Excel and PowerPoint, which stay invisible; not while the user has them open"]
    fn office_files_there_and_back() {
        let d = Dir::new("office");
        for exe in ["winword.exe", "excel.exe", "powerpnt.exe"] { assert!(servers(exe).is_empty() && !win::list().iter().any(|w| format!("{}.exe", w.app) == exe), "{exe} is open"); }
        let seen = || win::list().into_iter().filter(|w| ["winword", "excel", "powerpnt"].contains(&w.app.as_str())).map(|w| w.title).collect::<Vec<_>>();
        let front = win::foreground();
        let (doc, sheet, slides) = (
            d.put("plan.docx", "# Maple plan\nThe rent is 1200 euros.\n\n- first point\n- second point\n\n| Item | Cost |\n| Rent | 1200 |"),
            d.put("costs.xlsx", "Item\tCost\nRent\t1200\nFood\t300\nTotal\t=SUM(B2:B3)"),
            d.put("talk.pptx", "# Maple talk\nfirst point\n# Second slide\nmore"));
        let timed = |from: &String, to| { let t = Instant::now(); let r = go(&[from], to); println!("{} to {to:?}: {:.1} s {r:?}", ending(Path::new(from)), t.elapsed().as_secs_f64()); assert!(seen().is_empty(), "{:?}", seen()); r.unwrap().1.remove(0) };
        let pdf = timed(&doc, FileKind::Pdf).to_str().unwrap().to_owned();
        let sheet = timed(&sheet, FileKind::Pdf);
        let slides = timed(&slides, FileKind::Pdf);
        assert!(text(&sheet).unwrap().contains("1500") && text(&slides).unwrap().contains("Second slide"));
        let t = std::fs::read_to_string(timed(&pdf, FileKind::Txt)).unwrap();
        println!("{t}");
        assert!(t.lines().any(|l| l.trim() == "Maple plan") && t.lines().any(|l| l.trim() == "The rent is 1200 euros."), "{t}");
        timed(&pdf, FileKind::Png);
        let back = timed(&pdf, FileKind::Docx);
        assert_eq!(back, d.0.join("plan (2).docx"));
        let again = timed(&back.to_str().unwrap().to_owned(), FileKind::Pdf);
        assert!(text(&again).unwrap().contains("The rent is 1200 euros."));
        // ALSO=<a PDF> tries one more.
        if let Ok(f) = std::env::var("ALSO") { println!("{}", std::fs::read_to_string(timed(&f, FileKind::Txt)).unwrap()); timed(&f, FileKind::Png); timed(&f, FileKind::Docx); }
        let scan = go(&[&d.picture("scan.png")], FileKind::Pdf).unwrap().1.remove(0).to_str().unwrap().to_owned();
        assert!(go(&[&scan], FileKind::Docx).unwrap().0.contains("scanner"));
        assert!(crate::poll(Duration::from_secs(10), || ["winword.exe", "excel.exe", "powerpnt.exe"].iter().all(|e| servers(e).is_empty())), "all are closed again");
        // The user may have changed windows meanwhile, so this is only told.
        println!("the window in front is the same: {}", front == win::foreground());
    }
}
