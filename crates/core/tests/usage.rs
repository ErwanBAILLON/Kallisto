//! Restarting her must never reset what she has spent today, and nothing
//! that looks like a secret may reach the journal.

use kallisto_core::{Config, EnergyConfig, Engine, Event, LocalPolicy};
use kallisto_cortex::{FakeCortex, Intention, Thought};
use kallisto_memory::Memory;
use kallisto_policy::SpeechPolicy;

const H: i64 = 3600;
const D0: i64 = 20_802 * 86_400;

fn engine_on(
    dir: &std::path::Path,
    tokens: u64,
    now: i64,
) -> Engine<FakeCortex, Memory, LocalPolicy> {
    let cfg = Config {
        energy: EnergyConfig {
            daily_token_cap: 20_000,
            ..EnergyConfig::default()
        },
        ..Config::default()
    };
    Engine::new(
        FakeCortex::repeating(Thought {
            intentions: vec![Intention::Say { text: "ok".into() }],
            tokens_used: tokens,
        }),
        Memory::open(dir).unwrap(),
        LocalPolicy::new(SpeechPolicy::default()),
        cfg,
        now,
    )
    .unwrap()
}

#[test]
fn a_restart_keeps_todays_spending_and_the_cap_still_holds() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut e = engine_on(dir.path(), 6_000, D0 + 10 * H);
        e.handle(Event::user_message("un"), D0 + 10 * H);
        e.handle(Event::user_message("deux"), D0 + 10 * H + 5);
        assert_eq!(e.energy().tokens_today(), 12_000);
    } // the process dies here
    let mut e = engine_on(dir.path(), 6_000, D0 + 10 * H + 60);
    assert_eq!(
        e.energy().tokens_today(),
        12_000,
        "restart must not reset the day"
    );
    assert!(e.energy().value() < 100.0, "nor refill the energy");
    e.handle(Event::user_message("trois"), D0 + 10 * H + 70);
    assert_eq!(e.energy().tokens_today(), 18_000);
    // 18 000 of 20 000 spent, the next 5 500-token estimate does not fit: refused even for an urgent event.
    let before = e.cortex().calls();
    e.handle(Event::user_message("quatre"), D0 + 10 * H + 80);
    assert_eq!(
        e.cortex().calls(),
        before,
        "the cap held across the restart"
    );
}

#[test]
fn a_new_day_starts_clean_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut e = engine_on(dir.path(), 6_000, D0 + 10 * H);
        e.handle(Event::user_message("un"), D0 + 10 * H);
    }
    let e = engine_on(dir.path(), 6_000, D0 + 86_400 + 9 * H);
    assert_eq!(e.energy().tokens_today(), 0);
}

#[test]
fn a_corrupt_usage_file_does_not_prevent_starting() {
    let dir = tempfile::tempdir().unwrap();
    let _ = engine_on(dir.path(), 1, D0);
    std::fs::write(dir.path().join("usage.json"), "{not json").unwrap();
    let e = engine_on(dir.path(), 1, D0 + 10);
    assert_eq!(e.energy().tokens_today(), 0);
}

#[test]
fn secrets_typed_to_her_never_reach_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = engine_on(dir.path(), 100, D0 + 10 * H);
    e.handle(
        Event::user_message(
            "mon mot de passe: hunter2 et le token ghp_a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5",
        ),
        D0 + 10 * H,
    );
    let day = kallisto_core::engine::day_string(D0 + 10 * H);
    let j = std::fs::read_to_string(dir.path().join("journal").join(format!("{day}.md"))).unwrap();
    assert!(j.contains("reveil"), "{j}");
    assert!(!j.contains("hunter2") && !j.contains("ghp_a1b2"), "{j}");
    assert!(j.contains("[masque]"), "{j}");
}
