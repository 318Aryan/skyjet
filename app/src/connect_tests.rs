use super::*;
use std::io::BufRead;

/// Stands in for Google and Meta. Answers on 127.0.0.1 and keeps what it was asked.
pub struct Fake { pub url: String, asked: Arc<Mutex<Vec<String>>> }
type Say = dyn Fn(&str, &str) -> (u16, Value) + Send + Sync;
impl Fake {
    /// `say` gets "METHOD path?query" and the body. Status 0 never answers.
    pub fn start(say: impl Fn(&str, &str) -> (u16, Value) + Send + Sync + 'static) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", door.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let (kept, say): (_, Arc<Say>) = (asked.clone(), Arc::new(say));
        std::thread::spawn(move || for c in door.incoming().flatten() {
            let (kept, say) = (kept.clone(), say.clone());
            std::thread::spawn(move || {
                let mut r = std::io::BufReader::new(c.try_clone().unwrap());
                let (mut head, mut line) = (String::new(), String::new());
                while r.read_line(&mut line).is_ok_and(|n| n > 2) { head += &line; line.clear(); }
                if head.is_empty() { return; }
                let of = |n: &str| head.lines().find_map(|l| l.to_lowercase().strip_prefix(n).map(|_| l[n.len()..].trim().to_owned())).unwrap_or_default();
                let mut body = vec![0; of("content-length:").parse().unwrap_or(0)];
                r.read_exact(&mut body).unwrap();
                let (what, body) = (head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_owned(), String::from_utf8(body).unwrap());
                lock(&kept).push(format!("{what}\n{}|{}\n{body}", of("authorization:"), of("if-match:")));
                let (code, v) = say(&what, &body);
                if code == 0 { std::thread::sleep(Duration::from_secs(60)); return; }
                let v = if v.is_null() { String::new() } else { v.to_string() };
                let _ = write!(&c, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{v}", v.len());
            });
        });
        Self { url, asked }
    }
    pub fn asked(&self, what: &str) -> Vec<String> { lock(&self.asked).iter().filter(|a| a.starts_with(what)).cloned().collect() }
}
impl Connections {
    /// Signed in to everything, at the fake.
    pub fn pretend(&self, f: &Fake) {
        self.local.set(f.url.clone()).unwrap();
        self.put(CLIENT, json!({"id": "me.apps.googleusercontent.com", "secret": "shh"})).unwrap();
        for s in [Gmail, Calendar] { self.put(s.slot(), json!({"refresh": format!("refresh-{}", s.slot()), "account": "sam@flipi.example"})).unwrap(); }
        self.put(Whatsapp.slot(), json!({"token": "meta-token", "number": "111", "business": "222", "account": "+1 555 0100 (Flipi)"})).unwrap();
    }
}
pub fn token() -> (u16, Value) { (200, json!({"access_token": "pass-1", "expires_in": 3600})) }
fn permit() -> Permit { Gate::new().permit() }
fn field(body: &str, k: &str) -> String { Url::parse(&format!("http://x/?{body}")).unwrap().query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.into_owned()).unwrap_or_default() }
/// What the browser does at the end of a sign-in.
fn visit(back: &str, query: &str) -> String {
    let mut c = std::net::TcpStream::connect(back.trim_start_matches("http://")).unwrap();
    write!(c, "GET /{query} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut s = String::new();
    let _ = c.read_to_string(&mut s);
    s
}

#[test]
fn signs_in_with_pkce_and_state_and_signs_out_for_good() {
    let f = Fake::start(|what, _| match what.split(['?', ' ']).nth(1).unwrap() {
        "/token" => (200, json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600, "scope": Gmail.scopes().join(" ")})),
        "/gmail/v1/users/me/profile" => (200, json!({"emailAddress": "sam@flipi.example"})),
        _ => (200, Value::Null),
    });
    let c = Connections::default();
    c.local.set(f.url.clone()).unwrap();
    assert!(c.save_client("not-an-id", "").is_err() && c.save_client("a&b.apps.googleusercontent.com", "").is_err());
    c.save_client(" me.apps.googleusercontent.com ", "shh").unwrap();
    assert!(c.tools().is_empty() && c.prompt().is_empty() && c.now().is_empty(), "nothing is added while nothing is connected");
    let asked = Mutex::new(String::new());
    c.sign_in(Gmail, &permit(), |url| {
        *lock(&asked) = url.into();
        let q = url.split_once('?').unwrap().1.to_owned();
        std::thread::spawn(move || {
            let (back, state) = (field(&q, "redirect_uri"), field(&q, "state"));
            // Somebody else's page or program cannot put its own code in.
            assert!(visit(&back, "?code=evil&state=guess").starts_with("HTTP/1.1 404"));
            assert!(visit(&back, "favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(visit(&back, &format!("?state={state}&code=4%2Fgood")).contains("Back to Skyfall"));
        });
        Ok(())
    }).unwrap();
    let url = lock(&asked).split_once('?').unwrap().1.to_owned();
    assert!(field(&url, "redirect_uri").starts_with("http://127.0.0.1:"));
    assert_eq!(field(&url, "scope"), Gmail.scopes().join(" "));
    let swap = f.asked("POST /token").remove(0);
    let body = swap.lines().last().unwrap();
    assert_eq!((field(body, "code"), field(body, "client_secret")), ("4/good".into(), "shh".into()));
    assert_eq!(field(&url, "code_challenge"), URL_SAFE_NO_PAD.encode(Sha256::digest(field(body, "code_verifier"))));
    assert_eq!((c.ready(Gmail), c.ready(Calendar), c.account(Gmail)), (true, false, "sam@flipi.example".into()));
    assert!(!c.status().to_string().contains("shh"), "the page gets no secret");
    assert_eq!(c.tools().len(), 3);

    c.sign_out(Gmail).unwrap();
    assert!(f.asked("POST /revoke")[0].ends_with("token=r"));
    assert!(lock(&c.saved).is_empty(), "nothing stays behind");
}

#[test]
fn a_sign_in_can_be_refused_cancelled_or_incomplete() {
    let f = Fake::start(|what, _| if what.contains("/token") { (200, json!({"access_token": "a", "refresh_token": "r", "expires_in": 3600, "scope": Gmail.scopes()[0]})) } else { (200, Value::Null) });
    let c = Connections::default();
    c.local.set(f.url.clone()).unwrap();
    c.save_client("me.apps.googleusercontent.com", "").unwrap();
    let with = |answer: &'static str| c.sign_in(Gmail, &permit(), move |url| {
        let q = url.split_once('?').unwrap().1.to_owned();
        std::thread::spawn(move || visit(&field(&q, "redirect_uri"), &format!("?state={}&{answer}", field(&q, "state"))));
        Ok(())
    }).unwrap_err().to_string();
    assert!(with("error=access_denied").contains("did not allow"));
    assert!(with("code=x").contains("every box"));
    assert_eq!(f.asked("POST /revoke").len(), 1, "a permission that is of no use is given back");
    let gate = Gate::new();
    let g = gate.clone();
    std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(50)); g.cancel_all(); });
    assert!(c.sign_in(Gmail, &gate.permit(), |_| Ok(())).unwrap_err().is::<Halt>());
    assert!(!c.ready(Gmail));
}

#[test]
fn an_old_pass_is_renewed_once_and_an_ended_sign_in_says_so() {
    let n = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = n.clone();
    let f = Fake::start(move |what, _| {
        let turn = || count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if what.contains("/token") { return match turn() { 0 | 1 => token(), _ => (400, json!({"error": "invalid_grant"})) }; }
        if turn() == 1 { (401, json!({"error": {"message": "Invalid Credentials"}})) } else { (200, json!({"ok": true})) }
    });
    let c = Connections::default();
    c.pretend(&f);
    let ask = || c.google(Gmail, &Req { path: "/gmail/v1/users/me/profile", ..Default::default() }, &permit());
    // token 0, refused 1, token 2 fails: the grant has ended.
    let e = ask().unwrap_err().to_string();
    assert!(e.contains("has ended") && e.contains("website"), "{e}");
    assert!(!c.ready(Gmail) && c.ready(Calendar));
    assert_eq!(ask().unwrap_err().to_string(), e, "it goes on saying why");
    assert_eq!(f.asked("GET").len(), 1);
}

#[test]
fn errors_are_said_in_plain_words() {
    let say = |code, v: Value| format!("{:#}", answer(Gmail, code, v).unwrap_err());
    assert!(say(403, json!({"error": {"errors": [{"reason": "accessNotConfigured"}]}})).contains("not switched on"));
    assert!(say(403, json!({"error": {"errors": [{"reason": "userRateLimitExceeded"}]}})).contains("limit"));
    assert!(say(429, json!({})).contains("limit") && say(404, json!({})).contains("Look it up"));
    assert!(answer(Gmail, 503, Value::Null).unwrap_err().downcast_ref::<Lost>().unwrap().maybe);
    assert!(refused(400, &json!({"error": "invalid_request", "error_description": "client_secret is missing."})).contains("client secret"));
    // Nobody listens there, so nothing was sent.
    let c = Connections::default();
    let f = Fake { url: "http://127.0.0.1:9".into(), asked: Arc::default() };
    c.pretend(&f);
    let e = c.whatsapp(&Req { path: "/x", ..Default::default() }, &permit()).unwrap_err();
    assert!(!e.downcast_ref::<Lost>().unwrap().maybe && !format!("{e:#}").contains("127.0.0.1"), "{e:#}");
}

#[test]
fn the_page_can_connect_and_disconnect_from_the_runtimes_own_thread() {
    let f = Fake::start(|_, _| (200, json!({"display_phone_number": "+1 555 0100", "verified_name": "Flipi"})));
    let c = Connections::default();
    c.pretend(&f);
    // As Tauri runs a command.
    tauri::async_runtime::block_on(tauri::async_runtime::spawn(async move {
        c.connect_whatsapp("token", "111", "222", &permit()).unwrap();
        assert_eq!(c.account(Whatsapp), "+1 555 0100 (Flipi)");
        c.sign_out(Calendar).unwrap();
        assert!(!c.ready(Gmail) && c.ready(Whatsapp), "Google ends both of its services");
    })).unwrap();
    assert_eq!(f.asked("POST /revoke").len(), 1);
}

#[test]
fn the_production_client_goes_to_fixed_hosts_only() {
    let c = Connections::default();
    for (s, host) in [(Gmail, "gmail.googleapis.com"), (Calendar, "www.googleapis.com"), (Whatsapp, "graph.facebook.com")] {
        let u = c.url(s.host(), "/a", &[("q", "x&y=@evil.example")]).unwrap();
        assert_eq!((u.scheme(), u.host_str(), u.query_pairs().count()), ("https", Some(host), 1));
    }
    for bad in ["../x", "a/b", "a?b", "", "x@evil"] { assert!(key(bad).is_err(), "{bad}"); }
}

#[test]
fn mails_are_built_and_read() {
    let to = [address("Priya <Priya@Flipi.example>").unwrap()];
    let text = "Hi Priya,\n.\nनमस्ते";
    let subject = "Rechnung für März und ein ziemlich langer Betreff mit Ümläuten 🙂🙂🙂";
    let m = String::from_utf8(URL_SAFE.decode(raw(&Mail { to: &to, cc: &[], subject, text, answers: Some(("<a@b>", "<c@d>\r\nBcc: evil@x.example")) }).unwrap()).unwrap()).unwrap();
    let (head, body) = m.split_once("\r\n\r\n").unwrap();
    assert!(head.contains("To: priya@flipi.example\r\n") && head.contains("References: <c@d>\r\n <a@b>\r\n") && !head.contains("evil"), "{head}");
    assert!(head.lines().all(|l| l.is_ascii() && l.len() <= 78));
    let coded: String = head.split("=?UTF-8?B?").skip(1).map(|w| String::from_utf8(STANDARD.decode(w.split("?=").next().unwrap()).unwrap()).unwrap()).collect();
    assert_eq!(coded, subject);
    assert_eq!(String::from_utf8(STANDARD.decode(body.replace("\r\n", "")).unwrap()).unwrap(), text.replace('\n', "\r\n"));
    assert!(raw(&Mail { to: &to, cc: &[], subject: "a\r\nBcc: x@y.example", text, answers: None }).is_err());
    for bad in ["priya", "a@b", "a@b.example\r\nBcc: c@d.example", "a@b.example, c@d.example", "pаypal@x.example", "a b@c.example"] { assert!(address(bad).is_err(), "{bad}"); }
    assert_eq!(people("\"Sharma, Priya\" <p@x.example>, bob@y.example"), [("p@x.example".into(), "Sharma, Priya".into()), ("bob@y.example".into(), String::new())]);
    assert_eq!(plain("<head><title>no</title></head><style>p{a:b}</style><p>Hi&nbsp;you &amp; me</p><!-- <b> --><div>1 &lt; 2<br>end</div><script>x"), "Hi you & me\n\n1 < 2\nend");
}

#[test]
fn a_long_mail_comes_in_pages() {
    let long = "ß".repeat(PAGE + 5);
    let data = URL_SAFE_NO_PAD.encode(&long);
    let f = Fake::start(move |what, _| if what.contains("/token") { token() } else { (200, json!({"id": "m1", "payload": {"mimeType": "multipart/mixed", "headers": [{"name": "from", "value": "Bob <bob@y.example>"}],
        "parts": [{"mimeType": "text/plain", "body": {"data": data}}, {"filename": "bill.pdf", "mimeType": "application/pdf"}]}})) });
    let c = Connections::default();
    c.pretend(&f);
    let two = c.mail("m1", 2, &permit()).unwrap();
    assert_eq!((text(&two["text"]), text(&two["page"]), &two["attachments"]), ("ßßßßß", "2 of 2", &json!(["bill.pdf"])));
    assert!(c.mail("m1", 3, &permit()).is_err());
    assert_eq!(lock(&c.known)["bob@y.example"], "Bob");
}

#[test]
fn times_carry_this_pcs_distance_from_utc() {
    let m = moment("2026-12-31T17:00").unwrap();
    assert!(m.starts_with("2026-12-31T17:00:00") && m.len() == 25, "{m}");
    assert_eq!(moment("2026-12-31T17:00:30Z").unwrap(), "2026-12-31T17:00:30Z");
    for bad in ["tomorrow", "2026-02-30T10:00", "2026-12-31T25:00", "2026-12-31T17:00 PM", "2026-12-31"] { assert!(moment(bad).is_err(), "{bad}"); }
    assert_eq!(when("2026-12-31").unwrap(), json!({"date": "2026-12-31", "dateTime": null}));
    assert!(when("2026-13-01").is_err());
    assert_eq!(shown(&json!({"dateTime": m})), "2026-12-31 17:00");
    assert_eq!((offset(330), offset(-210)), ("+05:30".into(), "-03:30".into()));
}

#[test]
fn a_template_is_shown_as_the_reader_gets_it() {
    let t = json!({"parameter_format": "POSITIONAL", "components": [{"type": "BODY", "text": "{{2}} for {{1}}, {{2}}!"}, {"type": "FOOTER", "text": "Flipi"}, {"type": "BUTTONS", "buttons": [{"type": "URL", "text": "Pay", "url": "https://flipi.example"}]}]});
    let (shown, p) = fill(&t, &["{{2}}".into(), "Bill".into()]).unwrap();
    assert_eq!(shown, "Bill for {{2}}, Bill!\nFlipi\n[Pay] https://flipi.example");
    assert_eq!(p, [json!({"type": "text", "text": "{{2}}"}), json!({"type": "text", "text": "Bill"})]);
    assert!(fill(&t, &[]).is_err());
    let named = json!({"parameter_format": "NAMED", "components": [{"type": "BODY", "text": "Hi {{first}}"}]});
    assert_eq!(fill(&named, &["Jo".into()]).unwrap().1, [json!({"type": "text", "parameter_name": "first", "text": "Jo"})]);
    assert!(fill(&json!({"components": [{"type": "HEADER", "format": "IMAGE"}]}), &[]).is_err());
}
