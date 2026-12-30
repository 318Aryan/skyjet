//! Against a pretend Anthropic on this computer: no account, no cost.
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Mutex, MutexGuard, atomic::AtomicUsize};
use std::time::Instant;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

#[derive(Clone)]
enum Do { Ev(Value), Wait(u64), Refuse(u16, &'static str, &'static str), Hang }
use Do::*;

fn start() -> Do { Ev(json!({"type": "message_start", "message": {"usage": {"input_tokens": 1000, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0, "output_tokens": 1}}})) }
fn block(i: u32, b: Value, deltas: &[Value]) -> Vec<Do> {
    let mut v = vec![Ev(json!({"type": "content_block_start", "index": i, "content_block": b}))];
    v.extend(deltas.iter().map(|d| Ev(json!({"type": "content_block_delta", "index": i, "delta": d}))));
    v.push(Ev(json!({"type": "content_block_stop", "index": i})));
    v
}
fn thinking(i: u32) -> Vec<Do> { block(i, json!({"type": "thinking", "thinking": "", "signature": ""}), &[json!({"type": "signature_delta", "signature": "sig"})]) }
fn text(i: u32, t: &str) -> Vec<Do> { block(i, json!({"type": "text", "text": ""}), &[json!({"type": "text_delta", "text": t})]) }
/// The input arrives in pieces, as it really does.
fn call(i: u32, id: &str, name: &str, input: &str) -> Vec<Do> {
    let (a, b) = input.split_at(input.len() / 2);
    block(i, json!({"type": "tool_use", "id": id, "name": name, "input": {}}), &[json!({"type": "input_json_delta", "partial_json": a}), json!({"type": "input_json_delta", "partial_json": b})])
}
fn stop(why: &str) -> Vec<Do> { vec![Ev(json!({"type": "message_delta", "delta": {"stop_reason": why}, "usage": {"output_tokens": 100}})), Ev(json!({"type": "message_stop"}))] }
fn reply(parts: Vec<Vec<Do>>, why: &str) -> Vec<Do> { [vec![start()], parts.concat(), stop(why)].concat() }

struct Web { url: String, asked: Arc<Mutex<Vec<Value>>>, connections: Arc<AtomicUsize> }
fn web(replies: Vec<Vec<Do>>) -> Web {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let w = Web { url: format!("http://{}", l.local_addr().unwrap()), asked: Arc::default(), connections: Arc::default() };
    let (asked, connections) = (w.asked.clone(), w.connections.clone());
    std::thread::spawn(move || for s in l.incoming() {
        connections.fetch_add(1, SeqCst);
        let (mut s, asked, replies) = (s.unwrap(), asked.clone(), replies.clone());
        std::thread::spawn(move || -> std::io::Result<()> {
            s.set_nodelay(true)?;
            let mut b = BufReader::new(s.try_clone()?);
            loop {
                let (mut line, mut len, mut key, mut get) = (String::new(), 0, false, false);
                loop {
                    if b.read_line(&mut line)? == 0 { return Ok(()); }
                    let l = line.trim().to_lowercase();
                    get |= l.starts_with("get ");
                    key |= l == "x-api-key: test-key";
                    if let Some(n) = l.strip_prefix("content-length:") { len = n.trim().parse().unwrap(); }
                    if l.is_empty() { break; }
                    line.clear();
                }
                assert!(key);
                let mut body = vec![0; len];
                b.read_exact(&mut body)?;
                if get { s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}")?; continue; }
                let n = { let mut a = lock(&asked); a.push(serde_json::from_slice(&body).unwrap()); a.len() - 1 };
                let todo = replies.get(n).cloned().unwrap_or_default();
                if let Some(Refuse(code, head, message)) = todo.first() {
                    let v = json!({"type": "error", "error": {"type": "x", "message": message}}).to_string();
                    write!(s, "HTTP/1.1 {code} No\r\n{head}content-length: {}\r\n\r\n{v}", v.len())?;
                    continue;
                }
                s.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n")?;
                let mut ended = false;
                for d in todo {
                    match d {
                        Ev(v) => { ended = v["type"] == "message_stop"; let t = format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap()); write!(s, "{:x}\r\n{t}\r\n", t.len())?; }
                        Wait(ms) => std::thread::sleep(Duration::from_millis(ms)),
                        Hang => std::thread::sleep(Duration::from_secs(20)),
                        Refuse(..) => unreachable!(),
                    }
                }
                if !ended { return s.shutdown(std::net::Shutdown::Both); }
                s.write_all(b"0\r\n\r\n")?;
            }
        });
    });
    w
}

struct Rig { s: Arc<Session>, seen: Arc<Mutex<Vec<(Instant, String)>>>, ran: Arc<Mutex<Vec<(Instant, String)>>> }
/// Events and tool calls as short words, each with its time. `inspect` takes 150 ms, `act` 50 ms.
fn rig(url: &str) -> Rig {
    let (seen, ran): (Arc<Mutex<Vec<_>>>, Arc<Mutex<Vec<_>>>) = Default::default();
    let (sink, log) = (seen.clone(), ran.clone());
    let tool: Tool = Arc::new(move |name, args| {
        lock(&log).push((Instant::now(), format!("{name} {args}")));
        match name {
            "inspect" => std::thread::sleep(Duration::from_millis(150)),
            "act" => std::thread::sleep(Duration::from_millis(50)),
            "screenshot" => return Ok(vec![json!({"type": "image", "data": "AAAA", "mimeType": "image/jpeg"})]),
            "find_apps" => anyhow::bail!("no such app"),
            _ => {}
        }
        lock(&log).push((Instant::now(), format!("{name} end")));
        Ok(vec![json!({"type": "text", "text": "fine"})])
    });
    let launch = Launch { effort: "medium", system: crate::agent::system_prompt(""), model: "claude-haiku-5-5", api_key: Some("test-key".into()), tools: true, more: vec![], pipe: "", token: "", data: std::path::Path::new("") };
    let s = Session::start(launch, url, tool, move |e| lock(&sink).push((Instant::now(), match e {
        Event::TextDelta(t) => format!("delta {t}"), Event::Text(t) => format!("text {t}"), Event::TurnDone(Ok(())) => "done".into(), Event::TurnDone(Err(m)) => format!("failed {m}"),
        Event::Waiting(m) => format!("waiting {m}"), Event::Usage(_) => "usage".into(), Event::Cost(c) => format!("cost {c:.7}"), Event::Exited(_) => "exited".into(),
    }))).unwrap();
    Rig { s, seen, ran }
}
impl Rig {
    fn find(list: &Mutex<Vec<(Instant, String)>>, what: &str) -> Option<Instant> { lock(list).iter().find(|(_, t)| t.starts_with(what)).map(|(t, _)| *t) }
    fn at(&self, what: &str) -> Instant {
        let t = Instant::now();
        loop {
            if let Some(x) = Self::find(&self.seen, what).or_else(|| Self::find(&self.ran, what)) { return x; }
            assert!(t.elapsed() < Duration::from_secs(8), "never saw {what:?}: {:?} {:?}", lock(&self.seen), lock(&self.ran));
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn ask(&self, t: &str) { lock(&self.seen).clear(); lock(&self.ran).clear(); self.s.send(t).unwrap(); }
    fn failed(&self) -> String { self.at("failed"); lock(&self.seen).iter().find_map(|(_, t)| Some(t.strip_prefix("failed ")?.to_owned())).unwrap() }
}

#[test]
fn a_task_runs_over_one_connection_and_keeps_the_conversation() {
    let w = web(vec![
        reply(vec![thinking(0), call(1, "t1", "act", r#"{"actions":[]}"#), call(2, "t2", "screenshot", "{}"), call(3, "t3", "find_apps", r#"{"query":"x"}"#)], "tool_use"),
        reply(vec![text(0, "ok")], "end_turn"),
        reply(vec![text(0, "Four")], "end_turn"),
    ]);
    let r = rig(&w.url);
    std::thread::sleep(Duration::from_millis(100));
    r.ask("open it");
    r.at("done");
    // 2 requests of 1000 in, 100 out.
    { let s = lock(&r.seen); assert!(s.iter().any(|(_, t)| t == "cost 0.0003000"), "{s:?}"); }
    r.ask("two and two?");
    r.at("done");
    let asked = lock(&w.asked);
    assert_eq!(w.connections.load(SeqCst), 1);
    let m = asked[2]["messages"].as_array().unwrap();
    assert_eq!(m.iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "user", "assistant", "user"]);
    assert_eq!(m[1]["content"][0], json!({"type": "thinking", "thinking": "", "signature": "sig"}));
    assert_eq!(m[1]["content"][1]["input"], json!({"actions": []}));
    assert_eq!(m[2]["content"][0], json!({"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "fine"}], "is_error": false}));
    assert_eq!(m[2]["content"][1]["content"][0]["source"], json!({"type": "base64", "media_type": "image/jpeg", "data": "AAAA"}));
    assert_eq!(m[2]["content"][2]["is_error"], true);
    // What the cache and the signed thinking depend on.
    for k in ["system", "tools"] { assert_eq!(asked[0][k], asked[2][k]); }
    assert_eq!(asked[1]["messages"].as_array().unwrap()[..], m[..3]);
    assert!(asked[0]["tools"][0]["input_schema"].is_object() && asked[0]["tools"][0]["inputSchema"].is_null());
}

#[test]
fn the_second_look_gets_no_tools() {
    let w = web(vec![reply(vec![text(0, "fits")], "end_turn")]);
    let (tx, rx) = std::sync::mpsc::channel();
    let launch = Launch { effort: "medium", system: crate::agent::CHECK_PROMPT.into(), model: crate::agent::CHECK_MODEL, api_key: Some("test-key".into()), tools: false, more: vec![], pipe: "", token: "", data: std::path::Path::new("") };
    let s = Session::start(launch, &w.url, Arc::new(|_, _| unreachable!()), move |e| { let _ = tx.send(matches!(e, Event::TurnDone(Ok(())))); }).unwrap();
    s.send("{}").unwrap();
    while !rx.recv_timeout(Duration::from_secs(8)).unwrap() {}
    let asked = lock(&w.asked);
    assert!(asked[0]["tools"] == json!([]) && asked[0]["context_management"].is_null());
}

#[test]
fn tools_start_while_the_answer_streams_and_only_readers_overlap() {
    let two = [call(1, "a", "inspect", r#"{"hwnd":1}"#), call(2, "b", "inspect", r#"{"hwnd":2}"#), call(3, "c", "act", r#"{"actions":[]}"#), call(4, "d", "inspect", r#"{"hwnd":4}"#)];
    let w = web(vec![[vec![start()], two.concat(), vec![Wait(700)], stop("tool_use")].concat(), reply(vec![text(0, "ok")], "end_turn")]);
    let r = rig(&w.url);
    let t = Instant::now();
    r.ask("go");
    r.at("done");
    assert!(r.at(r#"inspect {"hwnd":2}"#) < r.at("inspect end"));
    assert!(r.at("act {") >= r.at("inspect end") && r.at(r#"inspect {"hwnd":4}"#) >= r.at("act end"));
    // All four were over before the slow stream was: about 700 ms, not 700 + 350.
    assert!(r.at("done") - t < Duration::from_millis(1000));
    let ids: Vec<_> = lock(&w.asked)[1]["messages"][2]["content"].as_array().unwrap().iter().map(|c| c["tool_use_id"].clone()).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
}

#[test]
fn a_stop_takes_effect_at_once_and_the_next_request_still_fits() {
    let w = web(vec![
        [vec![start()], thinking(0), call(1, "a", "act", r#"{"actions":[]}"#), text(2, "Now I"), vec![Hang]].concat(),
        [vec![start()], thinking(0), vec![Hang]].concat(),
        reply(vec![text(0, "Hello")], "end_turn"),
    ]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("act end");
    r.at("text");
    let t = Instant::now();
    r.s.interrupt().unwrap();
    let took = r.at("failed stopped") - t;
    // Usually under a millisecond or two; the margin is for a busy computer.
    assert!(took < Duration::from_millis(250), "{took:?}");
    r.ask("again");
    while lock(&w.asked).len() < 2 { std::thread::sleep(Duration::from_millis(1)); }
    std::thread::sleep(Duration::from_millis(50));
    r.s.interrupt().unwrap();
    r.at("failed stopped");
    // A stop with nothing running does not hurt the next request.
    r.s.interrupt().unwrap();
    r.ask("hello");
    r.at("done");
    let m = lock(&w.asked)[2]["messages"].clone();
    // The act that ran has its result; the reply that was only thinking left no trace.
    assert_eq!(m[2]["content"][0]["tool_use_id"], "a");
    assert_eq!(m.as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "user", "user", "user"]);
}

#[test]
fn calls_that_wait_behind_another_do_not_run_after_a_stop() {
    let w = web(vec![[vec![start()], call(0, "a", "inspect", "{}"), call(1, "b", "act", r#"{"actions":[]}"#), vec![Hang]].concat()]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("inspect");
    r.s.interrupt().unwrap();
    r.at("failed stopped");
    std::thread::sleep(Duration::from_millis(100));
    assert!(!lock(&r.ran).iter().any(|(_, t)| t.starts_with("act")));
}

#[test]
fn words_added_during_a_task_reach_the_next_step() {
    let w = web(vec![
        [vec![start()], call(0, "a", "inspect", "{}"), vec![Wait(100)], stop("tool_use")].concat(),
        [vec![start()], text(0, "Fine"), vec![Wait(200)], stop("end_turn")].concat(),
        reply(vec![text(0, "ok")], "end_turn"),
    ]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("inspect");
    r.s.send("the blue one").unwrap();
    r.at("text Fine");
    r.s.send("no, red").unwrap();
    r.at("done");
    let a = lock(&w.asked);
    assert_eq!(a[1]["messages"][2]["content"][1]["text"], "the blue one");
    assert_eq!(a[2]["messages"][4]["content"][0]["text"], "no, red");
}

#[test]
fn a_lost_connection_never_repeats_a_step() {
    let act = || call(0, "a", "act", r#"{"actions":[]}"#);
    let ok = || reply(vec![text(0, "ok")], "end_turn");
    // Cut before anything happened: the same request again.
    let w = web(vec![[vec![start()], thinking(0)].concat(), ok()]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("done");
    { let a = lock(&w.asked); assert_eq!(a[0], a[1]); }
    // Cut after a step: goes on with its result.
    let w = web(vec![[vec![start()], act()].concat(), ok()]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("done");
    assert_eq!(lock(&r.ran).iter().filter(|(_, t)| t.starts_with("act {")).count(), 1);
    assert_eq!(lock(&w.asked)[1]["messages"][2]["content"][0]["tool_use_id"], "a");
    // Twice is a failure, and so is a cut in the middle of what the user is reading.
    let w = web(vec![vec![start()], vec![start()]]);
    let r = rig(&w.url);
    r.ask("go");
    assert!(r.failed().contains("connection"));
    let w = web(vec![[vec![start()], text(0, "Your order")].concat(), ok()]);
    let r = rig(&w.url);
    r.ask("go");
    assert!(r.failed().contains("connection"));
    assert_eq!(lock(&w.asked).len(), 1);
}

#[test]
fn input_that_is_not_whole_is_never_run() {
    let w = web(vec![reply(vec![block(0, json!({"type": "tool_use", "id": "a", "name": "act", "input": {}}), &[json!({"type": "input_json_delta", "partial_json": "{\"actions\":[{\"kind\":"})])], "max_tokens"), reply(vec![text(0, "ok")], "end_turn")]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("done");
    assert!(lock(&r.ran).is_empty());
    let m = lock(&w.asked)[1]["messages"].clone();
    assert!(m[1]["content"][0]["input"].is_object() && m[2]["content"][0]["is_error"] == true);
}

#[test]
fn refusals_are_explained_and_retried_once_only_when_that_can_help() {
    let ok = || reply(vec![text(0, "ok")], "end_turn");
    for (code, head, says, asked, ends) in [
        (401, "", "key was not accepted", 1, false), (403, "", "may not do that", 1, false), (429, "retry-after: 40\r\n", "rate limit of this Anthropic key is reached. Try again in 40 seconds", 1, false),
        (429, "retry-after: 0\r\n", "", 2, false), (529, "", "", 2, false), (500, "", "", 2, false), (400, "", "credit balance", 1, true),
    ] {
        let w = web(vec![vec![Refuse(code, head, "credit balance")], ok()]);
        let r = rig(&w.url);
        r.ask("go");
        if says.is_empty() { r.at("done"); } else { let m = r.failed(); assert!(m.contains(says), "{code}: {m}"); }
        assert_eq!(lock(&w.asked).len(), asked, "{code}");
        // After an error the conversation itself caused, the next request gets a new one.
        assert_eq!(r.s.alive(), !ends, "{code}");
    }
    let w = web(vec![vec![Refuse(529, "", "")], vec![Refuse(529, "", "")], ok()]);
    let r = rig(&w.url);
    r.ask("go");
    assert!(r.failed().contains("overloaded") && lock(&w.asked).len() == 2);
    // Overload can also be reported inside a stream that began well.
    let w = web(vec![vec![start(), Ev(json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}))], ok()]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("done");
    let w = web(vec![reply(vec![call(0, "a", "inspect", "{}")], "refusal"), ok()]);
    let r = rig(&w.url);
    r.ask("go");
    assert!(r.failed().contains("refusal") && !r.s.alive() && lock(&w.asked).len() == 1);
}

#[test]
fn a_very_long_conversation_ends_with_its_request() {
    let full = Ev(json!({"type": "message_start", "message": {"usage": {"input_tokens": 5, "cache_read_input_tokens": 90_000, "output_tokens": 1}}}));
    let w = web(vec![[vec![full], text(0, "ok"), stop("end_turn")].concat()]);
    let r = rig(&w.url);
    r.ask("go");
    r.at("done");
    assert!(!r.s.alive());
}

#[test]
fn killing_ends_the_session() {
    let w = web(vec![vec![start(), Hang]]);
    let r = rig(&w.url);
    r.ask("go");
    while lock(&w.asked).is_empty() { std::thread::sleep(Duration::from_millis(1)); }
    r.s.kill();
    assert!(!r.s.alive());
    r.at("exited");
    assert!(r.s.send("x").is_err() && Rig::find(&r.seen, "failed").is_none());
}

#[test]
fn old_screenshots_go_together_with_all_thinking() {
    let mut replies: Vec<_> = (0..=SHOTS).flat_map(|_| [reply(vec![thinking(0), call(1, "a", "screenshot", "{}")], "tool_use"), reply(vec![text(0, "ok")], "end_turn")]).collect();
    replies.push(reply(vec![text(0, "ok")], "end_turn"));
    let w = web(replies);
    let r = rig(&w.url);
    for _ in 0..=SHOTS + 1 { r.ask("look"); r.at("done"); }
    let count = |v: &Value, t: &str| v["messages"].to_string().matches(&format!("\"type\":\"{t}\"")).count();
    let a = lock(&w.asked);
    let (before, after) = (&a[a.len() - 2], &a[a.len() - 1]);
    assert_eq!((count(before, "image"), count(before, "thinking")), (SHOTS + 1, SHOTS + 1));
    assert_eq!((count(after, "image"), count(after, "thinking")), (1, 0));
    assert_eq!(count(after, "tool_use"), count(after, "tool_result"));
}

/// `cargo test -p skyfall -- --ignored --nocapture real_key` once a key is saved in Skyfall. A few cents at most; nothing on this computer is touched.
#[test]
#[ignore = "uses the Anthropic key saved in Skyfall and costs money"]
fn real_key_benchmark() {
    let key = crate::providers::read_key("api").expect("save an Anthropic key in Settings, AI");
    let form = "Fill in Ada, ada@example.com and save\n\n<context mode=\"Execute\">[{\"hwnd\":102,\"app\":\"contacts\",\"title\":\"New contact\",\"front\":true}]</context>\n<controls hwnd=\"102\">\n1 edit \"Name\"\n2 edit \"Email\"\n4 button \"Save\"\n</controls>";
    for model in ["claude-haiku-5-5", "claude-sonnet-5-6", "claude-opus-5-6"] {
        let (tx, rx) = std::sync::mpsc::channel();
        let acted = tx.clone();
        let tool: Tool = Arc::new(move |_, _| { let _ = acted.send((Instant::now(), None)); Ok(vec![json!({"type": "text", "text": "{\"results\":[{\"ok\":true,\"verified\":true}],\"not_run\":0}\nwindow \"Contacts\"\n1 text \"Contact saved\""})]) });
        let launch = Launch { effort: "medium", system: crate::agent::system_prompt(""), model, api_key: Some(key.clone()), tools: true, more: vec![], pipe: "", token: "", data: std::path::Path::new("") };
        let s = Session::start(launch, URL, tool, move |e| if let Event::TurnDone(r) = e { let _ = tx.send((Instant::now(), Some(r))); }).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        let (mut first, mut total) = (vec![], vec![]);
        for _ in 0..10 {
            let (t, mut seen) = (Instant::now(), false);
            s.send(form).unwrap();
            loop {
                match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
                    (at, None) => if !std::mem::replace(&mut seen, true) { first.push(at - t); },
                    (at, Some(r)) => { r.unwrap(); total.push(at - t); break; }
                }
            }
        }
        s.kill();
        first.sort(); total.sort();
        println!("{model}: acted in {}/10, first act P50 {:?} P95 {:?}, whole request P50 {:?} P95 {:?}", first.len(), first.get(first.len() / 2), first.last(), total[5], total[9]);
    }
}

/// Sends a made-up key and no user data, to see that the real address, its certificate and our error text work together.
#[test]
#[ignore = "needs the internet"]
fn the_real_service_refuses_a_made_up_key() {
    let (tx, rx) = std::sync::mpsc::channel();
    let l = Launch { effort: "medium", system: crate::agent::system_prompt(""), model: "claude-haiku-5-5", api_key: Some("sk-ant-not-a-key".into()), tools: true, more: vec![], pipe: "", token: "", data: std::path::Path::new("") };
    let s = Session::start(l, URL, Arc::new(|_, _| Ok(vec![])), move |e| { let _ = tx.send(e); }).unwrap();
    s.send("hi").unwrap();
    let end = loop { if let Event::TurnDone(r) = rx.recv_timeout(Duration::from_secs(20)).unwrap() { break r } };
    assert!(end.unwrap_err().contains("key was not accepted"));
}
