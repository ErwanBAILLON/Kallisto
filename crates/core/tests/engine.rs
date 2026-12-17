use kallisto_core::{Config, Drive, Engine, Event, LocalPolicy, Outgoing};
use kallisto_cortex::{FakeCortex, Intention, Thought};
use kallisto_memory::Memory;
use kallisto_policy::SpeechPolicy;

const H: i64 = 3600;
// 2026-12-15 00:00 in local-epoch seconds (a day boundary, so hours are exact).
const D0: i64 = 20_802 * 86_400;

fn thought(intentions: Vec<Intention>) -> Thought {
    Thought {
        intentions,
        tokens_used: 3000,
    }
}
fn say(t: &str) -> Intention {
    Intention::Say { text: t.into() }
}

type TestEngine = Engine<FakeCortex, Memory, LocalPolicy>;

fn engine(cortex: FakeCortex) -> (tempfile::TempDir, TestEngine) {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    let policy = LocalPolicy::new(SpeechPolicy::default());
    let e = Engine::new(cortex, mem, policy, Config::default(), D0).unwrap();
    (dir, e)
}

fn journal(e: &TestEngine, now: i64) -> String {
    let day = kallisto_core::engine::day_string(now);
    e.memory().journal_tail(&day, 100).unwrap().join("\n")
}

#[test]
fn replies_to_the_user_where_the_user_is() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![say("Salut")])));
    e.set_user_present(true);
    assert_eq!(
        e.handle(Event::user_message("coucou"), D0 + 10 * H),
        vec![Outgoing::Bubble("Salut".into())]
    );
    e.set_user_present(false);
    assert_eq!(
        e.handle(Event::user_message("re"), D0 + 10 * H + 5),
        vec![Outgoing::Telegram("Salut".into())]
    );
}

#[test]
fn quiet_ticks_never_call_the_cortex() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![say("x")])));
    for i in 0..20 {
        assert!(e.handle(Event::tick(), D0 + 10 * H + i * 60).is_empty());
    }
    assert_eq!(e.cortex().calls(), 0);
}

#[test]
fn a_strong_drive_wakes_once_then_refractory() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![Intention::Note {
        text: "j'explore".into(),
    }])));
    // Bond grows 0.05/h: after 20 h it passes the 0.9 threshold.
    let t = D0 + 20 * H;
    e.handle(Event::tick(), t);
    assert_eq!(e.cortex().calls(), 1);
    assert_eq!(
        e.drives().level(Drive::Bond),
        0.0,
        "the dominant drive is satisfied"
    );
    e.handle(Event::tick(), t + 60);
    assert_eq!(e.cortex().calls(), 1);
    assert!(journal(&e, t).contains("note: j'explore"));
}

#[test]
fn cortex_errors_are_journaled_and_not_retried_in_a_loop() {
    let (_d, mut e) = engine(FakeCortex::scripted(vec![
        Err("auth".into()),
        Err("auth".into()),
    ]));
    let t = D0 + 10 * H;
    assert!(e.handle(Event::ci_failed("build"), t).is_empty());
    assert!(e.handle(Event::tick(), t + 30).is_empty());
    assert_eq!(
        e.cortex().calls(),
        1,
        "second tick is inside the refractory window"
    );
    assert!(journal(&e, t).contains("erreur du cortex"));
    assert_eq!(
        e.energy().tokens_today(),
        0,
        "a failed thought costs nothing"
    );
}

#[test]
fn paused_engine_ignores_even_urgent_events() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![say("x")])));
    e.set_paused(true);
    assert!(e.handle(Event::alert("pod down"), D0 + 10 * H).is_empty());
    assert_eq!(e.cortex().calls(), 0);
    e.set_paused(false);
    assert_eq!(e.handle(Event::alert("pod down"), D0 + 10 * H + 1).len(), 1);
}

#[test]
fn spontaneous_speech_is_silenced_at_night_but_replies_are_not() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![say("coucou")])));
    // CI failure at 02:00: non-urgent, wakes, but speaking spontaneously is denied.
    let night = D0 + 2 * H;
    assert!(e.handle(Event::ci_failed("build"), night).is_empty());
    assert!(journal(&e, night).contains("se tait (QuietHours)"));
    // A user message at night is answered.
    assert_eq!(
        e.handle(Event::user_message("tu dors ?"), night + 5).len(),
        1
    );
}

#[test]
fn busy_user_is_not_interrupted() {
    let (_d, mut e) = engine(FakeCortex::repeating(thought(vec![say("coucou")])));
    e.set_user_busy(true);
    assert!(e.handle(Event::ci_failed("build"), D0 + 12 * H).is_empty());
    assert!(journal(&e, D0 + 12 * H).contains("se tait (UserBusy)"));
}

#[test]
fn nightly_sleep_consolidates_once_and_restores_energy() {
    let consolidation = thought(vec![
        Intention::Summary {
            text: "journee calme".into(),
        },
        Intention::Lesson {
            text: "ne pas insister".into(),
        },
        Intention::ProposeSelf {
            diff: "+ plus concise".into(),
        },
    ]);
    let (d, mut e) = engine(FakeCortex::repeating(consolidation));
    e.memory()
        .append_journal("2026-12-15", "10:00", "x")
        .unwrap();
    let t = D0 + 86_400 + 3 * H; // 03:00 the next day
    assert!(!e.sleep_if_due(D0 + 86_400 + 2 * H), "not yet");
    assert!(e.sleep_if_due(t));
    assert!(!e.sleep_if_due(t + 60), "only once a day");
    let summary = std::fs::read_to_string(d.path().join("summaries/2026-12-15.md")).unwrap();
    assert_eq!(summary, "journee calme");
    assert!(std::fs::read_to_string(d.path().join("lessons.md"))
        .unwrap()
        .contains("ne pas insister"));
    assert!(
        std::fs::read_to_string(d.path().join("proposals/2026-12-15.md"))
            .unwrap()
            .contains("plus concise")
    );
    assert_eq!(
        std::fs::read_to_string(d.path().join("self.md")).ok(),
        None,
        "self.md is never written"
    );
    assert_eq!(e.cortex().calls(), 1);
}
