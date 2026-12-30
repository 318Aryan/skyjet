use super::*;

/// `what` is "role:name", or "password:name" for a field that says it is one.
fn el(what: &str, depth: u8) -> UiElement {
    let (role, name) = what.split_once(':').unwrap();
    UiElement { role: if role == "password" { "edit" } else { role }.into(), is_password: role == "password", name: name.into(), depth, ..Default::default() }
}
fn page(title: &str, address: &str, inside: &[&str]) -> Vec<UiElement> {
    let mut v = vec![el("tabitem:Sign in - Another tab", 1), UiElement { value: Some(address.into()), ..el("edit:Address and search bar", 1) }, el(&format!("document:{title}"), 1)];
    v.extend(inside.iter().map(|x| el(x, 2)));
    v
}
fn web(title: &str, address: &str, inside: &[&str]) -> Kind { kind("chrome", &format!("{title} - Google Chrome"), Some(&page(title, address, inside))) }

type Page = (&'static str, &'static str, &'static [&'static str]);

/// Made-up pages, as Chrome describes them. All of these must pause a video.
const SECRET: &[Page] = &[
    ("Acme", "acme.example/account", &["text:Welcome", "password:Password", "button:Go"]),
    ("Sign in - Google Accounts", "accounts.google.com/v3/signin/identifier?continue=x", &["edit:Email or phone", "button:Next"]),
    ("Sign in to your account", "login.microsoftonline.com/common/oauth2/authorize", &["edit:Enter your email, phone, or Skype.", "button:Next"]),
    ("Acme", "https://acme.example/login", &["edit:Email", "button:Continue"]),
    ("Log in | Acme", "app.acme.example/#/login", &["edit:Work email", "button:Continue with SSO"]),
    ("Amazon Sign In", "amazon.in/ap/signin?openid.pape=0", &["edit:Enter mobile number or email", "button:Continue"]),
    ("Online Shopping Site", "shop.example/", &["text:Login", "edit:Enter Email/Mobile number", "button:Request OTP"]),
    ("Notes", "notes.example/", &["window:Log in or sign up", "edit:Email address", "button:Continue"]),
    ("Forgot password?", "acme.example/account/recover", &["edit:Username", "button:Submit"]),
    ("Verify", "acme.example/step2", &["text:We sent a code to your phone", "edit:", "button:Verify"]),
    ("Two-factor authentication", "github.com/sessions/two-factor/app", &["edit:Authentication code", "button:Verify"]),
    ("Acme", "acme.example/confirm", &["text:Enter OTP", "edit:Please enter OTP character 1", "edit:Please enter OTP character 2"]),
    ("Acme", "acme.example/account", &["edit:Password", "checkbox:Show password"]),
    ("लॉग इन करें", "acme.example/hi/login", &["edit:मोबाइल नंबर", "button:आगे बढ़ें"]),
    ("e-Filing Login", "eportal.incometax.gov.in/iec/foservices/#/login", &["edit:Enter your User ID", "button:Continue"]),
    ("Aadhaar", "myaadhaar.uidai.gov.in/", &["edit:Enter Aadhaar Number", "button:Login With OTP"]),
    ("Checkout - Shoes", "shoes.example/checkouts/cn/abc", &["edit:Email", "text:Payment", "edit:Card number", "edit:Security code"]),
    ("Pay", "checkout.stripe.com/c/pay/cs_live", &["edit:Email"]),
    ("Amazon.in Checkout", "amazon.in/checkout/p/p-404/pay", &["radiobutton:Credit or debit card", "radiobutton:Net Banking", "button:Use this payment method"]),
    ("Select a Payment Method", "amazon.in/gp/buy/payselect/handlers/display.html", &["radiobutton:Other UPI Apps"]),
    ("Shirts", "shirts.example/product/12", &["document:Razorpay Checkout", "listitem:UPI", "listitem:Cards", "listitem:Netbanking"]),
    ("Payments", "food.example/payment-options", &["text:Payment options", "button:UPI", "button:Wallets"]),
    ("Bill", "telco.example/recharge", &["text:Prepaid", "button:Pay ₹299"]),
    ("Bill", "power.example/bill", &["edit:Enter UPI ID", "button:Verify"]),
    ("BHIM", "upi.example/collect", &["edit:Enter UPI PIN"]),
    ("Order", "grocer.example/checkout", &["text:Order total", "button:Place your order"]),
    ("Donate", "charity.example/give", &["edit:MM / YY", "edit:CVV"]),
    ("Welcome to NetBanking", "netbanking.hdfcbank.com/netbanking/", &["edit:Customer ID/ User ID", "button:CONTINUE"]),
    ("OnlineSBI", "retail.onlinesbi.sbi/retail/login.htm", &["button:CONTINUE TO LOGIN"]),
    ("Accounts", "infinity.icicibank.com/corp/Finacle", &["text:Available Balance"]),
    ("Home", "netbanking.pnb.bank.in/", &["text:Welcome"]),
    ("Account overview", "secure.chase.com/web/auth/dashboard", &["text:Available balance"]),
    ("Internet Banking", "coop.example/ib/home", &["text:Account Summary", "text:Recent transactions"]),
    ("Fund transfer", "coop.example/ib/neft", &["edit:Beneficiary account number", "edit:IFSC Code"]),
    ("Vault | Bitwarden Web vault", "vault.bitwarden.com/#/vault", &["listitem:Example login"]),
    ("Password Manager", "chrome://password-manager/passwords", &["listitem:example.com"]),
    ("PayPal", "paypal.com/checkoutnow?token=x", &["text:Pay with"]),
    ("Sign up", "acme.example/signup", &["edit:Email", "button:Continue"]),
    ("How to choose a password - Blog", "blog.example/articles/password", &["text:Members only", "password:Password"]),
];

/// These must not.
const HARMLESS: &[Page] = &[
    ("How to choose a strong password - Example Blog", "example.com/blog/password", &["text:A password should be long.", "edit:Your email", "button:Subscribe", "hyperlink:Log in"]),
    ("Password - Wikipedia", "en.wikipedia.org/wiki/Password", &["edit:Search Wikipedia", "hyperlink:Log in", "text:A one-time password is used once"]),
    ("Login - Wikipedia", "en.wikipedia.org/wiki/Login", &["edit:Search Wikipedia", "button:Search"]),
    ("Running shoes - Shop", "shop.example/product/99", &["button:Add to cart", "button:Buy now", "text:₹2,499", "edit:Enter pincode", "text:Cash on delivery available"]),
    ("Shopping Cart", "amazon.in/gp/cart/view.html", &["button:Proceed to Buy", "text:Subtotal (2 items)", "checkbox:This order contains a gift"]),
    ("Online Shopping Site", "shop.example/", &["edit:Search for products", "button:Login", "hyperlink:Cart"]),
    ("News of the day", "news.example/", &["edit:Email", "button:Subscribe", "button:Sign in"]),
    ("What is UPI and how does it work?", "example.com/blog/upi-pin", &["text:Never share your UPI PIN or OTP with anybody", "edit:Comment"]),
    ("OTP frauds rise in Delhi", "paper.example/city/otp-fraud", &["text:The caller asked for the OTP sent to her phone", "edit:Search"]),
    ("Use OAuth 2.0 | Docs", "docs.example.com/api/oauth2/authorize", &["edit:Search docs", "button:Next"]),
    ("login - Google Search", "google.com/search?q=login", &["combobox:Search", "hyperlink:Sign in"]),
    ("Hinzufügen", "acme.example/settings?next=/login", &["edit:Display name", "button:Save"]),
    ("Payments | Payment processing", "stripe.com/payments", &["hyperlink:Start now", "text:Accept cards"]),
    ("Pricing", "saas.example/pricing", &["button:Get started", "text:₹499 per month", "button:Contact sales"]),
    ("Payment gateway docs", "razorpay.com/docs/payments/", &["listitem:UPI", "listitem:Cards", "text:Payment methods"]),
    ("World Bank data", "data.worldbank.org/country/india", &["edit:Search data"]),
    ("Give food", "cityfoodhelp.example/", &["button:Donate"]),
    ("Delhi food bank", "foodbank.org/find", &["edit:Enter PIN code", "button:Search"]),
    ("Lofi beats - YouTube", "youtube.com/watch?v=x", &["combobox:Search", "button:Sign in", "button:Play"]),
    ("How to log in to your router - YouTube", "youtube.com/watch?v=y", &["combobox:Search", "button:Next"]),
    ("Budget 2027 - Google Sheets", "docs.google.com/spreadsheets/d/1", &["edit:Name box", "text:Account balance"]),
    ("acme/login: a login library", "github.com/acme/login", &["edit:Go to file", "hyperlink:Sign in", "text:README"]),
    ("Settings", "acme.example/settings/profile", &["edit:Full name", "edit:Phone number", "button:Save"]),
    ("Contact us", "acme.example/contact", &["edit:Name", "edit:Email", "edit:Message", "button:Submit"]),
    ("Promo", "shop.example/cart", &["edit:Coupon code", "button:Apply", "text:Order total", "button:Checkout"]),
    ("Gift card number formats", "example.com/help/cards", &["edit:Search help"]),
    ("Checkout this new cafe", "food.example/places/cafe", &["button:Order online"]),
    ("Stack Overflow", "stackoverflow.com/questions/1/how-to-hash-a-password", &["button:Log in", "edit:Search"]),
    ("PIN codes of Mumbai", "post.example/pincodes", &["edit:PIN code", "button:Search"]),
    ("Train tickets", "rail.example/search", &["edit:From", "edit:To", "button:Search trains", "button:LOGIN"]),
    ("Bank holidays 2027", "example.com/bank-holidays", &["text:Net banking stays available"]),
    ("Best credit cards 2027", "example.com/credit-cards", &["tabitem:Credit card", "tabitem:Debit card", "button:Compare"]),
    ("Welcome", "acme.example/home", &["text:Welcome back", "button:New project"]),
    ("", "", &["edit:Search or type a URL"]),
];

/// Written after the first rules, which missed 3 of these 20 and had 1 false alarm among the 20 below.
const SECRET_2: &[Page] = &[
    ("Instagram", "instagram.com/", &["edit:Phone number, username, or email", "password:Password", "button:Log in"]),
    ("Log in to X / X", "x.com/i/flow/login", &["edit:Phone, email, or username", "button:Next"]),
    ("Sign In - IRCTC", "irctc.co.in/nget/train-search", &["edit:User Name", "password:Password", "edit:Enter Captcha", "button:SIGN IN"]),
    ("IRCTC Next Generation eTicketing System", "irctc.co.in/nget/payment/bkgPaymentOptions", &["listitem:BHIM/ UPI/ USSD", "listitem:Net Banking", "button:Pay & Book"]),
    ("Flipkart.com: Secure Payment", "flipkart.com/payments", &["radiobutton:UPI", "radiobutton:Wallets", "radiobutton:Credit / Debit / ATM Card"]),
    ("Swiggy", "swiggy.com/checkout", &["text:Choose payment method", "button:PROCEED TO PAY"]),
    ("Zomato", "zomato.com/", &["window:Login", "edit:Phone", "button:Send One Time Password"]),
    ("Enter code", "acme.example/verify", &["text:We've emailed you a 6-digit code", "edit:Digit 1", "edit:Digit 2", "edit:Digit 3", "edit:Digit 4"]),
    ("Paytm Payments", "securegw.paytm.in/theia/processTransaction", &["text:Scan QR with any UPI app"]),
    ("PhonePe", "mercury.phonepe.com/transact/pg", &["text:Scan & pay"]),
    ("HDFC Bank", "now.hdfc.bank.in/", &["edit:User ID", "button:Login"]),
    ("Axis Bank Internet Banking", "omni.axisbank.co.in/axisretailbanking/", &["edit:Login ID"]),
    ("Zerodha - Kite", "kite.zerodha.com/", &["edit:Phone number or User ID", "password:Password", "button:Login"]),
    ("Create password", "acme.example/onboarding", &["edit:New password", "edit:Confirm password"]),
    ("Add a card", "cloud.example/settings/billing", &["edit:Card number", "edit:MM/YY", "edit:CVC"]),
    ("Subscribe", "video.example/subscribe", &["edit:1234 1234 1234 1234", "edit:MM / YY", "edit:CVC"]),
    ("Okta sign in", "acme.okta.com/app/UserHome", &["edit:Username", "button:Next"]),
    ("Single sign-on", "sso.acme.example/realms/main", &["edit:Username"]),
    ("Verify it's you", "accounts.google.com/v3/signin/challenge/pwd", &["button:Try another way"]),
    ("Wallet", "edge://wallet/passwords", &["listitem:example.com"]),
];
const HARMLESS_2: &[Page] = &[
    ("OpenAI Codex - Log in with your plan | Help Center", "help.openai.com/en/articles/1", &["edit:Search for articles", "button:Submit"]),
    ("Wireless Mouse : Amazon.in", "amazon.in/dp/B0", &["button:Add to Cart", "button:Buy Now", "combobox:Quantity", "edit:Search Amazon.in", "text:EMI options"]),
    ("Checkout counters for shops", "furniture.example/category/counters", &["button:Add to cart"]),
    ("Hacker News", "news.ycombinator.com/", &["hyperlink:login", "edit:"]),
    ("How to reset your Windows password - YouTube", "youtube.com/watch?v=z", &["combobox:Search", "button:Next", "button:Sign in"]),
    ("LinkedIn Feed", "linkedin.com/feed", &["combobox:Search", "button:Start a post"]),
    ("UPI crosses 20 billion payments a month", "paper.example/business/upi-record", &["text:Net banking fell", "edit:Your email", "button:Subscribe"]),
    ("Sign in with Apple | Apple Developer", "developer.apple.com/sign-in-with-apple/", &["button:Search", "hyperlink:Account"]),
    ("Pull requests", "github.com/acme/app/pulls", &["edit:Search all issues", "button:New pull request"]),
    ("Fix OTP field focus by dev", "github.com/acme/app/pull/12", &["text:Enter the code again after the timeout", "edit:Comment", "button:Comment"]),
    ("Cart | Myntra", "myntra.com/checkout/cart", &["button:PLACE ORDER", "text:Total Amount"]),
    ("Riverbank walks", "travel.example/riverbank", &["button:Next"]),
    ("Google Maps", "google.com/maps/search/hdfc+bank+atm", &["combobox:Search Google Maps", "button:Directions"]),
    ("Dashboard - Stripe", "dashboard.stripe.com/dashboard", &["edit:Search", "button:Create", "text:Payments"]),
    ("Invoice template", "docs.google.com/document/d/2", &["edit:Rename", "text:Amount payable"]),
    ("Online Courses", "learn.example/course/7", &["button:Continue", "button:Next", "text:Lesson 3"]),
    ("Newsletter", "letters.example/", &["edit:Type your email...", "button:Subscribe", "text:Welcome back"]),
    ("Compare cards", "example.com/compare", &["listitem:Credit card", "listitem:Debit card", "listitem:Forex card"]),
    ("Weather in Pune", "weather.example/in/pune", &["edit:Search city or PIN code"]),
    ("Support ticket", "help.acme.example/tickets/new", &["edit:Email", "edit:Describe the problem", "button:Submit"]),
];

/// Written after the rules had been improved with the pages above; at first none of these 15 was missed, with 1 false alarm among the 15 below.
const SECRET_3: &[Page] = &[
    ("Netflix", "netflix.com/in/login", &["edit:Email or mobile number", "button:Continue"]),
    ("Blinkit", "blinkit.com/", &["text:Log in or Sign up", "edit:Enter mobile number", "button:Continue"]),
    ("Verification", "bms.example/verify", &["text:Enter the OTP sent to your number", "edit:"]),
    ("Myntra", "myntra.com/checkout/payment", &["tabitem:UPI", "tabitem:Wallets", "tabitem:Cash On Delivery", "button:Pay Now"]),
    ("Uber", "auth.uber.com/v2/", &["edit:Enter phone number or email", "button:Continue"]),
    ("Pay bill", "airtel.example/pay/postpaid", &["text:Amount payable", "button:Proceed"]),
    ("Dropbox", "dropbox.com/", &["edit:Email", "text:Log in or sign up", "button:Continue"]),
    ("Kotak Mahindra Bank", "netbanking.kotak.com/knb2/", &["edit:CRN / Username / Card number"]),
    ("Transfer money", "bank.example/transfer", &["edit:Payee account number", "edit:Amount"]),
    ("Set new password", "acme.example/x", &["edit:New password"]),
    ("Checkout", "store.example/order/confirm", &["edit:Shipping address", "text:Order total"]),
    ("Authorize application", "gitlab.com/oauth/authorize", &["password:Password"]),
    ("Enter passcode", "zoom.example/j/1", &["edit:Meeting Passcode"]),
    ("Digi", "digi.example/", &["edit:Aadhaar number", "button:Get OTP"]),
    ("Google Pay", "pay.google.com/gp/w/home", &["text:Payment methods"]),
];
const HARMLESS_3: &[Page] = &[
    ("Netflix - Watch TV Shows", "netflix.com/browse", &["button:Play", "button:Next"]),
    ("Order history", "shop.example/orders", &["listitem:Order 1", "text:Paid with UPI", "button:Buy it again"]),
    ("Shoes for men", "shoes.example/men", &["checkbox:Size 9", "checkbox:Cash on Delivery", "button:Apply filters"]),
    ("Passkeys explained", "example.com/passkeys", &["text:You no longer enter a password", "edit:Search"]),
    ("Create account form design", "dribbble.example/shots/1", &["button:Like", "button:Sign up"]),
    ("Startup jobs", "jobs.example/", &["edit:Job title", "edit:City", "button:Search", "button:Login"]),
    ("Login page templates", "templates.example/category/login", &["listitem:Template 1", "hyperlink:Preview"]),
    ("Card games online", "games.example/cards", &["tabitem:Cards", "button:Continue"]),
    ("Income tax calculator", "tax.example/calculator", &["edit:Annual income", "button:Calculate"]),
    ("Book a table", "eat.example/book", &["edit:Name", "edit:Phone", "combobox:Guests", "button:Continue"]),
    ("Bitwarden review: the best free password manager?", "tech.example/bitwarden-review", &["edit:Email", "button:Subscribe"]),
    ("RBI and the banks", "rbi.org.in/", &["edit:Search"]),
    ("Payment of wages act", "law.example/acts/payment", &["text:Section 1", "button:Next"]),
    ("Donate blood", "health.example/bloodbank", &["edit:Pin code", "button:Search"]),
    ("Claude", "claude.ai/new", &["edit:Write your prompt to Claude", "button:Send message"]),
];

fn wrong(secret: &[Page], harmless: &[Page]) -> (Vec<&'static str>, Vec<&'static str>) {
    let paused = |p: &&Page| matches!(web(p.0, p.1, p.2), Kind::Secret(_));
    (secret.iter().filter(|p| !paused(p)).map(|p| p.1).collect(), harmless.iter().filter(paused).map(|p| p.1).collect())
}

#[test]
fn made_up_pages_pause_or_do_not() {
    let results = [(SECRET, HARMLESS), (SECRET_2, HARMLESS_2), (SECRET_3, HARMLESS_3)].map(|(s, h)| (s.len(), h.len(), wrong(s, h)));
    for (secret, harmless, (missed, alarms)) in &results { println!("missed {} of {secret}: {missed:?}; false alarms {} of {harmless}: {alarms:?}", missed.len(), alarms.len()); }
    assert!(results.iter().all(|r| r.2.0.is_empty() && r.2.1.is_empty()), "{results:?}");
}

const SCREEN: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
fn view(app: &str, x: i32, w: i32, kind: Kind) -> View { View { hwnd: i64::from(x) + 1, app: app.into(), rect: Rect { x, y: 0, w, h: 1080 }, solid: true, kind, ..Default::default() } }
fn whatsapp() -> Kind { web("WhatsApp", "web.whatsapp.com", &["edit:Type a message"]) }

#[test]
fn every_window_that_can_be_seen_counts() {
    let mine = ["secretapp".to_string()];
    let see = |v: &[View]| decide(v, SCREEN, &mine, Some("open the settings"));
    let (plain, secret) = (|x, w| view("chrome", x, w, Kind::Plain), |x, w| view("chrome", x, w, Kind::Secret(SIGN_IN)));
    assert_eq!(see(&[plain(0, 1920)]), Sight::Show);
    assert_eq!(see(&[plain(0, 960), secret(960, 960)]), Sight::Pause(SIGN_IN), "beside");
    assert_eq!(see(&[plain(0, 1900), secret(0, 1920)]), Sight::Pause(SIGN_IN), "its edge looks out");
    assert_eq!(see(&[plain(0, 1920), secret(0, 1920)]), Sight::Show, "hidden");
    assert_eq!(see(&[plain(0, 960), plain(960, 960), secret(0, 1920)]), Sight::Show, "hidden by two together");
    assert_eq!(see(&[View { solid: false, ..plain(0, 1920) }, secret(0, 1920)]), Sight::Pause(SIGN_IN), "shines through");
    assert_eq!(see(&[plain(0, 1920), secret(1920, 1920)]), Sight::Show, "on the other monitor");
    assert_eq!(see(&[view("chrome", 100, 300, Kind::Secret(PASSWORD)), plain(0, 1920)]), Sight::Pause(PASSWORD), "a small one in front");
    assert_eq!(see(&[view("chrome", 0, 1920, Kind::Unread)]), Sight::Wait);
    assert_eq!(see(&[view("chrome", 0, 960, Kind::Unread), secret(960, 960)]), Sight::Pause(SIGN_IN), "the stronger one wins");
    assert_eq!(decide(&[], Rect::default(), &[], None), Sight::Wait, "no screen");
    let private = view("SecretApp", 0, 500, Kind::Unread);
    assert_eq!(see(&[private.clone(), plain(0, 1920)]), Sight::Black(vec![private.rect]), "never read, always black");
    assert_eq!(see(&[View { app: String::new(), ..plain(0, 1920) }]), Sight::Black(vec![SCREEN]), "an unknown app counts as private");
    assert!(!to_read(&[private, plain(0, 1920)], SCREEN, &mine).iter().any(|v| v.app == "SecretApp"));
    // A password manager pauses video for the AI, listed or not; a recording has it in black, as before.
    let keepass = [view("KeePassXC", 0, 500, Kind::Unread)];
    assert_eq!((see(&keepass), decide(&keepass, SCREEN, &["keepassxc".into()], None)), (Sight::Pause(MANAGER), Sight::Black(vec![keepass[0].rect])));
}

#[test]
fn messages_are_black_unless_the_request_is_about_them() {
    let (chat, mail) = (View { front: true, ..view("chrome", 0, 960, whatsapp()) }, view("chrome", 960, 960, web("Inbox (3)", "mail.google.com/mail/u/0/#inbox", &[])));
    let both = [chat.clone(), mail.clone()];
    let see = |request| decide(&both, SCREEN, &[], request);
    assert_eq!(see(Some("what is the weather")), Sight::Black(vec![chat.rect, mail.rect]));
    assert_eq!(see(Some("open WhatsApp and find Rahul")), Sight::Black(vec![mail.rect]));
    assert_eq!(see(Some("reply that I am late")), Sight::Black(vec![mail.rect]), "the one in front");
    assert_eq!(see(Some("mera last email padho")), Sight::Black(vec![chat.rect]));
    assert_eq!(see(Some("व्हाट्सएप पर भेजो")), Sight::Black(vec![mail.rect]));
    assert_eq!(see(None), Sight::Show, "a recording the user keeps");
    for (app, title, address) in [("slack", "general", ""), ("whatsapp.root", "WhatsApp", ""), ("chrome", "Chat", "https://web.telegram.org/k/"), ("msedge", "Post", "linkedin.com/messaging/thread/2"), ("chrome", "(3) WhatsApp", "foo"), ("chrome", "Direct", "instagram.com/direct/t/1")] {
        assert!(matches!(kind(app, title, Some(&page(title, address, &[]))), Kind::Chat(_)), "{app} {address}");
    }
    for (title, address) in [("Download WhatsApp", "whatsapp.com/download"), ("Profile", "linkedin.com/in/x"), ("Reels", "instagram.com/reels")] { assert_eq!(web(title, address, &[]), Kind::Plain, "{address}"); }
    assert_eq!(kind("slack", "Sign in | Slack", Some(&[el("password:Password", 1)])), Kind::Secret(PASSWORD), "also in a messaging app");
    let toast = [view("shellexperiencehost", 1500, 400, Kind::Plain)];
    assert!(matches!(decide(&toast, SCREEN, &[], Some("x")), Sight::Black(_)), "a notification may hold a code");
}

#[test]
fn what_is_not_read_is_unknown() {
    assert_eq!(kind("chrome", "Shop", None), Kind::Unread);
    assert_eq!(kind("chrome", "Shop", Some(&[el("edit:Address and search bar", 1)])), Kind::Unread, "the page is still missing");
    assert_eq!(kind("slack", "Slack", None), Kind::Unread);
    assert_eq!(kind("chrome", "", Some(&[el("document:Bitwarden", 1), el("listitem:Example", 2)])), Kind::Secret(MANAGER), "an extension");
    assert_eq!(kind("notepad", "Password list - Notepad", Some(&[el("document:Text editor", 1)])), Kind::Plain);
    assert_eq!(kind("someapp", "Log in", Some(&[el("edit:User name", 1), el("button:Log in", 1)])), Kind::Secret(SIGN_IN));
}

#[test]
fn a_pause_ends_only_after_a_quiet_second() {
    let (t, mut c) = (Instant::now(), Calm::default());
    let at = |ms| t + Duration::from_millis(ms);
    let r = Rect { x: 1, y: 2, w: 3, h: 4 };
    assert_eq!(c.settle(at(0), Sight::Show), Sight::Show);
    assert_eq!(c.settle(at(10), Sight::Wait), Sight::Wait);
    assert_eq!(c.settle(at(20), Sight::Show), Sight::Show, "a page that had to be read first does not hold it up");
    assert_eq!(c.settle(at(100), Sight::Pause(SIGN_IN)), Sight::Pause(SIGN_IN));
    assert_eq!(c.settle(at(200), Sight::Show), Sight::Pause(SIGN_IN));
    assert_eq!(c.settle(at(900), Sight::Pause(CODE)), Sight::Pause(CODE), "from the password to the code");
    assert_eq!(c.settle(at(1000), Sight::Show), Sight::Pause(CODE));
    assert_eq!(c.settle(at(1500), Sight::Wait), Sight::Wait);
    assert_eq!(c.settle(at(2001), Sight::Show), Sight::Show);
    // What was black stays so while the window fades.
    assert_eq!(c.settle(at(3000), Sight::Black(vec![r])), Sight::Black(vec![r]));
    assert_eq!(c.settle(at(3300), Sight::Show), Sight::Black(vec![r]));
    assert_eq!(c.settle(at(3501), Sight::Show), Sight::Show);
}

#[test]
fn only_fields_with_secrets_are_blacked_out() {
    for f in ["password:", "edit:Password", "edit:Enter OTP", "edit:CVV", "edit:Card number", "edit:UPI PIN", "edit:MM / YY", "edit:Verification code"] { assert!(secret_field(&el(f, 1)), "{f}"); }
    for f in ["edit:Email", "edit:PIN code", "edit:Pincode", "edit:UPI ID", "text:Password", "button:Show password", "edit:Coupon code", "edit:Search", "edit:Gift card number"] { assert!(!secret_field(&el(f, 1)), "{f}"); }
}

/// Run alone: cargo test -p skyfall-core guard_cost -- --ignored --nocapture
#[test]
#[ignore = "measures"]
fn guard_cost() {
    let inside: Vec<String> = (0..400).map(|i| format!("{}:Some ordinary words of a page number {i}", ["text", "button", "hyperlink", "edit"][i % 4])).collect();
    let p = page("Long page", "news.example/a", &inside.iter().map(String::as_str).collect::<Vec<_>>());
    let views: Vec<View> = (0..12).map(|i| view("chrome", i * 100, 700, Kind::Plain)).collect();
    let time = |what: &str, f: &dyn Fn()| {
        let mut t: Vec<f64> = (0..2000).map(|_| { let s = Instant::now(); f(); s.elapsed().as_secs_f64() * 1e6 }).collect();
        t.sort_by(f64::total_cmp);
        println!("{what}: median {:.1} us, 99 of 100 below {:.1} us", t[1000], t[1980]);
    };
    time("decide, 12 windows", &|| { std::hint::black_box(decide(&views, SCREEN, &["x".into()], Some("open it"))); });
    time("kind, a page of 400 elements", &|| { std::hint::black_box(kind("chrome", "Long page", Some(&p))); });
}
