//! Decides whether an action may run. This is code, not a prompt: the model cannot talk its way past it.
use crate::{Action, Mode, UiElement, WindowInfo, WindowOp};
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

/// Files that execute when "opened".
fn runnable(p: &str) -> bool {
    let l = p.trim_end_matches(['.', ' ']).to_lowercase();
    ["exe", "bat", "cmd", "com", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msix", "appx", "scr", "reg", "lnk", "url", "pif", "cpl", "jar", "py", "msc", "appref-ms", "application", "chm", "iso", "img", "vhd", "vhdx"]
        .iter().any(|e| l.rsplit(['\\', '/']).next().is_some_and(|f| f.ends_with(&format!(".{e}"))))
}

fn network_path(p: &str) -> bool { p.starts_with("\\\\") || p.starts_with("//") }

pub fn judge(a: &Action, origin: Origin, mode: Mode, t: &Target, perms: &Permissions) -> Verdict {
    use Action::*;
    let deny = |r: &str| Verdict::Deny { reason: r.into() };
    let ask = |r: String| Verdict::Approve { reason: r };

    if matches!(mode, Mode::Ask | Mode::Guide) {
        return deny("Ask and Guide modes only look and explain. Switch to Execute mode to act");
    }
    if let OpenUrl { url } = a && !web_url(url) { return deny("only http and https links can be opened"); }
    if let Some(w) = &t.window && origin != Origin::User && perms.blocked_apps.contains(&w.app) {
        return deny("this app is on your blocked list");
    }

    // These need a yes whoever asked.
    match a {
        DeletePath { permanent: true, path } => return ask(format!("Permanently delete {path}")),
        OpenPath { path } if runnable(path) || network_path(path) => return ask(format!("Run or open {path}")),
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
        Click { .. } | InvokeElement { .. } => match &t.element {
            Some(e) if commits(&e.name) => ask(format!("Click \"{}\"{}", e.name, on(&t.window))),
            Some(e) if e.name.trim().is_empty() && matches!(e.role.as_str(), "button" | "hyperlink" | "menuitem" | "splitbutton") =>
                ask(format!("Click an unlabelled {}{}", e.role, on(&t.window))),
            None => ask(format!("Click a spot Skyfall could not identify{}", on(&t.window))),
            _ => Verdict::Allow,
        },
        // A tab moves to the next field, which may be a password field nobody checked.
        TypeText { text } if text.contains('\t') => deny("typed text cannot contain tabs; fill one field at a time"),
        // A newline submits in most chat boxes, so typed text can send a message by itself.
        TypeText { text } if text.contains(['\n', '\r']) && t.window.as_ref().is_some_and(messaging) =>
            ask(format!("Type text that may send{}", on(&t.window))),
        Hotkey { keys } => judge_hotkey(keys, t, &on(&t.window)),
        _ => Verdict::Allow,
    }
}

fn judge_hotkey(keys: &[String], t: &Target, on: &str) -> Verdict {
    let k: Vec<String> = keys.iter().map(|k| k.to_lowercase()).collect();
    let has = |n: &str| k.iter().any(|x| x == n);
    let combo = k.join("+");
    let win = has("win") || has("meta") || has("super");
    if win && (has("r") || has("x")) { return Verdict::Approve { reason: format!("Press {combo}, which can run commands") }; }
    if (has("alt") && has("f4")) || (has("shift") && has("delete")) { return Verdict::Approve { reason: format!("Press {combo}{on}") }; }
    if has("enter") || has("return") || has("space") {
        let focused_commit = t.element.as_ref().is_some_and(|e| commits(&e.name));
        // Ctrl+Enter is "send" almost everywhere; plain Enter is only in messaging windows.
        let sends = !has("space") && (has("ctrl") || t.window.as_ref().is_some_and(messaging));
        if focused_commit || sends { return Verdict::Approve { reason: format!("Press {combo}, which may send or submit{on}") }; }
    }
    if has("delete") && t.window.as_ref().is_some_and(|w| w.app == "explorer") {
        return Verdict::Approve { reason: format!("Delete the selected files{on}") };
    }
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
    fn enter_sends_in_chat_only() {
        assert!(asks(agent(key("enter"), &at("whatsapp", "WhatsApp", "edit", "Type a message"))));
        assert_eq!(agent(key("enter"), &at("notepad", "Untitled", "document", "Text editor")), Verdict::Allow);
        assert!(asks(agent(key("ctrl+enter"), &at("chrome", "Docs", "edit", "Comment"))));
        assert!(asks(agent(Action::TypeText { text: "hi\n".into() }, &at("slack", "Slack", "edit", "Message"))));
    }

    #[test]
    fn typed_text_cannot_tab_into_another_field() {
        assert!(denies(agent(Action::TypeText { text: "me\tsecret".into() }, &at("chrome", "Sign in", "edit", "Email"))));
    }

    #[test]
    fn no_route_to_a_shell() {
        assert!(asks(agent(key("win+r"), &at("explorer", "Desktop", "pane", ""))));
        assert!(asks(agent(Action::TypeText { text: "rm".into() }, &at("windowsterminal", "PowerShell", "edit", ""))));
        for p in ["C:\\a\\x.EXE", "C:\\a\\x.bat. ", "\\\\evil\\share\\doc.txt"] {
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
