//! New Word, Excel and PowerPoint files, written in one go instead of typed into the app. They hold text, tables and formulas, never macros or links to outside.
//! shortcut: no pictures, charts or colours of one's own; the app itself adds those afterwards.
use std::fmt::Write;

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
const DOC: &str = "application/vnd.openxmlformats-officedocument";

/// The finished file, or `None` if the name asks for plain text.
pub fn build(path: &str, text: &str) -> Option<Vec<u8>> {
    let l = path.to_lowercase();
    let text = text.replace("\r\n", "\n");
    Some(zip(&if l.ends_with(".docx") { word(&text) } else if l.ends_with(".xlsx") { excel(&text) } else if l.ends_with(".pptx") { slides(&text) } else { return None }))
}

type Parts = Vec<(String, String)>;

fn esc(s: &str) -> String {
    s.chars().filter(|c| *c == '\t' || *c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn rels(list: &[(&str, &str)]) -> String {
    let all: String = list.iter().enumerate().map(|(n, (kind, target))| format!(r#"<Relationship Id="rId{}" Type="{REL}/{kind}" Target="{target}"/>"#, n + 1)).collect();
    format!(r#"{HEAD}<Relationships xmlns="{PKG}/relationships">{all}</Relationships>"#)
}
fn types(list: &[(&str, &str)]) -> String {
    let all: String = list.iter().map(|(part, kind)| format!(r#"<Override PartName="/{part}" ContentType="{DOC}.{kind}+xml"/>"#)).collect();
    format!(r#"{HEAD}<Types xmlns="{PKG}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{all}</Types>"#)
}
/// Splits at **bold** marks; every second piece is bold.
fn bold(s: &str) -> Vec<(bool, &str)> {
    if s.matches("**").count() % 2 == 1 { return vec![(false, s)]; }
    s.split("**").enumerate().map(|(n, t)| (n % 2 == 1, t)).filter(|(_, t)| !t.is_empty()).collect()
}
fn bullet(l: &str) -> Option<&str> { ["- ", "* ", "• "].iter().find_map(|m| l.trim_start().strip_prefix(m)) }
fn numbered(l: &str) -> Option<&str> { l.trim_start().split_once(". ").filter(|(n, _)| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())).map(|(_, t)| t) }
fn heading(l: &str) -> Option<(usize, &str)> { let n = l.bytes().take_while(|b| *b == b'#').count(); (1..=3).contains(&n).then(|| l[n..].strip_prefix(' ')).flatten().map(|t| (n, t)) }
fn row(l: &str) -> Option<Vec<&str>> { l.trim().strip_prefix('|')?.strip_suffix('|').map(|r| r.split('|').map(str::trim).collect()) }

fn word(text: &str) -> Parts {
    let runs = |s: &str, all: bool| bold(s).into_iter().map(|(b, t)| format!(r#"<w:r>{}<w:t xml:space="preserve">{}</w:t></w:r>"#, if b || all { "<w:rPr><w:b/></w:rPr>" } else { "" }, esc(t))).collect::<String>();
    let para = |props: &str, s: &str| format!("<w:p><w:pPr>{props}</w:pPr>{}</w:p>", runs(s, false));
    let (mut body, mut lists, mut counting) = (String::new(), 1, false);
    let mut lines = text.lines().peekable();
    while let Some(l) = lines.next() {
        if let Some(first) = row(l) {
            let mut rows = vec![first];
            while let Some(r) = lines.peek().and_then(|l| row(l)) { rows.push(r); lines.next(); }
            rows.retain(|r| !r.iter().all(|c| !c.is_empty() && c.chars().all(|c| matches!(c, '-' | ':'))));
            let wide = rows.iter().map(Vec::len).max().unwrap_or(1);
            let edge: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|e| format!(r#"<w:{e} w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/>"#)).collect();
            let _ = write!(body, r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblBorders>{edge}</w:tblBorders><w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>"#, format!(r#"<w:gridCol w:w="{}"/>"#, 9026 / wide).repeat(wide));
            for (n, r) in rows.iter().enumerate() {
                let cells: String = (0..wide).map(|c| format!(r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/></w:tcPr><w:p><w:pPr><w:spacing w:before="40" w:after="40"/></w:pPr>{}</w:p></w:tc>"#, 9026 / wide, runs(r.get(c).unwrap_or(&""), n == 0))).collect();
                let _ = write!(body, "<w:tr>{}{cells}</w:tr>", if n == 0 { "<w:trPr><w:tblHeader/></w:trPr>" } else { "" });
            }
            // Word wants a paragraph after a table at the end.
            body += "</w:tbl><w:p/>";
            continue;
        }
        let number = numbered(l);
        if number.is_some() && !counting { lists += 1; }
        // An empty line within a list does not begin a new one.
        counting = number.is_some() || counting && l.trim().is_empty();
        if l.trim().is_empty() { continue; }
        body += &if let Some((n, t)) = heading(l) { para(&format!(r#"<w:pStyle w:val="Heading{n}"/>"#), t) }
            else if let Some(t) = bullet(l) { para(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:spacing w:after="60"/>"#, t) }
            else if let Some(t) = number { para(&format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{lists}"/></w:numPr><w:spacing w:after="60"/>"#), t) }
            else { para("", l) };
    }
    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let style = |n: u8, size: u8| format!(r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="280" w:after="100"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:sz w:val="{size}"/></w:rPr></w:style>"#, n - 1);
    let level = |id: u8, format: &str, text: &str| format!(r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="singleLevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="500" w:hanging="300"/></w:pPr></w:lvl></w:abstractNum>"#);
    let nums: String = (2..=lists).map(|n| format!(r#"<w:num w:numId="{n}"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#)).collect();
    vec![
        ("[Content_Types].xml".into(), types(&[("word/document.xml", "wordprocessingml.document.main"), ("word/styles.xml", "wordprocessingml.styles"), ("word/numbering.xml", "wordprocessingml.numbering")])),
        ("_rels/.rels".into(), rels(&[("officeDocument", "word/document.xml")])),
        ("word/_rels/document.xml.rels".into(), rels(&[("styles", "styles.xml"), ("numbering", "numbering.xml")])),
        ("word/styles.xml".into(), format!(r#"{HEAD}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="140" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{}{}{}</w:styles>"#, style(1, 36), style(2, 28), style(3, 24))),
        ("word/numbering.xml".into(), format!(r#"{HEAD}<w:numbering {W}>{}{}<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>{nums}</w:numbering>"#, level(0, "bullet", "•"), level(1, "decimal", "%1."))),
        ("word/document.xml".into(), format!(r#"{HEAD}<w:document {W}><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#)),
    ]
}

fn column(mut n: usize) -> String {
    let mut s = String::new();
    loop { s.insert(0, (b'A' + (n % 26) as u8) as char); if n < 26 { return s; } n = n / 26 - 1; }
}
/// A number as Excel means it. Telephone numbers and codes such as 007 stay text.
fn number(s: &str) -> Option<(f64, u8)> {
    let (n, percent) = s.strip_suffix('%').map_or((s, false), |n| (n, true));
    let digits = n.strip_prefix('-').unwrap_or(n);
    let plain = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') && digits.bytes().filter(u8::is_ascii_digit).count() <= 15 && !(digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0."));
    let v = plain.then(|| n.parse::<f64>().ok()).flatten()?;
    Some(if percent { (v / 100.0, if n.contains('.') { 3 } else { 2 }) } else { (v, 0) })
}
fn excel(text: &str) -> Parts {
    let rows: Vec<Vec<&str>> = text.trim_end_matches('\n').lines().map(|l| l.split('\t').map(str::trim).collect()).collect();
    // A first row of words only is the header.
    let header = rows.len() > 1 && rows[0].len() > 1 && rows[0].iter().all(|c| number(c).is_none() && !c.starts_with('='));
    let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let widths: String = (0..wide).map(|c| { let w = rows.iter().filter_map(|r| r.get(c)).filter(|c| !c.starts_with('=')).map(|c| c.chars().count()).max().unwrap_or(0).clamp(9, 60) + 3; format!(r#"<col min="{0}" max="{0}" width="{w}" customWidth="1"/>"#, c + 1) }).collect();
    // A sum looks like the numbers above it.
    let (mut data, mut above) = (String::new(), vec![0; wide]);
    for (n, r) in rows.iter().enumerate() {
        let _ = write!(data, r#"<row r="{}">"#, n + 1);
        for (c, v) in r.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let (at, style) = (format!("{}{}", column(c), n + 1), u8::from(header && n == 0));
            let _ = if let Some(f) = v.strip_prefix('=').filter(|f| !f.is_empty()) { write!(data, r#"<c r="{at}" s="{}"><f>{}</f></c>"#, above[c], esc(f)) }
                else if let Some((x, s)) = number(v) { above[c] = s; write!(data, r#"<c r="{at}" s="{s}"><v>{x}</v></c>"#) }
                else { write!(data, r#"<c r="{at}" s="{style}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, esc(v)) };
        }
        data += "</row>";
    }
    let freeze = if header { r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"# } else { "" };
    const S: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
    let xf = |format: u8, font: u8| format!(r#"<xf numFmtId="{format}" fontId="{font}" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyFont="1"/>"#);
    vec![
        ("[Content_Types].xml".into(), types(&[("xl/workbook.xml", "spreadsheetml.sheet.main"), ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet"), ("xl/styles.xml", "spreadsheetml.styles")])),
        ("_rels/.rels".into(), rels(&[("officeDocument", "xl/workbook.xml")])),
        ("xl/_rels/workbook.xml.rels".into(), rels(&[("worksheet", "worksheets/sheet1.xml"), ("styles", "styles.xml")])),
        ("xl/workbook.xml".into(), format!(r#"{HEAD}<workbook {S} xmlns:r="{REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><calcPr calcId="0" fullCalcOnLoad="1"/></workbook>"#)),
        ("xl/styles.xml".into(), format!(r#"{HEAD}<styleSheet {S}><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4">{}{}{}{}</cellXfs></styleSheet>"#, xf(0, 0), xf(0, 1), xf(9, 0), xf(10, 0))),
        ("xl/worksheets/sheet1.xml".into(), format!(r#"{HEAD}<worksheet {S}><sheetViews><sheetView workbookViewId="0">{freeze}</sheetView></sheetViews><cols>{widths}</cols><sheetData>{data}</sheetData></worksheet>"#)),
    ]
}

fn slides(text: &str) -> Parts {
    // A heading begins a slide. What stands before the first one makes a slide without a title.
    let mut deck: Vec<(&str, Vec<&str>)> = vec![];
    for l in text.lines().filter(|l| !l.trim().is_empty() && l.trim() != "---") {
        match heading(l) { Some((_, t)) => deck.push((t, vec![])), None => { if deck.is_empty() { deck.push(("", vec![])); } deck.last_mut().expect("just added").1.push(l); } }
    }
    if deck.is_empty() { deck.push(("", vec![])); }
    let ns = format!(r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{REL}" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#);
    const TREE: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
    let shape = |id: u8, name: &str, ph: &str, at: Option<(u32, u32, u32, u32)>, paras: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr><a:normAutofit/></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>"#,
        at.map(|(x, y, w, h)| format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#)).unwrap_or_default());
    let runs = |s: &str, size: &str| bold(s).into_iter().map(|(b, t)| format!(r#"<a:r><a:rPr lang="en-US"{size}{}/><a:t>{}</a:t></a:r>"#, if b { r#" b="1""# } else { "" }, esc(t))).collect::<String>();
    let hint = "<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>Text</a:t></a:r></a:p>";
    let (title, content) = ((838_200, 365_125, 10_515_600, 1_325_563), (838_200, 1_825_625, 10_515_600, 4_351_338));
    let (front, under) = ((1_524_000, 1_900_000, 9_144_000, 1_600_000), (1_524_000, 3_650_000, 9_144_000, 1_300_000));
    let layout = |kind: &str, name: &str, shapes: String| format!(r#"{HEAD}<p:sldLayout {ns} type="{kind}" preserve="1"><p:cSld name="{name}"><p:spTree>{TREE}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#);
    let level = |size: u32, bullet: &str, color: &str, face: &str| format!(r#"<a:lvl1pPr marL="{0}" indent="-{0}" algn="l"><a:lnSpc><a:spcPct val="95000"/></a:lnSpc><a:spcBef><a:spcPct val="35000"/></a:spcBef>{bullet}<a:defRPr sz="{size}" kern="1200"><a:solidFill><a:schemeClr val="{color}"/></a:solidFill><a:latin typeface="{face}"/></a:defRPr></a:lvl1pPr>"#, if bullet.contains("buChar") { 285_750 } else { 0 });
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = r#"<a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#;
    let colors: String = [("dk1", "1F2A24"), ("lt1", "FFFFFF"), ("dk2", "1F7A45"), ("lt2", "E6F3EA"), ("accent1", "1F7A45"), ("accent2", "4DB86E"), ("accent3", "2F6F8F"), ("accent4", "C98A1F"), ("accent5", "B5482F"), ("accent6", "6B5B95"), ("hlink", "1F6FB2"), ("folHlink", "6B5B95")].iter().map(|(n, c)| format!(r#"<a:{n}><a:srgbClr val="{c}"/></a:{n}>"#)).collect();
    let font = r#"<a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    let mut parts: Parts = vec![];
    let names: Vec<String> = (1..=deck.len()).map(|n| format!("ppt/slides/slide{n}.xml")).collect();
    let mut list = vec![("ppt/presentation.xml", "presentationml.presentation.main"), ("ppt/slideMasters/slideMaster1.xml", "presentationml.slideMaster"), ("ppt/slideLayouts/slideLayout1.xml", "presentationml.slideLayout"), ("ppt/slideLayouts/slideLayout2.xml", "presentationml.slideLayout"), ("ppt/theme/theme1.xml", "theme")];
    list.extend(names.iter().map(|n| (n.as_str(), "presentationml.slide")));
    parts.push(("[Content_Types].xml".into(), types(&list)));
    parts.push(("_rels/.rels".into(), rels(&[("officeDocument", "ppt/presentation.xml")])));
    let short: Vec<String> = (1..=deck.len()).map(|n| format!("slides/slide{n}.xml")).collect();
    let mut links = vec![("slideMaster", "slideMasters/slideMaster1.xml")];
    links.extend(short.iter().map(|s| ("slide", s.as_str())));
    links.push(("theme", "theme/theme1.xml"));
    parts.push(("ppt/_rels/presentation.xml.rels".into(), rels(&links)));
    let ids: String = (0..deck.len()).map(|n| format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + n, n + 2)).collect();
    parts.push(("ppt/presentation.xml".into(), format!(r#"{HEAD}<p:presentation {ns}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#)));
    parts.push(("ppt/theme/theme1.xml".into(), format!(r#"{HEAD}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Skyfall"><a:themeElements><a:clrScheme name="Skyfall">{colors}</a:clrScheme><a:fontScheme name="Skyfall"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Skyfall"><a:fillStyleLst>{0}</a:fillStyleLst><a:lnStyleLst>{1}</a:lnStyleLst><a:effectStyleLst>{2}</a:effectStyleLst><a:bgFillStyleLst>{0}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#, fill.repeat(3), line.repeat(3), "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3))));
    parts.push(("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&[("slideLayout", "../slideLayouts/slideLayout1.xml"), ("slideLayout", "../slideLayouts/slideLayout2.xml"), ("theme", "../theme/theme1.xml")])));
    parts.push(("ppt/slideMasters/slideMaster1.xml".into(), format!(r#"{HEAD}<p:sldMaster {ns}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}{}{}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/><p:sldLayoutId id="2147483650" r:id="rId2"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>"#,
        shape(2, "Title", r#"type="title""#, Some(title), hint), shape(3, "Body", r#"type="body" idx="1""#, Some(content), hint), level(4000, "<a:buNone/>", "tx2", "+mj-lt"), level(2400, r#"<a:buFont typeface="Arial"/><a:buChar char="•"/>"#, "tx1", "+mn-lt"))));
    parts.push(("ppt/slideLayouts/slideLayout1.xml".into(), layout("title", "Title Slide", shape(2, "Title", r#"type="ctrTitle""#, Some(front), hint) + &shape(3, "Subtitle", r#"type="subTitle" idx="1""#, Some(under), hint))));
    parts.push(("ppt/slideLayouts/slideLayout2.xml".into(), layout("obj", "Title and Content", shape(2, "Title", r#"type="title""#, None, hint) + &shape(3, "Content", r#"idx="1""#, None, hint))));
    for n in [1, 2] { parts.push((format!("ppt/slideLayouts/_rels/slideLayout{n}.xml.rels"), rels(&[("slideMaster", "../slideMasters/slideMaster1.xml")]))); }
    for (n, (head, body)) in deck.iter().enumerate() {
        let opening = n == 0 && deck.len() > 1 && body.len() <= 1;
        // PowerPoint shrinks text only once someone edits it.
        // The box is 828 by 342 points, a letter about half as wide as it is high.
        let fits = |pt: usize| body.iter().map(|l| (l.chars().count() * pt / 2).div_ceil(780).max(1) * pt * 23 / 20 + pt * 7 / 20).sum::<usize>() <= 335;
        let size = if opening || fits(24) { String::new() } else { format!(r#" sz="{}00""#, [20, 18, 16, 14].into_iter().find(|pt| fits(*pt)).unwrap_or(12)) };
        let paras: String = body.iter().map(|l| {
            let (plain, t) = bullet(l).or_else(|| numbered(l)).map_or((opening, l.trim()), |t| (false, t));
            let mark = if numbered(l).is_some() { r#"<a:pPr marL="400050" indent="-400050"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr>"# } else if plain { r#"<a:pPr marL="0" indent="0"><a:buNone/></a:pPr>"# } else { "" };
            format!("<a:p>{mark}{}</a:p>", runs(t, &size))
        }).collect();
        let (first, second) = if opening { (r#"type="ctrTitle""#, r#"type="subTitle" idx="1""#) } else { (r#"type="title""#, r#"idx="1""#) };
        let body = if body.is_empty() { String::new() } else { shape(3, "Content", second, None, &paras) };
        parts.push((format!("ppt/slides/slide{}.xml", n + 1), format!(r#"{HEAD}<p:sld {ns}><p:cSld><p:spTree>{TREE}{}{body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#, shape(2, "Title", first, None, &format!("<a:p>{}</a:p>", runs(head, ""))))));
        parts.push((format!("ppt/slides/_rels/slide{}.xml.rels", n + 1), rels(&[("slideLayout", if opening { "../slideLayouts/slideLayout1.xml" } else { "../slideLayouts/slideLayout2.xml" })])));
    }
    parts
}

fn crc(data: &[u8]) -> u32 { !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })) }
/// A zip archive without compression, which Office reads just as well.
fn zip(parts: &Parts) -> Vec<u8> {
    let (mut out, mut index) = (vec![], vec![]);
    for (name, text) in parts {
        let (at, size) = (out.len() as u32, (text.len() as u32).to_le_bytes());
        // Version 2.0, names in UTF-8, stored, 1 January 1980.
        let mut common = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0];
        for v in [crc(text.as_bytes()).to_le_bytes(), size, size] { common.extend(v); }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend([0, 0]);
        out.extend(b"PK\x03\x04"); out.extend(&common); out.extend(name.as_bytes()); out.extend(text.as_bytes());
        index.extend(b"PK\x01\x02\x14\x00"); index.extend(&common); index.extend([0; 10]); index.extend(at.to_le_bytes()); index.extend(name.as_bytes());
    }
    let (at, count) = ((out.len() as u32).to_le_bytes(), (parts.len() as u16).to_le_bytes());
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0"); out.extend(count); out.extend(count); out.extend((index.len() as u32).to_le_bytes()); out.extend(at); out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(p: Parts, name: &str) -> String { p.into_iter().find(|(n, _)| n == name).unwrap().1 }

    #[test]
    fn the_archive_is_a_real_zip() {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926);
        assert!(build("a.txt", "x").is_none());
        assert!(build("C:\\A.DOCX", "x").unwrap().starts_with(b"PK\x03\x04"));
    }
    #[test]
    fn numbers_count_and_codes_stay_text() {
        assert_eq!(number("12.5"), Some((12.5, 0)));
        assert_eq!(number("20%"), Some((0.2, 2)));
        for s in ["007", "", "-", "1.2.3", "12a", "9876543210123456"] { assert_eq!(number(s), None, "{s}"); }
        assert_eq!([0, 25, 26, 701, 702].map(column), ["A", "Z", "AA", "ZZ", "AAA"]);
        let s = part(excel("Item\tCost\nRent & food\t15000\nTotal\t=SUM(B2:B2)"), "xl/worksheets/sheet1.xml");
        assert!(s.contains("Rent &amp; food") && s.contains(r#"<c r="B2" s="0"><v>15000</v>"#) && s.contains("<f>SUM(B2:B2)</f>"), "{s}");
    }
    #[test]
    fn a_second_list_counts_from_one_again() {
        let d = part(word("# Plan\n1. a\n\n2. b\ntext <x>\n1. c\n| A | B |\n|---|---|\n| 1 | **2** |"), "word/document.xml");
        assert_eq!((d.matches(r#"w:numId w:val="2""#).count(), d.matches(r#"w:numId w:val="3""#).count(), d.matches("<w:tr>").count()), (2, 1, 2));
        assert!(d.contains("text &lt;x&gt;") && !d.contains("**") && !d.contains("---"));
    }
    #[test]
    fn each_heading_is_a_slide() {
        let p = slides("# Water\nA short talk\n# Rain\n- one\n- two");
        assert_eq!(p.iter().filter(|(n, _)| n.starts_with("ppt/slides/slide")).count(), 2);
    }
    /// SKYFALL_OFFICE_DIR: where samples go that Office itself then opens.
    #[test]
    #[ignore = "writes sample files for Office to open"]
    fn samples() {
        let dir = std::path::PathBuf::from(std::env::var("SKYFALL_OFFICE_DIR").unwrap());
        let long: String = (1..15).map(|n| format!("- Point {n} is a longer sentence that needs some room on the slide\n")).collect();
        for (name, text) in [("a.docx", "# Trip to Jaipur\nA **short** plan & more.\n\n## Day 1\n1. Amber Fort\n2. Lunch\n\n## Day 2\n1. City Palace\n- Water\n- Hat\n| Item | Cost |\n|---|---|\n| Train | 750 |\nThe end. नमस्ते"),
            ("b.xlsx", "Item\tCost\tShare\nRent\t15000\t60%\nFood & <more>\t6000\t12.5%\nCode\t007\t\nTotal\t=SUM(B2:B3)\t=C2+C3"), ("c.pptx", &format!("# The Water Cycle\nFor class 6\n# How it works\n- **Sun** heats the sea\n- Clouds form\n# Steps\n1. Up\n2. Down\n# Long\n{long}")), ("d.docx", ""), ("e.xlsx", ""), ("f.pptx", "")] {
            std::fs::write(dir.join(name), build(name, text).unwrap()).unwrap();
        }
    }
}
