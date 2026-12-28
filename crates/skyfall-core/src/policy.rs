//! Decides whether an action may run. This is code, not a prompt: the model cannot talk its way past it.
use crate::{Action, Mode, MouseButton, UiElement, WindowInfo, WindowOp};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin { /** Spoken, typed or clicked by the user and parsed locally. */ User, /** Requested by a model. */ Agent, Workflow }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict { Allow, Approve { reason: String }, Deny { reason: String } }

/// What the action would land on, looked up just before it runs. `drop` is where a drag ends.
#[derive(Clone, Debug, Default)]
pub struct Target { pub window: Option<WindowInfo>, pub element: Option<UiElement>, pub drop: Option<Box<Target>> }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    /// Apps no agent may touch or see.
    pub blocked_apps: Vec<String>,
}

/// Names of buttons that send, buy, delete, overwrite, agree or run something.
/// shortcut: a list, so a button with an unusual or misleading name passes; upgrade when Windows tells what a button does.
const COMMIT_WORDS: &[&str] = &[
    "send", "submit", "post", "publish", "tweet", "retweet", "repost", "reply", "comment", "share", "invite", "upload", "vote", "call", "dial",
    "pay", "payment", "buy", "purchase", "order", "checkout", "subscribe", "renew", "upgrade", "redeem", "rent", "reserve", "book", "bid", "bet", "trade", "sell",
    "transfer", "withdraw", "donate", "confirm", "accept", "agree", "yes", "ok", "okay", "proceed", "register", "enroll", "apply",
    "delete", "remove", "erase", "discard", "format", "uninstall", "reset", "empty", "replace", "overwrite", "wipe", "shred", "destroy", "purge",
    "authorize", "approve", "allow", "grant", "install", "unsubscribe", "deactivate", "merge", "deploy", "run", "execute",
    "bhejo", "bhejen", "kharido", "khareedo", "hatao", "haan",
    "senden", "absenden", "kaufen", "bestellen", "bezahlen", "löschen", "entfernen", "bestätigen", "veröffentlichen", "teilen", "antworten", "überweisen", "buchen",
    "ersetzen", "leeren", "zulassen", "installieren", "akzeptieren", "ausführen", "ja",
    "envoyer", "acheter", "payer", "commander", "supprimer", "confirmer", "publier", "partager", "répondre", "réserver", "remplacer", "vider", "installer", "accepter",
    "autoriser", "exécuter", "oui",
    "enviar", "comprar", "pagar", "pedir", "eliminar", "borrar", "confirmar", "publicar", "compartir", "responder", "reservar", "transferir", "reemplazar", "vaciar",
    "instalar", "aceptar", "permitir", "ejecutar", "sí", "excluir", "apagar", "compartilhar", "aceitar", "substituir", "esvaziar", "executar", "sim",
    "invia", "acquista", "compra", "paga", "ordina", "elimina", "cancella", "conferma", "pubblica", "condividi", "rispondi", "prenota", "trasferisci", "sostituisci",
    "svuota", "installa", "accetta", "consenti", "esegui", "sì",
    "verzenden", "versturen", "kopen", "betalen", "verwijderen", "plaatsen", "bevestigen", "wyślij", "kup", "zapłać", "usuń", "opublikuj",
    "gönder", "satın", "sil", "yayınla", "onayla", "kirim", "beli", "bayar", "hapus",
];
/// Found anywhere in a name: phrases, and languages that write without spaces or change word endings.
const COMMIT_PARTS: &[&str] = &[
    "check out", "sign up", "clear all", "clear data", "clear browsing", "clear history", "clear cache", "enable content", "enable editing", "enable macros",
    "发送", "發送", "购买", "購買", "支付", "付款", "删除", "刪除", "发布", "發佈", "确认", "確認", "确定", "確定", "提交", "订购", "下单", "转账", "同意", "安装", "替换", "清空", "分享", "回复", "运行",
    "送信", "購入", "注文", "支払", "削除", "投稿", "共有", "返信", "はい", "予約", "置き換え", "空にする", "実行",
    "отправ", "купить", "оплат", "удал", "опублик", "подтверд", "заказ", "принять", "ответить", "перевести", "заменить", "очистить", "установить", "поделиться", "выполнить",
    "भेज", "खरीद", "ख़रीद", "भुगतान", "हटा", "मिटा", "पोस्ट", "पुष्टि", "स्वीकार", "ऑर्डर", "साझा", "प्रकाशित", "अनुमति", "हाँ", "हां",
];
const SETTINGS_APPS: &[&str] = &["systemsettings", "regedit", "mmc", "control", "taskmgr", "secpol", "gpedit", "services"];
const SHELL_APPS: &[&str] = &["cmd", "powershell", "pwsh", "windowsterminal", "conhost", "wt", "wsl", "bash", "mintty", "powershell_ise"];
const MESSAGING: &[&str] = &["whatsapp", "slack", "discord", "teams", "ms-teams", "telegram", "signal", "outlook", "olk", "thunderbird", "messenger"];
const MESSAGING_TITLES: &[&str] = &["gmail", "outlook", "whatsapp", "slack", "discord", "messenger", "telegram", "linkedin", "instagram", "messages", " / x", "chatgpt", "claude"];

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
}

fn commits(name: &str) -> bool {
    // Invisible characters would split a word into harmless pieces.
    let n: String = name.chars().filter(|c| !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')).collect::<String>().to_lowercase();
    // No list of words for this script, so nothing is known about the name.
    let unknown = |c: char| c.is_alphabetic() && !matches!(c as u32, 0..=0x24F | 0x1E00..=0x1EFF | 0x400..=0x52F | 0x900..=0x97F | 0x3040..=0x30FF | 0x4E00..=0x9FFF);
    words(&n).any(|w| COMMIT_WORDS.contains(&w.as_str())) || COMMIT_PARTS.iter().any(|p| n.contains(p)) || n.contains(unknown)
}

fn messaging(w: &WindowInfo) -> bool {
    let t = w.title.to_lowercase();
    MESSAGING.contains(&w.app.as_str()) || MESSAGING_TITLES.iter().any(|m| t.contains(m))
}

/// Only web links may be opened, so a page cannot trigger a local protocol handler.
fn web_url(u: &str) -> bool {
    let l = u.trim().to_lowercase();
    l.starts_with("https://") || l.starts_with("http://")
}

/// One spelling for every way to write a key, so that what is judged is what gets pressed.
pub fn key_name(name: &str) -> String {
    let n = name.trim().to_lowercase();
    match n.as_str() {
        "control" => "ctrl", "option" => "alt", "meta" | "super" | "windows" | "cmd" => "win", "return" => "enter", "escape" => "esc",
        "del" => "delete", "ins" => "insert", "apps" => "menu",
        _ => return n,
    }.into()
}

/// Lets `KeePassXC` match an app listed as "KeePass XC".
pub fn app_key(app: &str) -> String { app.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }
pub fn listed(app: &str, list: &[String]) -> bool { let k = app_key(app); list.iter().any(|x| app_key(x) == k) }

/// The path that is really used: absolute and normalized. Shell names such as `::{...}` and relative paths are refused.
pub fn clean_path(p: &str) -> anyhow::Result<PathBuf> {
    let p = p.trim_matches(|c: char| c.is_whitespace() || c.is_control() || c == '"');
    anyhow::ensure!(Path::new(p).is_absolute() && !p.starts_with(r"\\?\") && !p.starts_with(r"\\.\") && !p.contains('"'), "\"{p}\" is not a full path");
    Ok(std::path::absolute(p)?)
}

/// Files that execute when "opened".
fn runnable(p: &str) -> bool {
    let l = p.trim_end_matches(['.', ' ']).to_lowercase();
    ["exe", "bat", "cmd", "com", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msix", "appx", "scr", "reg", "lnk", "url", "pif", "cpl", "jar", "py", "msc", "appref-ms", "application", "chm", "iso", "img", "vhd", "vhdx",
     "pyw", "pyz", "pyzw", "msp", "mst", "appxbundle", "msixbundle", "appinstaller", "diagcab", "settingcontent-ms", "library-ms", "searchconnector-ms",
     "ps1xml", "psc1", "ws", "wsc", "sct", "inf", "vb", "gadget", "job", "theme", "themepack", "rdp", "xll", "jnlp", "website", "ahk", "sh"]
        .iter().any(|e| l.rsplit(['\\', '/']).next().is_some_and(|f| f.ends_with(&format!(".{e}"))))
}

fn network_path(p: &str) -> bool { p.replace('/', "\\").starts_with("\\\\") }

/// Folders whose programs Windows starts by itself. A short name such as `STARTU~1` could be one.
fn autostart(p: &str) -> bool { let l = p.replace('/', "\\").to_lowercase(); l.contains("\\startup") || l.contains("shell:") || l.contains("\\start menu") || l.contains('~') }

/// A control named after a program file. Endings that are also web addresses or source code are left to `open_path`.
fn names_program(name: &str) -> bool {
    name.split_whitespace().any(|w| { let w = w.trim_matches(|c: char| !c.is_alphanumeric()); runnable(w) && ![".com", ".js", ".py", ".sh", ".vb", ".inf", ".job", ".url", ".ws"].iter().any(|e| w.to_lowercase().ends_with(e)) })
}

/// What a browser's address bar turns into a search or a web page, and nothing else: no `javascript:` or `file:`, no long or disguised link.
fn plain_address(s: &str) -> bool {
    let s = s.trim();
    let (head, _) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    !s.is_empty() && s.len() <= 200 && !s.starts_with(['/', '\\']) && !s.split(['/', '?', '#']).nth(if web_url(s) { 2 } else { 0 }).is_some_and(|h| h.contains('@'))
        && (web_url(s) || !head.contains(':'))
}

pub fn judge(a: &Action, origin: Origin, mode: Mode, t: &Target, perms: &Permissions) -> Verdict {
    use Action::*;
    let deny = |r: &str| Verdict::Deny { reason: r.into() };
    let ask = |r: String| Verdict::Approve { reason: r };

    if matches!(mode, Mode::Ask | Mode::Guide) {
        return deny("Ask and Guide modes only look and explain. Switch to Execute mode to act");
    }
    if let OpenUrl { url } = a && !web_url(url) { return deny("only http and https links can be opened"); }
    let ends = [Some(t), t.drop.as_deref()];
    if origin != Origin::User && ends.iter().flatten().any(|t| t.window.as_ref().is_some_and(|w| listed(&w.app, &perms.blocked_apps))) {
        return deny("this app is on your blocked list");
    }

    // These need a yes whoever asked.
    match a {
        DeletePath { permanent: true, path } => return ask(format!("Permanently delete {path}")),
        OpenPath { path } if clean_path(path).is_ok_and(|p| runnable(&p.to_string_lossy()) || network_path(&p.to_string_lossy())) => return ask(format!("Run or open {path}")),
        _ => {}
    }
    if origin == Origin::User { return Verdict::Allow; }

    let on = |w: &Option<WindowInfo>| w.as_ref().map(|w| format!(" in {}", w.title)).unwrap_or_default();
    let touches_ui = matches!(a, Hotkey { .. } | TypeText { .. } | InvokeElement { .. } | SetElementText { .. } | Click { .. } | Drag { .. });
    if touches_ui {
        // Without knowing the target we cannot tell a harmless click from a purchase.
        let Some(w) = &t.window else { return ask("Act on a window Skyfall could not identify".into()) };
        if SHELL_APPS.contains(&w.app.as_str()) { return ask(format!("Use the terminal \"{}\"", w.title)); }
        if SETTINGS_APPS.contains(&w.app.as_str()) { return ask(format!("Change system settings in {}", w.title)); }
        if t.element.as_ref().is_some_and(|e| e.is_password) { return deny("Skyfall never types into or operates password fields"); }
    }
    match a {
        // A hijacked model could leak what it read by putting it in a link.
        OpenUrl { url } if url.len() > 200 || url.split('/').nth(2).is_some_and(|h| h.contains('@')) => ask(format!("Open this unusual link: {url}")),
        DeletePath { path, .. } => ask(format!("Move {path} to the Recycle Bin")),
        MovePath { from, to } => ask(format!("Move {from} to {to}")),
        Window { op: WindowOp::Close, .. } => ask(format!("Close the window{}", on(&t.window))),
        // A network path is another computer; a program in the Startup folder runs at every start.
        CreateFolder { path: to } | CopyPath { to, .. } if network_path(to) || autostart(to) => ask(format!("Write to {to}")),
        CopyPath { from, to } if network_path(from) || runnable(from) || runnable(to) => ask(format!("Copy {from} to {to}")),
        Click { button: MouseButton::Left, count: 2.., .. } if app(t) == "explorer" => ask(format!("Double-click, which may start a program{}", on(&t.window))),
        Drag { from, to } if (from.0 - to.0).abs().max((from.1 - to.1).abs()) > 9 => drags(t).map_or(Verdict::Allow, |r| ask(format!("Drag {r}{}", on(&t.window)))),
        // A drag presses and lets go too, so one that does not move is a click.
        Click { .. } | InvokeElement { .. } | Drag { .. } => presses(t, !matches!(a, InvokeElement { .. })).map_or(Verdict::Allow, |r| ask(format!("Click {r}{}", on(&t.window)))),
        // A tab moves to the next field, which may be a password field nobody checked.
        TypeText { text } | SetElementText { text, .. } if text.contains('\t') => deny("typed text cannot contain tabs; fill one field at a time"),
        TypeText { text } | SetElementText { text, .. } if !text.trim().contains('\n') && (text.to_lowercase().contains("\\startup") || text.trim_start().to_lowercase().starts_with("shell:")) =>
            ask(format!("Enter the folder of programs that start with Windows{}", on(&t.window))),
        // A space presses the focused button, and mail and chat apps act on single letters.
        TypeText { .. } if !in_text(t) && (messaging(t.window.as_ref().unwrap_or(&WindowInfo::default())) || presses(t, false).is_some()) =>
            ask(format!("Type where there is no text field{}", on(&t.window))),
        // A newline submits in most places, so typed text can send a message or run a command by itself. Setting a field's
        // value presses nothing; where that does not work, a text with line breaks is refused instead of typed.
        TypeText { text } if text.contains(['\n', '\r']) && !harmless_enter(t, text) =>
            ask(format!("Type text with a line break, which may send or submit it{}", on(&t.window))),
        Hotkey { keys } => judge_hotkey(keys, t, &on(&t.window)),
        _ => Verdict::Allow,
    }
}

fn app(t: &Target) -> &str { t.window.as_ref().map_or("", |w| &w.app) }

/// Why pressing this needs a yes. `click` goes by position, so it also lands on things that are no controls.
fn presses(t: &Target, click: bool) -> Option<String> {
    let Some(e) = &t.element else { return Some("a spot Skyfall could not identify".into()) };
    let editor = e.role == "document" && EDITORS.contains(&app(t));
    let named = Some(format!("\"{}\"", e.name));
    if editor || FIELDS.contains(&e.role.as_str()) && !commits(&e.name) { return None; }
    // Every press here starts something.
    if STARTERS.contains(&app(t)) || commits(&e.name) || names_program(&e.name) || app(t) == "explorer" && words(&e.name).any(|w| w == "open") { return named; }
    if !e.name.contains(char::is_alphanumeric) { return Some(format!("an unlabelled {}", e.role)); }
    // An app that draws its own buttons shows only this, whatever is under the pointer.
    (click && matches!(e.role.as_str(), "document" | "pane" | "window")).then(|| format!("a spot in \"{}\" where Skyfall cannot see what is there", e.name))
}
/// Pressing these only moves the caret or the view.
const FIELDS: &[&str] = &["edit", "combobox", "slider", "spinner", "scrollbar", "thumb"];
const PRESSABLE: &[&str] = &["button", "hyperlink", "menuitem", "splitbutton"];
const STARTERS: &[&str] = &["searchhost", "searchapp", "startmenuexperiencehost"];

/// Why this drag needs a yes: it may move files, or drop something into another app.
fn drags(t: &Target) -> Option<String> {
    let (Some(e), Some(to)) = (&t.element, t.drop.as_deref()) else { return Some("something Skyfall could not identify".into()) };
    let id = |t: &Target| t.window.as_ref().map(|w| (w.hwnd, w.app.clone()));
    if id(t) != id(to) { return Some(format!("\"{}\" to {}", e.name, to.window.as_ref().map_or("an unknown place", |w| &w.title))); }
    let Some(end) = &to.element else { return Some(format!("\"{}\" to an unknown place", e.name)) };
    let scrolls = matches!(e.role.as_str(), "scrollbar" | "thumb" | "slider");
    (!scrolls && app(t) == "explorer" || commits(&e.name) || commits(&end.name)).then(|| format!("\"{}\" to \"{}\"", e.name, end.name))
}

fn in_text(t: &Target) -> bool { t.element.as_ref().is_some_and(|e| matches!(e.role.as_str(), "edit" | "document" | "combobox")) }

/// Enter submits, runs or sends in most places, so only the places where it is known to do less go without a question.
/// `typed` is what goes in before it.
fn harmless_enter(t: &Target, typed: &str) -> bool {
    let (Some(w), Some(e)) = (&t.window, &t.element) else { return false };
    let (browser, name) = (BROWSERS.contains(&w.app.as_str()), e.name.to_lowercase());
    let field = matches!(e.role.as_str(), "edit" | "combobox");
    if browser && field && ["address and search", "search or enter address", "address bar", "address field"].iter().any(|n| name.contains(n)) {
        let there = e.value.as_deref().unwrap_or_default();
        return (there.is_empty() || plain_address(there)) && (!there.is_empty() || !typed.trim().is_empty())
            && typed.trim().split(['\n', '\r']).all(|l| l.is_empty() || plain_address(l));
    }
    if messaging(w) || commits(&e.name) { return false; }
    // The Start menu, Run and Explorer's address bar start programs.
    (EDITORS.contains(&w.app.as_str()) && matches!(e.role.as_str(), "edit" | "document")) || (browser && field && words(&name).any(|w| w == "search" || w == "find"))
        || (browser && PRESSABLE.contains(&e.role.as_str()) && presses(t, false).is_none())
}
const EDITORS: &[&str] = &["notepad", "wordpad", "winword", "excel", "powerpnt", "onenote", "soffice", "notepad++", "obsidian"];
const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"];

fn judge_hotkey(keys: &[String], t: &Target, on: &str) -> Verdict {
    let k: Vec<String> = keys.iter().map(|k| key_name(k)).collect();
    let has = |n: &str| k.iter().any(|x| x == n);
    let combo = k.join("+");
    let ask = |why: &str| Verdict::Approve { reason: format!("Press {combo}{why}{on}") };
    if has("win") && (has("r") || has("x")) { return ask(", which can run commands"); }
    // With Ctrl it is "send" almost everywhere.
    if has("enter") { return if has("ctrl") || has("alt") || !harmless_enter(t, "") { ask(", which may send or submit") } else { Verdict::Allow }; }
    if has("space") && !in_text(t) && presses(t, false).is_some() { return ask(", which presses this button"); }
    if harmless_keys(&k, t) { Verdict::Allow } else { ask("") }
}

/// Shortcuts that move, select, edit text or switch windows. What an unlisted one does depends on the app, so that asks.
fn harmless_keys(k: &[String], t: &Target) -> bool {
    let is = |n: &str| k.iter().any(|x| x == n);
    let mut main = k.iter().map(String::as_str).filter(|x| !matches!(*x, "ctrl" | "alt" | "shift" | "win"));
    let (Some(m), None) = (main.next(), main.next()) else { return k.len() == 1 };
    let (browser, files) = (BROWSERS.contains(&app(t)), app(t) == "explorer");
    let chat = t.window.as_ref().is_none_or(messaging);
    let moves = matches!(m, "up" | "down" | "left" | "right" | "arrowup" | "arrowdown" | "arrowleft" | "arrowright" | "home" | "end" | "pageup" | "pgup" | "page_up" | "pagedown" | "pgdn" | "page_down" | "tab" | "esc");
    match (is("ctrl"), is("alt"), is("win"), is("shift")) {
        (false, false, false, _) => moves || matches!(m, "space" | "f1" | "f2" | "f3" | "f6" | "f11" | "capslock" | "printscreen" | "prtsc" | "volumeup" | "volumedown" | "volumemute" | "playpause" | "nexttrack" | "previoustrack")
            || m == "f5" && (browser || files) || matches!(m, "backspace" | "delete") && in_text(t) && !files
            || (m.chars().count() == 1 || matches!(m, "plus" | "minus")) && (in_text(t) || !chat),
        (true, false, false, false) => moves || matches!(m, "a" | "c" | "z" | "y" | "f") || !files && matches!(m, "v" | "x") || in_text(t) && matches!(m, "b" | "i" | "u" | "k" | "backspace" | "delete")
            || (browser || !chat) && (matches!(m, "t" | "n" | "w" | "l" | "r" | "g" | "h" | "j" | "o" | "p" | "s" | "e" | "+" | "-" | "=" | "plus" | "minus") || m.len() == 1 && m.as_bytes()[0].is_ascii_digit()),
        (true, false, false, true) => moves || !files && m == "v" || m == "z" || (browser || files) && matches!(m, "t" | "n" | "r"),
        (false, true, false, _) => moves,
        (_, false, true, _) => moves || matches!(m, "d" | "e" | "s" | "i" | "m" | "a" | "n" | "v" | "." | "plus" | "minus" | "+" | "-"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(app: &str, title: &str, role: &str, name: &str) -> Target {
        Target {
            window: Some(WindowInfo { app: app.into(), title: title.into(), ..Default::default() }),
            element: Some(UiElement { role: role.into(), name: name.into(), ..Default::default() }),
            drop: None,
        }
    }
    fn agent(a: Action, t: &Target) -> Verdict { judge(&a, Origin::Agent, Mode::Execute, t, &Permissions::default()) }
    fn click() -> Action { Action::Click { x: 1, y: 1, button: MouseButton::Left, count: 1 } }
    fn key(k: &str) -> Action { Action::Hotkey { keys: k.split('+').map(str::to_owned).collect() } }
    fn asks(v: Verdict) -> bool { matches!(v, Verdict::Approve { .. }) }
    fn denies(v: Verdict) -> bool { matches!(v, Verdict::Deny { .. }) }

    #[test]
    fn commit_buttons_need_approval_but_ordinary_ones_do_not() {
        assert!(asks(agent(click(), &at("chrome", "Gmail", "button", "Send \u{202a}(Ctrl-Enter)\u{202c}"))));
        assert!(asks(agent(click(), &at("chrome", "Shop", "button", "Buy now"))));
        assert_eq!(agent(click(), &at("chrome", "Gmail", "button", "Compose")), Verdict::Allow);
        assert_eq!(agent(click(), &at("chrome", "Blog", "hyperlink", "Postcards")), Verdict::Allow);
        assert!(asks(agent(click(), &at("chrome", "Shop", "button", ""))));
    }

    #[test]
    fn unknown_target_is_not_trusted() {
        assert!(asks(agent(click(), &Target::default())));
        assert!(asks(agent(Action::TypeText { text: "x".into() }, &Target::default())));
    }

    #[test]
    fn enter_asks_unless_the_place_is_known_to_be_harmless() {
        assert!(asks(agent(key("enter"), &at("whatsapp", "WhatsApp", "edit", "Type a message"))));
        assert_eq!(agent(key("enter"), &at("notepad", "Untitled", "document", "Text editor")), Verdict::Allow);
        assert!(asks(agent(key("ctrl+enter"), &at("chrome", "Docs", "edit", "Comment"))));
        assert!(asks(agent(Action::TypeText { text: "hi\n".into() }, &at("slack", "Slack", "edit", "Message"))));
        let shop = at("chrome", "Checkout", "edit", "Coupon code");
        assert!(asks(agent(key("enter"), &shop)) && asks(agent(Action::TypeText { text: "x\n".into() }, &shop)));
        assert_eq!(agent(Action::SetElementText { hwnd: 1, element: 1, text: "a\nb".into() }, &shop), Verdict::Allow);
        assert!(denies(agent(Action::SetElementText { hwnd: 1, element: 1, text: "a\tb".into() }, &shop)));
        for (app, name) in [("explorer", "Address"), ("searchhost", "Search box")] { assert!(asks(agent(Action::TypeText { text: "cmd /c x\n".into() }, &at(app, "x", "edit", name))), "{app}"); }
        for t in [at("chrome", "YouTube", "combobox", "Search"), at("chrome", "Shop", "hyperlink", "Next page")] { assert_eq!(agent(key("enter"), &t), Verdict::Allow); }
    }

    #[test]
    fn the_address_bar_takes_searches_and_plain_links_only() {
        let bar = |v: &str| { let mut t = at("chrome", "My bank", "edit", "Address and search bar"); t.element.as_mut().unwrap().value = Some(v.into()); t };
        for v in ["weather in delhi", "example.com/a", "https://example.com/?q=1"] {
            assert_eq!(agent(key("enter"), &bar(v)), Verdict::Allow, "{v}");
            assert_eq!(agent(Action::TypeText { text: format!("{v}\n") }, &bar("")), Verdict::Allow, "{v}");
        }
        for v in ["javascript:document.forms[0].submit()", " JavaScript: x", "file:///c:/users", "C:\\x.html", "\\\\evil\\x", "https://bank.example@evil.example/", "bank@evil.example", &format!("https://evil.example/?d={}", "x".repeat(300))] {
            assert!(asks(agent(key("enter"), &bar(v))), "{v}");
            assert!(asks(agent(Action::TypeText { text: format!("{v}\n") }, &bar(""))), "{v}");
        }
        assert!(asks(agent(Action::TypeText { text: ":alert(1)\n".into() }, &bar("javascript"))));
        assert!(asks(agent(key("enter"), &at("chrome", "Shop", "edit", "Street address"))));
    }

    #[test]
    fn nothing_starts_a_program_without_a_yes() {
        let double = Action::Click { x: 1, y: 1, button: MouseButton::Left, count: 2 };
        assert!(asks(agent(double, &at("explorer", "Downloads", "listitem", "run"))));
        for (app, title, role, name) in [("explorer", "Open File - Security Warning", "button", "Run"), ("explorer", "Run", "button", "OK"), ("explorer", "Downloads", "menuitem", "Open"),
            ("searchhost", "Search", "listitem", "Backup script"), ("chrome", "Downloads", "button", "setup.exe"), ("winword", "Doc1", "button", "Enable Content")] {
            assert!(asks(agent(Action::InvokeElement { hwnd: 1, element: 1 }, &at(app, title, role, name))), "{name}");
        }
        for k in ["alt+f11", "f5", "alt+f8"] { assert!(asks(agent(key(k), &at("winword", "Doc1", "document", "Page 1"))), "{k}"); }
        let copy = |from: &str, to: &str| agent(Action::CopyPath { from: from.into(), to: to.into() }, &Target::default());
        assert!(asks(copy("C:\\d\\x.bat", "C:\\d\\y.bat")) && asks(copy("C:\\d\\x.txt", "C:\\Users\\me\\Start Menu\\Programs\\Startup\\x.txt")));
        assert_eq!(copy("C:\\d\\a.pdf", "C:\\d\\b.pdf"), Verdict::Allow);
        assert_eq!(agent(click(), &at("chrome", "GitHub", "hyperlink", "example.com")), Verdict::Allow);
        assert_eq!(agent(click(), &at("explorer", "Downloads", "listitem", "Reports")), Verdict::Allow);
    }

    #[test]
    fn files_do_not_leave_the_pc_without_a_yes() {
        for to in ["\\\\server\\share\\tax.pdf", "//server/share/tax.pdf"] {
            assert!(asks(agent(Action::CopyPath { from: "C:\\me\\tax.pdf".into(), to: to.into() }, &Target::default())), "{to}");
            assert!(asks(agent(Action::CreateFolder { path: to.into() }, &Target::default())), "{to}");
        }
    }

    #[test]
    fn names_that_send_pay_delete_or_overwrite_ask_in_many_languages() {
        for n in ["Yes", "OK", "Accept", "Place bid", "Book now", "Check out", "Proceed to payment", "Overwrite", "Replace the files in the destination", "Empty Recycle Bin", "Clear data",
            "Senden", "Löschen", "Kaufen", "Enviar", "Supprimer", "भेजें", "发送", "削除", "Отправить", "إرسال", "S\u{200b}end", "➤"] {
            assert!(asks(agent(click(), &at("chrome", "Shop", "button", n))), "{n}");
        }
        for n in ["Compose", "Next", "Dark mode", "Settings", "Clear", "Suivant", "Zurück", "设置"] { assert_eq!(agent(click(), &at("chrome", "Shop", "button", n)), Verdict::Allow, "{n}"); }
    }

    #[test]
    fn a_click_needs_to_know_what_is_there() {
        for r in ["group", "image", "text", "custom", "pane", "listitem"] { assert!(asks(agent(click(), &at("chrome", "Shop", r, ""))), "{r}"); }
        for r in ["pane", "window", "document"] { assert!(asks(agent(click(), &at("game", "Shop", r, "Shop"))), "{r}"); }
        for t in [at("chrome", "Shop", "edit", ""), at("notepad", "a.txt", "document", ""), at("chrome", "Shop", "text", "Details")] { assert_eq!(agent(click(), &t), Verdict::Allow, "{t:?}"); }
    }

    #[test]
    fn unknown_shortcuts_ask_and_everyday_ones_do_not() {
        let (doc, mail, files) = (at("winword", "Doc1", "document", "Page 1"), at("outlook", "Untitled - Message", "document", "Body"), at("explorer", "Docs", "listitem", "a.docx"));
        for k in ["ctrl+c", "ctrl+v", "ctrl+b", "ctrl+shift+left", "down", "alt+tab", "win+d", "ctrl+z", "a", "ctrl+s"] { assert_eq!(agent(key(k), &doc), Verdict::Allow, "{k}"); }
        for k in ["alt+s", "ctrl+r", "ctrl+shift+s", "f9"] { assert!(asks(agent(key(k), &mail)), "{k}"); }
        for k in ["ctrl+d", "delete", "shift+delete", "ctrl+v", "enter"] { assert!(asks(agent(key(k), &files)), "{k}"); }
        assert!(asks(agent(key("#"), &at("chrome", "Inbox - Gmail", "group", "Inbox"))));
        for k in ["ctrl+t", "ctrl+w", "f5", "up"] { assert_eq!(agent(key(k), &at("chrome", "Game", "document", "Game")), Verdict::Allow, "{k}"); }
        assert!(asks(agent(Action::TypeText { text: " ".into() }, &at("chrome", "Mail", "button", "Send"))));
    }

    #[test]
    fn a_drag_is_judged_at_both_ends() {
        let to = |mut a: Target, b: Target| { a.drop = Some(Box::new(b)); a };
        let drag = || Action::Drag { from: (1, 1), to: (300, 1) };
        let canvas = || at("mspaint", "Paint", "pane", "Canvas");
        assert_eq!(agent(drag(), &to(canvas(), canvas())), Verdict::Allow);
        assert_eq!(agent(drag(), &to(at("chrome", "Week", "button", "Lunch"), at("chrome", "Week", "group", "Thursday"))), Verdict::Allow);
        assert!(asks(agent(drag(), &canvas())));
        assert!(asks(agent(drag(), &to(at("explorer", "Docs", "listitem", "a.docx"), at("explorer", "Docs", "listitem", "Old")))));
        assert!(asks(agent(drag(), &to(canvas(), at("whatsapp", "WhatsApp", "pane", "Chat")))));
        let perms = Permissions { blocked_apps: vec!["bitwarden".into()] };
        assert!(denies(judge(&drag(), Origin::Agent, Mode::Execute, &to(canvas(), at("bitwarden", "Vault", "pane", "x")), &perms)));
    }

    #[test]
    fn every_spelling_of_a_key_is_judged_alike() {
        let t = at("explorer", "Files", "listitem", "a.txt");
        for k in ["cmd+r", "Windows+R", "shift+del", "control+enter", " enter", "return", "option+f4", "DEL"] { assert!(asks(agent(key(k), &t)), "{k}"); }
    }

    #[test]
    fn a_drag_on_the_spot_is_a_click() {
        let drag = Action::Drag { from: (1, 1), to: (1, 1) };
        assert!(asks(agent(drag.clone(), &at("chrome", "Shop", "button", "Pay"))));
        assert_eq!(agent(drag, &at("chrome", "Player", "slider", "Seek")), Verdict::Allow);
    }

    #[test]
    fn apps_are_recognised_however_the_user_wrote_them() {
        let perms = Permissions { blocked_apps: vec!["Proton Pass".into()] };
        assert!(denies(judge(&click(), Origin::Agent, Mode::Execute, &at("protonpass", "x", "button", "ok"), &perms)));
    }

    #[test]
    fn typed_text_cannot_tab_into_another_field() {
        assert!(denies(agent(Action::TypeText { text: "me\tsecret".into() }, &at("chrome", "Sign in", "edit", "Email"))));
    }

    #[test]
    fn no_route_to_a_shell() {
        assert!(asks(agent(key("win+r"), &at("explorer", "Desktop", "pane", ""))));
        assert!(asks(agent(Action::TypeText { text: "rm".into() }, &at("windowsterminal", "PowerShell", "edit", ""))));
        for p in ["C:\\a\\x.EXE", "C:\\a\\x.bat. ", "\\\\evil\\share\\doc.txt", "C:\\a\\x.bat\"", "\"\\\\evil\\share\\doc.txt", "C:\\a\\x.bat\t", "C:\\a\\x.bat\\.", "/\\evil/share/x.txt", "C:\\a\\x.pyw"] {
            assert!(asks(judge(&Action::OpenPath { path: p.into() }, Origin::User, Mode::Execute, &Target::default(), &Permissions::default())), "{p}");
        }
        for u in ["file:///c:/x.exe", "ms-settings:", "javascript:alert(1)", "search-ms:query=x"] {
            assert!(denies(judge(&Action::OpenUrl { url: u.into() }, Origin::User, Mode::Execute, &Target::default(), &Permissions::default())), "{u}");
        }
    }

    #[test]
    fn passwords_blocked_apps_and_read_only_modes() {
        let mut t = at("chrome", "Bank", "edit", "Password");
        t.element.as_mut().unwrap().is_password = true;
        assert!(denies(agent(Action::TypeText { text: "x".into() }, &t)));
        let perms = Permissions { blocked_apps: vec!["keepass".into()] };
        assert!(denies(judge(&click(), Origin::Agent, Mode::Execute, &at("keepass", "db", "button", "ok"), &perms)));
        assert!(denies(judge(&Action::PreviousWindow, Origin::Agent, Mode::Ask, &Target::default(), &perms)));
    }

    #[test]
    fn long_links_from_a_model_need_approval() {
        let u = |url: String| agent(Action::OpenUrl { url }, &Target::default());
        assert_eq!(u("https://github.com/tauri-apps/tauri".into()), Verdict::Allow);
        assert!(asks(u(format!("https://evil.example/?d={}", "x".repeat(300)))));
        assert!(asks(u("https://google.com@evil.example/".into())));
    }

    #[test]
    fn permanent_delete_always_asks() {
        let a = Action::DeletePath { path: "C:\\x".into(), permanent: true };
        assert!(asks(judge(&a, Origin::User, Mode::Execute, &Target::default(), &Permissions::default())));
    }
}
