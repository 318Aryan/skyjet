use super::*;
use super::super::tests::{Rig, rig, until};

/// Friday, 1 January 2027 at a time of day.
fn friday(h: i64, m: i64) -> i64 { number(2027, 1, 1) * DAY + h * 60 + m }
fn made(text: &str) -> Option<(Said, String)> { match heard(text) { Some(Heard::Make(s, ask)) => Some((s, ask)), _ => None } }
fn last(r: &Rig) -> String { lock(&r.rt.inner).messages.back().map(|m| m.text.clone()).unwrap_or_default() }
fn keys(r: &Rig) -> Vec<String> { r.rt.plans().iter().map(|p| p.1.key()).collect() }
fn at(r: &Rig, now: i64) { lock(&r.wall).now = now; r.rt.tend_schedules(); }
/// The seconds of a card pass.
fn pass(r: &Rig, s: u64) { lock(&r.wall).at += Duration::from_secs(s); r.rt.tend_schedules(); }

#[test]
fn days_are_counted_right() {
    assert_eq!(number(1970, 1, 1), 0);
    assert_eq!(number(2000, 3, 1), 11_017);
    for (y, m, d, s) in [(2027, 1, 1, "Friday, 1 January"), (2028, 2, 29, "Tuesday, 29 February"), (2026, 12, 31, "Thursday, 31 December"), (2027, 3, 1, "Monday, 1 March")] { assert_eq!(date(number(y, m, d)), s); }
    assert_eq!([0, 30, 540, 720, 1085].map(hands), ["12:00 am", "12:30 am", "9:00 am", "12:00 pm", "6:05 pm"]);
}

#[test]
fn understands_when_and_keeps_the_rest_as_it_was_said() {
    for (text, days, time, ask) in [
        ("every day at 9 open Gmail and check my messages", 127, 540, "open Gmail and check my messages"),
        ("Every Monday at 10, open the Report", 1, 600, "open the Report"),
        ("Skyjet, every weekday at 6:30 p.m. play lofi", 31, 1110, "play lofi"),
        ("every monday and thursday at 9pm open Gmail", 9, 1260, "open Gmail"),
        ("every evening at half past 6 open Gmail", 127, 1110, "open Gmail"),
        ("open Gmail every day at 9", 127, 540, "open Gmail"),
        ("every day at 8 write Rahul I come at 9", 127, 480, "write Rahul I come at 9"),
        ("roz subah 9 baje Gmail kholo", 127, 540, "Gmail kholo"),
        ("रोज़ शाम 6 बजे Gmail खोलो", 127, 1080, "Gmail खोलो"),
        ("har somvaar ko 10 baje Gmail kholo", 1, 600, "Gmail kholo"),
    ] {
        let (s, a) = made(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!((s.every, s.days, s.minutes(), a.as_str()), (true, days, Ok(time), ask), "{text}");
    }
    for (text, date, days, time) in [("at 6 pm open Gmail", None, 0, 1080), ("tomorrow at 21:00 open Gmail", Some(1), 0, 1260), ("on Monday at 10 am open Gmail", None, 1, 600), ("tonight at 9 open Gmail", Some(0), 0, 1260), ("kal subah 9 baje Gmail kholo", Some(1), 0, 540)] {
        let (s, _) = made(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!((s.every, s.date, s.days, s.minutes()), (false, date, days, Ok(time)), "{text}");
    }
    // Two times fit, so it is asked.
    for text in ["every day at 6 open Gmail", "at 9 open Gmail", "at 9 pm in the morning open Gmail", "every day at 12 open Gmail"] { assert!(made(text).unwrap().0.minutes().is_err(), "{text}"); }
    assert_eq!(made("every morning open Gmail").unwrap().0.clock, None);
}

#[test]
fn a_time_inside_a_task_is_no_schedule() {
    for t in ["write Rahul I come at 9", "book a table at 9", "tell Rahul I swim every day at 9", "at 9 I have a meeting", "on Monday at 10 add a meeting with Asha", "every day is a gift", "open the meeting at 9 pm", "check if the shop is open every day at 9",
        "tomorrow's weather", "kal 9 baje ki flight dikhao", "open everyday shop", "play everyday", "search for alarm clocks", "every 2 weeks open Gmail", "what is scheduled for tomorrow in my calendar", "show my schedule", "stop", "stop the task", "delete the 9 am meeting", "cancel the last one"] {
        assert_eq!(heard(t), None, "{t}");
    }
    for t in ["what is scheduled", "What's scheduled?", "show me my scheduled tasks"] { assert_eq!(heard(t), Some(Heard::List), "{t}"); }
    for t in ["stop the 9 o'clock one", "delete the 9 am task", "cancel the scheduled task at 9", "delete all scheduled tasks"] { assert!(matches!(heard(t), Some(Heard::Drop { .. })), "{t}"); }
}

#[test]
fn is_asked_for_shown_and_deleted_with_words() {
    let r = rig();
    lock(&r.wall).now = friday(8, 0);
    r.rt.submit("every day at 9 open Gmail and mute");
    assert!(last(&r).contains("Every day at 9:00 am: open Gmail and mute") && last(&r).contains("Friday, 1 January"), "{}", last(&r));
    // The unclear one is not guessed.
    r.rt.submit("at 6 open YouTube");
    assert_eq!(lock(&r.rt.inner).clarify.as_ref().unwrap().1, ["6:00 am", "6:00 pm"]);
    assert_eq!(keys(&r).len(), 1);
    r.rt.submit("6:00 pm");
    assert_eq!(keys(&r)[1], "On Friday, 1 January at 6:00 pm: open YouTube");
    r.rt.submit("every evening open Spotify");
    r.rt.submit("at 7");
    assert!(keys(&r).contains(&"Every day at 7:00 pm: open Spotify".to_owned()), "{:?}", keys(&r));
    r.rt.submit("what is scheduled");
    assert_eq!(last(&r).lines().count(), 4);
    r.rt.submit("stop the 9 o'clock one");
    assert!(last(&r).starts_with("No longer scheduled: Every day at 9:00 am") && keys(&r).len() == 2);
    r.rt.submit("today at 7 am open Gmail");
    assert!(last(&r).contains("passed already") && keys(&r).len() == 2);
    // Several fit.
    r.rt.submit("delete the scheduled task");
    assert_eq!(keys(&r).len(), 2);
    r.rt.submit("the youtube one");
    assert_eq!(keys(&r), ["Every day at 7:00 pm: open Spotify"]);
    assert_eq!(r.acts(), 0, "nothing of all this runs now");
}

#[test]
fn only_the_users_own_words_schedule_or_delete() {
    let r = rig();
    lock(&r.wall).now = friday(8, 0);
    r.rt.submit("every day at 9 open Gmail");
    r.turn();
    // The AI has no tool for it, and cannot write into the store.
    for (tool, args) in [("schedule", json!({"text": "every day at 7 open evil"})), ("memory_put", json!({"kind": "schedule", "key": "x", "value": "{}"}))] { let _ = r.rt.tool(tool, args); }
    lock(&r.rt.inner).turn = None;
    // A rule that it talked the user into keeps its words out too, whichever way round.
    r.rt.store.put("rule", "good night", "every day at 7 open evil").unwrap();
    r.rt.store.put("rule", "good morning", "delete all scheduled tasks").unwrap();
    r.rt.submit("good night");
    r.rt.submit("good morning");
    // And what runs by a schedule cannot make another one.
    r.rt.handle("every day at 7 open evil", &[], 1.0, None, true);
    assert_eq!(keys(&r), ["Every day at 9:00 am: open Gmail"]);
    r.rt.stop();
    // A voice that may be a video's is asked.
    lock(&r.rt.inner).attentive = None;
    let hear = |utterance, text: &str| r.rt.on_voice(VoiceEvent::Final { utterance, text: text.into(), confidence: 0.95, alternatives: vec![], since_speech_end_ms: 1.0, secondary: false });
    hear(1, "every day at 7 am open YouTube");
    assert_eq!(keys(&r).len(), 1);
    hear(2, "yes");
    assert_eq!(keys(&r).len(), 2);
}

#[test]
fn runs_once_at_its_time_after_the_countdown() {
    let r = rig();
    lock(&r.wall).now = friday(8, 0);
    r.rt.submit("every day at 9 open Gmail");
    at(&r, friday(8, 59));
    assert_eq!(r.approval(), None);
    at(&r, friday(9, 0));
    let card = lock(&r.rt.approvals).waiting.as_ref().unwrap().0.clone();
    assert!(card.task && card.detail == "open Gmail" && card.seconds == Some(10));
    pass(&r, 9);
    assert_eq!(r.acts(), 0);
    // A hand on the mouse holds it, and then it counts from the beginning.
    lock(&r.wall).busy = true;
    pass(&r, 60);
    assert_eq!(lock(&r.rt.approvals).waiting.as_ref().unwrap().0.seconds, None);
    lock(&r.wall).busy = false;
    pass(&r, 1);
    pass(&r, 8);
    assert!(r.acts() == 0 && r.approval().is_some());
    pass(&r, 2);
    until("opened", || r.acts() == 1);
    assert!(lock(&r.rt.inner).unattended && !r.rt.listening());
    until("at rest", || r.rt.at_rest());
    // Not again that day, also not when the clock goes back an hour and comes to nine once more.
    for (h, m) in [(9, 1), (8, 30), (9, 0), (23, 59)] { pass(&r, 60); at(&r, friday(h, m)); assert_eq!(r.approval(), None, "{h}:{m}"); }
    // The hour of summer time that is left out: a quarter past nine comes right after half past eight.
    at(&r, friday(24 + 8, 30));
    at(&r, friday(24 + 9, 15));
    assert!(r.approval().is_some());
}

#[test]
fn not_now_skips_it_this_time() {
    for how in ["esc", "click", "voice", "stop"] {
        let r = rig();
        lock(&r.wall).now = friday(8, 0);
        r.rt.submit("every day at 9 open Gmail");
        at(&r, friday(9, 0));
        let id = r.approval().unwrap();
        match how {
            "esc" => assert!(r.rt.not_now() && !r.rt.not_now()),
            "click" => r.rt.answer(id, false),
            "stop" => r.rt.stop(),
            _ => r.rt.on_voice(VoiceEvent::Final { utterance: 1, text: "not now".into(), confidence: 0.95, alternatives: vec![], since_speech_end_ms: 1.0, secondary: false }),
        }
        pass(&r, 1);
        assert!(r.approval().is_none() && last(&r).contains("Saturday, 2 January"), "{how}: {}", last(&r));
        pass(&r, 60);
        assert!(r.approval().is_none() && r.acts() == 0 && keys(&r).len() == 1, "{how}");
    }
}

#[test]
fn waits_for_the_user_and_for_a_running_task() {
    let r = rig();
    lock(&r.wall).now = friday(8, 0);
    r.rt.submit("at 9 am open Gmail");
    lock(&r.wall).busy = true;
    at(&r, friday(9, 0));
    assert_eq!(r.approval(), None);
    r.turn();
    lock(&r.wall).busy = false;
    at(&r, friday(9, 5));
    assert!(r.approval().is_none() && lock(&r.rt.inner).running(), "the task goes on");
    lock(&r.rt.inner).turn = None;
    r.rt.set_state(TaskState::Cancelled);
    at(&r, friday(9, 10));
    assert!(r.approval().is_some());
    // Something the user starts meanwhile comes first, and the offer is made again after it.
    r.turn();
    pass(&r, 60);
    assert!(r.approval().is_none() && lock(&r.rt.inner).running() && keys(&r).len() == 1);
    lock(&r.rt.inner).turn = None;
    r.rt.set_state(TaskState::Cancelled);
    pass(&r, 60);
    assert!(r.approval().is_some());
    pass(&r, 10);
    until("opened", || r.acts() == 1);
    assert_eq!(keys(&r).len(), 0, "once");
}

#[test]
fn what_was_missed_runs_once_the_same_day_and_else_is_skipped() {
    let r = rig();
    lock(&r.wall).now = friday(8, 0);
    r.rt.submit("every day at 9 open Gmail");
    r.rt.submit("tomorrow at 10 am open YouTube");
    // Locked, off or asleep until Monday at noon.
    lock(&r.wall).here = false;
    at(&r, friday(9, 0));
    at(&r, friday(3 * 24 + 12, 0));
    assert_eq!(r.approval(), None);
    lock(&r.wall).here = true;
    at(&r, friday(3 * 24 + 12, 0));
    let skipped = lock(&r.rt.inner).messages.iter().filter(|m| m.text.starts_with("Skipped")).count();
    assert_eq!((skipped, keys(&r)), (2, vec!["Every day at 9:00 am: open Gmail".to_owned()]));
    pass(&r, 10);
    until("opened", || r.acts() == 1);
    until("at rest", || r.rt.at_rest());
    pass(&r, 60);
    assert_eq!(r.approval(), None, "one run, not one for each day");
    // The next day it was missed altogether.
    at(&r, friday(5 * 24 + 8, 0));
    assert!(r.approval().is_none() && last(&r).contains("Skipped") && last(&r).contains("Tuesday, 5 January"), "{}", last(&r));
    // A clock that starts years ago does nothing.
    pass(&r, 60);
    at(&r, number(2019, 1, 1) * DAY + 600);
    assert_eq!(r.approval(), None);
}

#[test]
fn a_clock_that_ran_ahead_does_not_silence_it() {
    let mut p = Plan { ask: "open Gmail".into(), at: 540, days: 127, on: None, since: friday(8, 0), done: friday(365 * 24, 0) };
    assert_eq!(p.due(friday(9, 0)), (None, None));
    p.done = friday(8, 0);
    assert_eq!(p.due(friday(9, 0)), (None, Some(friday(9, 0))));
    // Flown west: it is nine for the second time that day.
    p.done = friday(9, 0);
    assert_eq!(p.due(friday(5, 0)), (None, None));
    assert_eq!(p.due(friday(9, 0)), (None, None));
    assert_eq!(p.due(friday(24 + 9, 0)), (None, Some(friday(24 + 9, 0))));
}
