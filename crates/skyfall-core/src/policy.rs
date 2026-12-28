//! Decides whether an action may run. This is code, not a prompt: the model cannot talk its way past it.
use crate::{Action, Mode, UiElement, WindowInfo, WindowOp};
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin { /** Spoken, typed or clicked by the user and parsed locally. */ User, /** Requested by a model. */ Agent, Workflow }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict { Allow, Approve { reason: String }, Deny { reason: String } }

/// What the action would land on, looked up just before it runs.
#[derive(Clone, Debug, Default)]
pub struct Target { pub window: Option<WindowInfo>, pub element: Option<UiElement> }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    /// Apps no agent may touch or see.
    pub blocked_apps: Vec<String>,
}

const COMMIT_WORDS: &[&str] = &[
    "send", "submit", "post", "publish", "tweet", "reply", "share", "pay", "buy", "purchase", "order", "checkout", "subscribe",
    "transfer", "withdraw", "donate", "confirm", "delete", "remove", "erase", "discard", "format", "uninstall", "reset", "authorize",
    "approve", "allow", "grant", "install", "unsubscribe", "deactivate", "merge", "deploy", "bhejo",
];
const SETTINGS_APPS: &[&str] = &["systemsettings", "regedit", "mmc", "control", "taskmgr", "secpol", "gpedit", "services"];
const SHELL_APPS: &[&str] = &["cmd", "powershell", "pwsh", "windowsterminal", "conhost", "wt", "wsl", "bash", "mintty", "powershell_ise"];
const MESSAGING: &[&str] = &["whatsapp", "slack", "discord", "teams", "ms-teams", "telegram", "signal", "outlook", "olk", "thunderbird", "messenger"];
const MESSAGING_TITLES: &[&str] = &["gmail", "outlook", "whatsapp", "slack", "discord", "messenger", "telegram", "linkedin", "instagram", "messages", " / x", "chatgpt", "claude"];

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
}

fn commits(name: &str) -> bool { words(name).any(|w| COMMIT_WORDS.contains(&w.as_str())) }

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

pub fn judge(a: &Action, origin: Origin, mode: Mode, t: &Target, perms: &Permissions) -> Verdict {
    use Action::*;
    let deny = |r: &str| Verdict::Deny { reason: r.into() };
    let ask = |r: String| Verdict::Approve { reason: r };

    if matches!(mode, Mode::Ask | Mode::Guide) {
        return deny("Ask and Guide modes only look and explain. Switch to Execute mode to act");
    }
    if let OpenUrl { url } = a && !web_url(url) { return deny("only http and https links can be opened"); }
    if let Some(w) = &t.window && origin != Origin::User && listed(&w.app, &perms.blocked_apps) {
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
        // A drag presses and lets go too, so one that does not move is a click.
        Click { .. } | InvokeElement { .. } | Drag { .. } => presses(t).map_or(Verdict::Allow, |r| ask(format!("Click {r}{}", on(&t.window)))),
        // A tab moves to the next field, which may be a password field nobody checked.
        TypeText { text } | SetElementText { text, .. } if text.contains('\t') => deny("typed text cannot contain tabs; fill one field at a time"),
        // A newline submits in most places, so typed text can send a message or run a command by itself. Setting a field's
        // value presses nothing; where that does not work, a text with line breaks is refused instead of typed.
        TypeText { text } if text.contains(['\n', '\r']) && !harmless_enter(t) =>
            ask(format!("Type text with a line break, which may send or submit it{}", on(&t.window))),
        Hotkey { keys } => judge_hotkey(keys, t, &on(&t.window)),
        _ => Verdict::Allow,
    }
}

/// Why pressing this needs a yes.
fn presses(t: &Target) -> Option<String> {
    match &t.element {
        Some(e) if commits(&e.name) => Some(format!("\"{}\"", e.name)),
        Some(e) if e.name.trim().is_empty() && PRESSABLE.contains(&e.role.as_str()) => Some(format!("an unlabelled {}", e.role)),
        None => Some("a spot Skyfall could not identify".into()),
        _ => None,
    }
}
const PRESSABLE: &[&str] = &["button", "hyperlink", "menuitem", "splitbutton"];

/// Enter submits, runs or sends in most places, so only the places where it is known to do less go without a question.
fn harmless_enter(t: &Target) -> bool {
    let (Some(w), Some(e)) = (&t.window, &t.element) else { return false };
    if messaging(w) || commits(&e.name) { return false; }
    let field = matches!(e.role.as_str(), "edit" | "combobox");
    // The Start menu, Run and Explorer's address bar start programs.
    let looks_up = words(&e.name).any(|w| matches!(w.as_str(), "search" | "find" | "address")) && BROWSERS.contains(&w.app.as_str());
    (EDITORS.contains(&w.app.as_str()) && matches!(e.role.as_str(), "edit" | "document")) || (field && looks_up)
        || (PRESSABLE.contains(&e.role.as_str()) && BROWSERS.contains(&w.app.as_str()) && presses(t).is_none())
}
const EDITORS: &[&str] = &["notepad", "wordpad", "winword", "excel", "powerpnt", "onenote", "soffice", "notepad++", "obsidian"];
const BROWSERS: &[&str] = &["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc"];

fn judge_hotkey(keys: &[String], t: &Target, on: &str) -> Verdict {
    let k: Vec<String> = keys.iter().map(|k| key_name(k)).collect();
    let has = |n: &str| k.iter().any(|x| x == n);
    let combo = k.join("+");
    let ask = |why: &str| Verdict::Approve { reason: format!("Press {combo}{why}{on}") };
    if has("win") && (has("r") || has("x")) { return ask(", which can run commands"); }
    if (has("alt") && has("f4")) || (has("shift") && has("delete")) { return ask(""); }
    // With Ctrl it is "send" almost everywhere.
    if has("enter") && (has("ctrl") || !harmless_enter(t)) { return ask(", which may send or submit"); }
    if has("space") && t.element.as_ref().is_some_and(|e| PRESSABLE.contains(&e.role.as_str()) || commits(&e.name)) && presses(t).is_some() { return ask(", which presses this button"); }
    if has("delete") && t.window.as_ref().is_some_and(|w| w.app == "explorer") { return ask(", which deletes the selected files"); }
    Verdict::Allow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MouseButton;

    fn at(app: &str, title: &str, role: &str, name: &str) -> Target {
        Target {
            window: Some(WindowInfo { app: app.into(), title: title.into(), ..Default::default() }),
            element: Some(UiElement { role: role.into(), name: name.into(), ..Default::default() }),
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
        for t in [at("chrome", "YouTube", "combobox", "Search"), at("msedge", "New tab", "edit", "Address and search bar"), at("chrome", "Shop", "hyperlink", "Next page")] { assert_eq!(agent(key("enter"), &t), Verdict::Allow); }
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
