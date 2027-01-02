//! What of the screen may be in a picture. Live video must pass `decide`: it shows the frame, blacks out parts, or pauses.
//! shortcut: lists of names and sites, so a page that looks like no known one passes; password fields are found on any page.
use crate::{Rect, UiElement, WindowInfo, address_bar, listed, policy::is_browser};
use std::time::{Duration, Instant};

/// What a window shows, as far as this module cares.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    /// Not read yet, or the browser has not described its page.
    #[default] Unread,
    Plain,
    /// Messages. The words by which a request names this service.
    Chat(&'static [&'static str]),
    /// Signing in, codes or money, and which of them.
    Secret(&'static str),
}

/// A window on the screen, listed front first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View { pub hwnd: i64, pub app: String, pub title: String, pub rect: Rect, pub front: bool, /** Nothing behind it shines through. */ pub solid: bool, pub kind: Kind }

#[derive(Clone, Debug, PartialEq)]
pub enum Sight {
    Show,
    /// Show it with these parts of the desktop in black.
    Black(Vec<Rect>),
    /// Something on it has not been read yet: do not send this frame now.
    Wait,
    /// Send nothing until this is over.
    Pause(&'static str),
}

const PASSWORD: &str = "a password field";
const SIGN_IN: &str = "a sign-in page";
const CODE: &str = "a one-time code or PIN";
const PAY: &str = "a payment page";
const BANK: &str = "a banking page";
const MANAGER: &str = "a password manager";

const MANAGERS: &[&str] = &["1password", "bitwarden", "keepass", "keepassxc", "lastpass", "dashlane", "protonpass", "nordpass", "enpass", "roboform", "keeperpasswordmanager", "winauth", "authy",
    "credentialuibroker", "consent", "logonui", #[cfg(target_os = "macos")] "passwords", #[cfg(target_os = "macos")] "keychainaccess", #[cfg(target_os = "macos")] "1password7", #[cfg(target_os = "macos")] "securityagent"];
/// Names of the page in the small window of a browser extension.
const MANAGER_PAGES: &[&str] = &["1password", "bitwarden", "lastpass", "dashlane", "proton pass", "nordpass", "enpass", "roboform", "keeper", "google password manager"];
const MANAGER_SITES: &[&str] = &["vault.bitwarden.com", "vault.bitwarden.eu", "1password.com/app", "my.1password.com", "passwords.google.com", "lastpass.com/vault", "app.dashlane.com", "pass.proton.me", "app.nordpass.com",
    "vault.zoho.com", "vault.zoho.in", "chrome://password-manager", "chrome://settings/passwords", "chrome://settings/payments", "edge://settings/passwords", "edge://settings/autofill", "edge://wallet", "brave://password-manager", "about:logins"];

const MAIL: &str = "mail";
/// How a request names it (first: how a window title does), its programs, its sites.
const CHATS: &[(&[&str], &[&str], &[&str])] = &[
    (&["whatsapp", "व्हाट्सएप", "व्हाट्सऐप", "वॉट्सऐप"], &["whatsapp", "whatsapp.root"], &["web.whatsapp.com"]),
    (&["gmail", MAIL, "mails", "email", "emails", "inbox", "जीमेल", "मेल"], &[], &["mail.google.com"]),
    (&["outlook", MAIL, "mails", "email", "emails", "inbox", "मेल"], &["outlook", "olk", "hxoutlook"], &["outlook.live.com", "outlook.office.com", "outlook.office365.com", "outlook.cloud.microsoft"]),
    (&["thunderbird", MAIL, "mails", "email", "emails", "inbox", "मेल"], &["thunderbird", "hxmail"], &["mail.yahoo.com", "mail.proton.me", "mail.zoho.com", "mail.zoho.in", "icloud.com/mail", "mail.rediff.com"]),
    (&["telegram", "telegram web", "टेलीग्राम"], &["telegram"], &["web.telegram.org"]),
    (&["slack"], &["slack"], &["app.slack.com"]),
    (&["discord"], &["discord"], &["discord.com/channels"]),
    (&["microsoft teams", "teams"], &["teams", "ms-teams"], &["teams.microsoft.com", "teams.live.com", "teams.cloud.microsoft"]),
    (&["signal"], &["signal"], &[]),
    (&["messenger", "facebook"], &["messenger"], &["messenger.com", "facebook.com/messages"]),
    (&["instagram", "insta"], &["instagram"], &["instagram.com/direct"]),
    (&["linkedin"], &["linkedin"], &["linkedin.com/messaging"]),
    (&["twitter", "tweet"], &[], &["x.com/messages", "x.com/i/chat", "twitter.com/messages"]),
    (&["google chat"], &[], &["chat.google.com", "mail.google.com/chat"]),
    (&["google messages for web", "sms", "phone link"], &["phoneexperiencehost", "yourphone"], &["messages.google.com"]),
    (&["arattai"], &["arattai"], &["web.arattai.in"]),
    (&["skype"], &["skype"], &["web.skype.com"]),
    (&["wechat"], &["wechat", "weixin"], &[]),
    (&["viber"], &["viber"], &[]),
];
/// A request about messages, whatever they are in: then it is about the window in front.
const ABOUT_CHATS: &[&str] = &["message", "messages", "msg", "msgs", "chat", "chats", "reply", "dm", "dms", "conversation", "jawab", "मैसेज", "संदेश", "चैट", "जवाब"];
/// Windows shows notifications there, with the first words of messages and one-time codes.
const NOTIFICATIONS: &[&str] = &["shellexperiencehost", "shellhost"];

const SIGN_IN_SITES: &[&str] = &["accounts.google.com", "login.microsoftonline.com", "login.live.com", "account.live.com", "appleid.apple.com", "account.apple.com", "idmsa.apple.com", "signin.aws.amazon.com", "accounts.zoho.in",
    "accounts.zoho.com", "eportal.incometax.gov.in", "myaadhaar.uidai.gov.in", "digilocker.gov.in/signin", "github.com/login", "github.com/session", "auth.openai.com", "claude.ai/login"];
const SIGN_IN_HOSTS: &[&str] = &["login", "signin", "auth", "accounts", "sso", "idp", "oauth"];
const SIGN_IN_PATHS: &[&str] = &["login", "log-in", "signin", "sign-in", "sign_in", "log_in", "logon", "signup", "sign-up", "sign_up", "password", "reset-password", "forgot-password", "forgotpassword", "resetpassword", "otp", "verify-otp",
    "2fa", "mfa", "two-factor", "oauth", "oauth2", "authorize", "sso", "challenge", "authenticate", "weblogin"];
const PAY_SITES: &[&str] = &["checkout.stripe.com", "buy.stripe.com", "invoice.stripe.com", "billing.stripe.com", "paypal.com/checkoutnow", "paypal.com/webapps", "paypal.com/myaccount", "api.razorpay.com", "checkout.razorpay.com", "pages.razorpay.com", "rzp.io",
    "secure.payu.in", "securegw.paytm.in", "secure.paytm.in", "mercury.phonepe.com", "payments.cashfree.com", "secure.ccavenue.com", "pgi.billdesk.com", "pay.billdesk.com", "payments.billdesk.com", "instamojo.com/@", "payments.juspay.in", "api.juspay.in", "payments.google.com",
    "pay.google.com", "wallet.google.com", "checkout.paddle.com", "buy.paddle.com", "pay.amazon.com", "amazon.in/gp/buy", "amazon.com/gp/buy", "amazon.in/checkout", "amazon.com/checkout", "secure.checkout.com", "checkout.shopify.com"];
const PAY_PATHS: &[&str] = &["pay", "paynow", "pay-now", "billpay", "billing", "placeorder", "place-order", "spc", "make-payment"];
const BANKS: &[&str] = &["onlinesbi.com", "sbi.co.in", "onlinesbi.sbi", "yonobusiness.sbi", "netpnb.com", "bobibanking.com", "fednetbank.com", "unionbankonline.co.in", "kotak.com", "kotak811.com", "chase.com", "bankofamerica.com", "wellsfargo.com",
    "citi.com", "hsbc.com", "hsbc.co.in", "hsbc.co.uk", "barclays.co.uk", "capitalone.com", "app.revolut.com", "wise.com/home", "wise.com/send", "monzo.com", "n26.com", "hdfcbank.com", "axisbank.co.in"];
/// Ends in "bank" and is none.
const NO_BANKS: &[&str] = &["worldbank", "foodbank", "databank", "powerbank", "bloodbank", "eyebank", "wordbank", "riverbank", "southbank", "burbank", "piggybank", "seedbank", "questionbank", "testbank", "imagebank", "soundbank"];

/// People read about signing in and paying there. What such an address or title says then counts for nothing; fields still do.
const READING_PATHS: &[&str] = &["wiki", "blog", "blogs", "article", "articles", "news", "docs", "doc", "documentation", "questions", "q", "story", "stories", "watch", "search", "results", "hc", "topic", "topics", "r", "learn", "guide",
    "guides", "tutorial", "tutorials", "help", "support", "faq", "reference", "tree", "blob", "issues", "pull", "status", "posts", "post", "courses"];
const READING_HOSTS: &[&str] = &["docs", "developer", "developers", "blog", "help", "support", "wiki", "news", "learn", "community", "forum"];

const PASSWORDS: &[&str] = &["password", "passwort", "contraseña", "mot de passe", "senha", "पासवर्ड"];
const CODES: &[&str] = &["otp", "one time password", "one time code", "one time passcode", "verification code", "authentication code", "security code", "login code", "sms code", "passcode", "upi pin", "mpin", "m pin", "atm pin", "card pin", "transaction pin",
    "transaction password", "security pin", "login pin", "6 digit code", "6 digit pin", "4 digit pin", "authenticator code", "ओटीपी"];
const CARDS: &[&str] = &["card number", "credit card number", "debit card number", "card no", "cvv", "cvc", "cvv2", "mm yy", "mm yyyy", "expiry date mm yy", "card expiry", "कार्ड नंबर"];
/// No secret to be blacked out, but only a payment asks for it.
const PAYEE: &[&str] = &["name on card", "cardholder name", "card holder name", "upi id", "upi address", "vpa", "virtual payment address", "ifsc", "ifsc code", "beneficiary name", "beneficiary account number", "account number", "iban"];
const WHO: &[&str] = &["email", "e mail", "phone", "phone number", "mobile", "mobile number", "username", "user name", "user id", "userid", "customer id", "login id", "crn", "ईमेल", "मोबाइल"];

const SIGN_IN_WORDS: &[&str] = &["sign in", "signin", "log in", "login", "logon", "log on", "forgot password", "forgot your password", "reset password", "reset your password", "change password", "create password", "enter password", "enter your password",
    "verify your identity", "verify it s you", "verify otp", "enter otp", "otp verification", "two factor", "two step", "2 step verification", "2 factor", "one time password", "welcome back", "लॉग इन", "लॉगिन", "साइन इन"];
const SIGN_IN_HEADS: &[&str] = &["log in", "login", "sign in", "log in or sign up", "login or signup", "login or sign up", "login signup", "sign in or create account", "sign in or create an account", "log in to your account", "login to your account",
    "sign in to your account", "welcome back", "login or create an account"];
const GOES_ON: &[&str] = &["continue", "next", "log in", "login", "sign in", "submit", "proceed", "get started"];
/// "Request OTP", "Send one-time password": a button that begins and goes on like this.
const ASKS: &[&str] = &["request", "send", "get", "resend", "generate", "verify", "submit", "login", "continue", "ओटीपी"];
const FOR_CODE: &[&str] = &["otp", "one time password", "one time code", "verification code", "resend code", "send code", "ओटीपी"];
const CODE_TEXTS: &[&str] = &["enter otp", "enter the otp", "otp sent", "otp has been sent", "sent an otp", "sent a code", "code we sent", "code sent", "verification code", "enter the code", "6 digit code", "one time password", "enter code"];
const PAY_TITLES: &[&str] = &["checkout", "secure checkout", "payment", "payments", "secure payment", "make payment", "review your order", "place your order", "select a payment method", "payment method", "payment options", "razorpay checkout", "भुगतान"];
const PAY_BUTTONS: &[&str] = &["place order", "place your order", "complete purchase", "complete order", "confirm order", "proceed to pay", "proceed to payment", "continue to payment", "भुगतान करें"];
const PAYS: &[&str] = &["pay now", "pay securely", "make payment", "confirm and pay", "confirm payment", "submit payment", "agree and pay", "review and pay"];
const PAY_METHODS: &[&str] = &["upi", "netbanking", "net banking", "credit card", "debit card", "credit debit card", "credit or debit card", "card", "cards", "wallet", "wallets", "cash on delivery", "emi", "google pay", "phonepe", "paytm", "bhim upi", "bhim upi ussd", "pay on delivery",
    "credit debit atm card", "other upi apps", "paypal", "apple pay"];
const PAY_TEXTS: &[&str] = &["select payment method", "select a payment method", "choose a payment method", "payment method", "payment options", "order total", "amount payable", "scan and pay", "scan the qr", "scan qr", "total payable"];
const BANK_WORDS: &[&str] = &["net banking", "netbanking", "internet banking", "online banking"];
const BANK_TEXTS: &[&str] = &["available balance", "account balance", "account summary", "recent transactions", "fund transfer", "current balance"];

/// Lower-case words with a space on each side, so that " otp " is a word. Signs of Devanagari belong to their word.
fn words(s: &str) -> String {
    let mut out = String::from(" ");
    for c in s.chars().take(200).flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || matches!(c, '\u{900}'..='\u{963}') { out.push(c); } else if !out.ends_with(' ') { out.push(' '); }
    }
    if !out.ends_with(' ') { out.push(' '); }
    out
}
fn has(text: &str, any: &[&str]) -> bool { any.iter().any(|w| text.match_indices(w).any(|(i, _)| text[..i].ends_with(' ') && text[i + w.len()..].starts_with(' '))) }
fn is(text: &str, any: &[&str]) -> bool { any.contains(&text.trim()) }

fn field(e: &UiElement) -> bool { matches!(e.role.as_str(), "edit" | "combobox" | "spinner") }

/// A field whose content must not be in any picture, not even one that a task needs.
pub fn secret_field(e: &UiElement) -> bool { secret(e, &words(&e.name)).is_some() }
fn secret(e: &UiElement, name: &str) -> Option<&'static str> {
    if e.is_password { return Some(PASSWORD); }
    if !field(e) { return None; }
    if has(name, PASSWORDS) { return Some(PASSWORD); }
    // "PIN code" is a part of an Indian address.
    if has(name, CODES) || is(name, &["pin", "enter pin", "enter your pin"]) { return Some(CODE); }
    (has(name, CARDS) && !has(name, &["gift", "loyalty", "library"])).then_some(PAY)
}

/// "Checkout - Shop | Browser" in its parts.
fn split(title: &str) -> Vec<String> { [" | ", " – ", " — ", " · ", ": "].iter().fold(title.to_owned(), |t, s| t.replace(s, " - ")).split(" - ").map(words).collect() }

struct Site { host: String, whole: String, parts: Vec<String> }
impl Site {
    /// Of an address as a browser shows it, with or without `https://`.
    fn new(address: &str) -> Option<Self> {
        let a = address.trim().to_lowercase();
        let bare = a.strip_prefix("https://").or_else(|| a.strip_prefix("http://")).unwrap_or(&a);
        let bare = bare.strip_prefix("www.").unwrap_or(bare);
        if bare.contains(char::is_whitespace) || !bare.contains(['.', ':']) { return None; }
        // What follows # is a path in many web apps.
        let mut halves = bare.splitn(2, '#');
        let path = halves.next()?.split('?').next()?;
        let whole = path.trim_end_matches('/').to_owned();
        let (host, rest) = path.split_once('/').unwrap_or((path, ""));
        let hash = halves.next().filter(|h| h.starts_with(['/', '!'])).unwrap_or_default().split('?').next()?;
        let parts = rest.split('/').chain(hash.split('/')).filter(|p| !p.is_empty()).map(|p| p.split('.').next().unwrap_or(p).to_owned()).collect();
        Some(Self { host: host.split(':').next()?.to_owned(), whole, parts })
    }
    /// On one of these, or below it.
    fn on(&self, sites: &[&str]) -> bool {
        sites.iter().any(|s| {
            let at = self.whole.starts_with(s).then_some(0).or_else(|| s.contains('.').then(|| self.whole.find(&format!(".{s}")).filter(|i| *i < self.host.len()).map(|i| i + 1)).flatten());
            at.is_some_and(|i| { let rest = &self.whole[i + s.len()..]; rest.is_empty() || rest.starts_with(['/', '?', ':']) || s.ends_with('@') })
        })
    }
    fn part(&self, of: &[&str]) -> bool { self.parts.iter().any(|p| of.contains(&p.as_str())) }
    fn reading(&self) -> bool { self.on(&["github.com", "gitlab.com", "bitbucket.org"]) || self.part(READING_PATHS) || self.host.split('.').next().is_some_and(|l| READING_HOSTS.contains(&l)) }
    fn bank(&self) -> bool {
        self.on(BANKS) || self.host.ends_with(".bank") || self.host.ends_with(".bank.in")
            || self.host.split('.').any(|l| !NO_BANKS.contains(&l.replace('-', "").as_str()) && (["netbank", "ibank", "onlinebank", "ebank", "internetbank"].iter().any(|b| l.contains(b)) || l.len() > 4 && l.ends_with("bank")))
    }
}

/// What the window shows, from everything that gives it away. `None`: it has not been read. Browsers show their address among the elements.
pub fn kind(app: &str, title: &str, elements: Option<&[UiElement]>) -> Kind {
    let Some(all) = elements else { return Kind::Unread };
    let browser = is_browser(app);
    if browser && !title.is_empty() && !all.iter().any(|e| e.role == "document") { return Kind::Unread; }
    let bar = address_bar(&WindowInfo { app: app.into(), ..Default::default() }, all);
    // While somebody types there it does not say where the page is.
    let site = bar.filter(|b| !b.focused).and_then(|b| Site::new(b.value.as_deref()?));
    if site.as_ref().is_some_and(|s| s.on(MANAGER_SITES)) { return Kind::Secret(MANAGER); }

    let mut titles = split(title);
    let mut page = (!browser).then_some(0);
    let (mut who, mut heading, mut goes, mut code_text, mut code_field, mut pay_button, mut pay_text, mut bank_text) = (false, false, false, false, false, false, false, false);
    let (mut boxes, mut methods) = (0, vec![]);
    let mut found = None;
    for e in all {
        let name = words(&e.name);
        // What a payment page asks for tells more than that there is a field.
        if let Some(why) = secret(e, &name) { found = Some(found.map_or(why, |f| if why == PAY { PAY } else { f })); }
        let role = e.role.as_str();
        if role == "document" {
            if browser && bar.is_none() && is(&name, MANAGER_PAGES) { return Kind::Secret(MANAGER); }
            if browser && page.is_none_or(|d| e.depth <= d) { page = Some(e.depth); }
            titles.extend(split(&e.name));
            continue;
        }
        if browser && page.is_some_and(|d| e.depth <= d) { page = None; }
        if page.is_none() { continue; }
        if field(e) {
            if has(&name, PAYEE) { found = Some(PAY); }
            who |= has(&name, WHO);
            code_field |= is(&name, &["", "code", "enter code", "enter the code"]);
            if name.starts_with(" digit ") || e.rect.w > 0 && e.rect.w < 100 && e.rect.h > e.rect.w / 2 { boxes += 1; }
        }
        let press = matches!(role, "button" | "splitbutton");
        if press {
            if name.split_whitespace().next().is_some_and(|w| ASKS.contains(&w)) && has(&name, FOR_CODE) { found = found.or(Some(SIGN_IN)); }
            goes |= is(&name, GOES_ON) || [" continue with ", " sign in with ", " log in with ", " login with "].iter().any(|w| name.starts_with(w));
            pay_button |= name.starts_with(" pay ") || has(&name, PAY_BUTTONS);
            let sum = name.strip_prefix(" pay ").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()) || r.starts_with("rs ") || r.starts_with("inr "));
            if sum || has(&name, PAYS) { found = Some(PAY); }
        }
        if (press || matches!(role, "radiobutton" | "listitem" | "tabitem" | "checkbox")) && let Some(m) = PAY_METHODS.iter().find(|m| **m == name.trim()) && !methods.contains(m) { methods.push(m); }
        if matches!(role, "text" | "window" | "group" | "pane" | "custom") {
            heading |= is(&name, SIGN_IN_HEADS);
            code_text |= has(&name, CODE_TEXTS);
            pay_text |= has(&name, PAY_TEXTS);
            bank_text |= has(&name, BANK_TEXTS);
        }
    }
    if let Some(why) = found { return Kind::Secret(why); }
    if boxes >= 4 && code_text { return Kind::Secret(CODE); }
    if let Some(s) = &site {
        if s.on(SIGN_IN_SITES) { return Kind::Secret(SIGN_IN); }
        if s.on(PAY_SITES) { return Kind::Secret(PAY); }
        if s.bank() { return Kind::Secret(BANK); }
    }
    if !site.as_ref().is_some_and(Site::reading) {
        // One sign alone is common on harmless pages; two together are not.
        let short = |t: &str, n| t.split_whitespace().count() <= n;
        let signs = |t: &String| short(t, 8) && SIGN_IN_WORDS.iter().any(|w| t[1..].strip_prefix(w).is_some_and(|r| r.starts_with(' '))) || short(t, 5) && [" login ", " sign in ", " log in "].iter().any(|w| t.ends_with(w)) && !t.starts_with(" how ");
        let sign_in_title = titles.iter().any(signs);
        let sign_in_path = site.as_ref().is_some_and(|s| s.part(SIGN_IN_PATHS));
        let sign_in_host = site.as_ref().is_some_and(|s| s.host.split('.').next().is_some_and(|l| SIGN_IN_HOSTS.contains(&l)));
        if code_text && code_field { return Kind::Secret(CODE); }
        if sign_in_host || (sign_in_path || sign_in_title) && (who || goes) || heading && who && goes { return Kind::Secret(SIGN_IN); }
        let pay_title = titles.iter().any(|t| is(t, PAY_TITLES) || short(t, 5) && t.ends_with(" checkout "));
        // A cart is not paid for yet, even if the shop keeps it below its checkout.
        let on = |word: &str| site.as_ref().is_some_and(|s| !s.part(&["cart", "bag", "basket"]) && s.parts.iter().any(|p| p.starts_with(word) && p.len() < 18));
        let pay_path = on("checkout") || on("payment") || site.as_ref().is_some_and(|s| s.part(PAY_PATHS));
        let inside = [pay_button, pay_text, methods.len() >= 2].iter().filter(|x| **x).count();
        // A page that only presents payments has the same title and address as one that takes them.
        if inside >= 2 || inside == 1 && (pay_title || pay_path) || pay_title && on("checkout") || methods.len() >= 4 { return Kind::Secret(PAY); }
        if titles.iter().any(|t| has(t, BANK_WORDS)) && (bank_text || who || goes) { return Kind::Secret(BANK); }
    }
    // "(3) WhatsApp", when the address does not tell.
    let named = |n: &str| titles.iter().any(|t| t.trim_start_matches(|c: char| c == ' ' || c.is_ascii_digit()).trim() == n);
    CHATS.iter().find(|c| c.1.contains(&app) || browser && site.as_ref().map_or_else(|| named(c.0[0]), |s| s.on(c.2))).map_or(Kind::Plain, |c| Kind::Chat(c.0))
}

pub fn overlap(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let r = Rect { x, y, w: a.x.saturating_add(a.w).min(b.x + b.w) - x, h: a.y.saturating_add(a.h).min(b.y + b.h) - y };
    (r.w > 0 && r.h > 0).then_some(r)
}
/// What is left of `a` around `cut`.
fn around(a: Rect, cut: Rect) -> Vec<Rect> {
    let Some(c) = overlap(a, cut) else { return vec![a] };
    [Rect { h: c.y - a.y, ..a }, Rect { y: c.y + c.h, h: a.y + a.h - c.y - c.h, ..a }, Rect { y: c.y, h: c.h, w: c.x - a.x, ..a }, Rect { x: c.x + c.w, y: c.y, w: a.x + a.w - c.x - c.w, h: c.h }]
        .into_iter().filter(|r| r.w > 0 && r.h > 0).collect()
}
/// The windows of which something can be seen on `screen`.
fn in_sight(views: &[View], screen: Rect) -> impl Iterator<Item = &View> {
    let mut covers: Vec<Rect> = vec![];
    views.iter().filter(move |v| {
        let seen = overlap(v.rect, screen).is_some_and(|r| !covers.iter().fold(vec![r], |left, c| left.into_iter().flat_map(|p| around(p, *c)).collect()).is_empty());
        if seen && v.solid { covers.push(v.rect); }
        seen
    })
}

fn private(v: &View, list: &[String]) -> bool { v.app.is_empty() || listed(&v.app, list) }
fn manager(app: &str) -> bool { let k = crate::app_key(app); MANAGERS.contains(&k.as_str()) }

/// The windows that `decide` must know the kind of. Private ones are never read.
pub fn to_read<'a>(views: &'a [View], screen: Rect, private_apps: &[String]) -> Vec<&'a View> { in_sight(views, screen).filter(|v| !private(v, private_apps) && !manager(&v.app)).collect() }

/// `private_apps`: the user's private and blocked apps. `live`: the request, for video that goes to the AI, which sees messages only if the
/// request is about them; `None` for a recording the user keeps.
pub fn decide(views: &[View], screen: Rect, private_apps: &[String], live: Option<&str>) -> Sight {
    // The monitor or window is gone, so nothing is known.
    if screen.w <= 0 || screen.h <= 0 { return Sight::Wait; }
    let request = live.map(words);
    let mut wait = false;
    let mut black = vec![];
    for v in in_sight(views, screen) {
        let hidden = private(v, private_apps);
        if manager(&v.app) && (live.is_some() || !hidden) { return Sight::Pause(MANAGER); }
        if hidden || live.is_some() && NOTIFICATIONS.contains(&v.app.as_str()) { black.push(v.rect); continue; }
        match v.kind {
            Kind::Secret(why) => return Sight::Pause(why),
            Kind::Unread => wait = true,
            Kind::Chat(names) if request.as_ref().is_some_and(|r| !(has(r, names) || v.front && has(r, ABOUT_CHATS))) => black.push(v.rect),
            _ => {}
        }
    }
    if wait { Sight::Wait } else if black.is_empty() { Sight::Show } else { Sight::Black(black) }
}

/// Pages flash by while one is being left, so it stays paused until this long nothing secret was seen.
const RESUME: Duration = Duration::from_secs(1);
/// Windows fades a window out for about this long after it closed or moved.
const FADE: Duration = Duration::from_millis(500);

/// Keeps a pause and black parts from flickering. One per video.
#[derive(Default)]
pub struct Calm { paused: Option<(&'static str, Option<Instant>)>, black: Vec<(Instant, Rect)> }
impl Calm {
    /// `now` is when the picture was taken.
    pub fn settle(&mut self, now: Instant, sight: Sight) -> Sight {
        let mut new = match sight {
            Sight::Pause(why) => { self.paused = Some((why, None)); return sight; }
            // Also during a pause: only a page that has been read can end it.
            Sight::Wait => return sight,
            Sight::Show => vec![],
            Sight::Black(r) => r,
        };
        self.black.retain(|(t, r)| *t + FADE > now && !new.contains(r));
        let old: Vec<Rect> = self.black.iter().map(|b| b.1).collect();
        self.black.extend(new.iter().map(|r| (now, *r)));
        new.extend(old);
        if let Some((why, clear)) = &mut self.paused {
            if now.saturating_duration_since(*clear.get_or_insert(now)) < RESUME { return Sight::Pause(why); }
            self.paused = None;
        }
        if new.is_empty() { Sight::Show } else { Sight::Black(new) }
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
