use kallisto_core::card::{build_wake_card, Proprioception, WakeInputs, VARIABLE_MARKER};
use kallisto_core::{
    Decision, Drive, Drives, Energy, EnergyConfig, Event, Scheduler, SchedulerConfig, SkipReason,
    Vitality,
};

const H: i64 = 3600;

// ---- energy ----

#[test]
fn energy_regenerates_up_to_max() {
    let mut e = Energy::new(EnergyConfig::default(), 0);
    e.spend(30_000); // -80 units
    assert!((e.value() - 20.0).abs() < 1e-9);
    e.tick(5 * H);
    assert!((e.value() - 50.0).abs() < 1e-9);
    e.tick(100 * H);
    assert_eq!(e.value(), 100.0);
}

#[test]
fn vitality_thresholds() {
    let mut e = Energy::new(EnergyConfig::default(), 0);
    assert_eq!(e.vitality(), Vitality::Awake);
    e.spend(375 * 41); // 59
    assert_eq!(e.vitality(), Vitality::Normal);
    e.spend(375 * 30); // 29
    assert_eq!(e.vitality(), Vitality::Drowsy);
    e.spend(375 * 25); // 4
    assert_eq!(e.vitality(), Vitality::Asleep);
}

#[test]
fn daily_cap_blocks_spending_and_resets_next_day() {
    let cfg = EnergyConfig {
        daily_token_cap: 10_000,
        ..EnergyConfig::default()
    };
    let mut e = Energy::new(cfg, 0);
    assert!(e.can_spend(4000));
    e.spend(4000);
    e.spend(4000);
    assert!(!e.can_spend(4000));
    e.tick(86_400 + 10);
    assert_eq!(e.tokens_today(), 0);
    assert!(e.can_spend(4000));
}

// ---- drives ----

#[test]
fn drives_grow_with_time_and_cap_at_one() {
    let mut d = Drives::new(0);
    d.tick(10 * H);
    assert!((d.level(Drive::Bond) - 0.5).abs() < 1e-9);
    d.tick(1000 * H);
    assert_eq!(d.level(Drive::Bond), 1.0);
}

#[test]
fn events_move_drives() {
    let mut d = Drives::new(0);
    d.apply(&Event::alert("pod down"));
    assert!((d.level(Drive::Care) - 0.5).abs() < 1e-9);
    d.apply(&Event::ci_failed("build"));
    assert!((d.level(Drive::Improvement) - 0.4).abs() < 1e-9);
    d.tick(10 * H);
    d.apply(&Event::user_message("salut"));
    assert_eq!(d.level(Drive::Bond), 0.0);
}

#[test]
fn dominant_uses_weights() {
    let mut d = Drives::new(0);
    d.bump(Drive::Curiosity, 0.7);
    d.bump(Drive::Care, 0.6); // 0.6 * 1.5 = 0.9 beats 0.7
    let (which, score) = d.dominant();
    assert_eq!(which, Drive::Care);
    assert!((score - 0.9).abs() < 1e-9);
}

// ---- scheduler ----

fn setup() -> (Energy, Drives, Scheduler) {
    (
        Energy::new(EnergyConfig::default(), 0),
        Drives::new(0),
        Scheduler::new(SchedulerConfig::default()),
    )
}

#[test]
fn quiet_tick_does_not_wake() {
    let (e, d, s) = setup();
    assert_eq!(
        s.decide(&e, &d, &Event::tick(), 0),
        Decision::Skip(SkipReason::BelowThreshold)
    );
}

#[test]
fn strong_drive_wakes_then_refractory_blocks() {
    let (e, mut d, mut s) = setup();
    d.bump(Drive::Care, 0.7);
    assert_eq!(s.decide(&e, &d, &Event::tick(), 0), Decision::Wake);
    s.record_wake(0);
    assert_eq!(
        s.decide(&e, &d, &Event::tick(), 600),
        Decision::Skip(SkipReason::Refractory)
    );
    assert_eq!(s.decide(&e, &d, &Event::tick(), 3600), Decision::Wake);
}

#[test]
fn urgent_events_bypass_threshold_and_refractory() {
    let (e, d, mut s) = setup();
    s.record_wake(0);
    assert_eq!(
        s.decide(&e, &d, &Event::user_message("hey"), 10),
        Decision::Wake
    );
    assert_eq!(s.decide(&e, &d, &Event::alert("x"), 10), Decision::Wake);
}

#[test]
fn drowsy_only_wakes_for_alerts_and_asleep_for_nothing() {
    let (mut e, d, s) = setup();
    e.spend(375 * 80); // 20 units: drowsy
    assert_eq!(
        s.decide(&e, &d, &Event::user_message("hey"), 0),
        Decision::Skip(SkipReason::Drowsy)
    );
    assert_eq!(s.decide(&e, &d, &Event::alert("x"), 0), Decision::Wake);
    e.spend(375 * 15); // 5 units: asleep
    assert_eq!(
        s.decide(&e, &d, &Event::alert("x"), 0),
        Decision::Skip(SkipReason::Asleep)
    );
}

#[test]
fn daily_cap_blocks_even_urgent_events() {
    let cfg = EnergyConfig {
        daily_token_cap: 3000,
        ..EnergyConfig::default()
    };
    let e = Energy::new(cfg, 0);
    let (_, d, s) = setup();
    assert_eq!(
        s.decide(&e, &d, &Event::alert("x"), 0),
        Decision::Skip(SkipReason::NoBudget)
    );
}

// ---- card ----

fn card_for(event: &Event, self_md: &str) -> String {
    let e = Energy::new(EnergyConfig::default(), 0);
    let d = Drives::new(0);
    let p = Proprioception {
        uptime_secs: 125,
        restarts: 3,
        memory_bytes: 4096,
        version: "0.1.0".into(),
    };
    build_wake_card(&WakeInputs {
        self_md,
        user_md: "il aime le cafe",
        energy: &e,
        drives: &d,
        event,
        journal_tail: &["- 10:00 x".to_string()],
        proprio: &p,
        time_label: "10:05",
        screen: "notepad.exe - notes",
    })
}

#[test]
fn card_prefix_is_stable_across_events() {
    let a = card_for(&Event::tick(), "je suis moi");
    let b = card_for(&Event::alert("pod down"), "je suis moi");
    let cut = |s: &str| s[..s.find(VARIABLE_MARKER).unwrap()].to_owned();
    assert_eq!(cut(&a), cut(&b));
    assert_ne!(a, b);
}

#[test]
fn card_carries_proprioception_and_event() {
    let c = card_for(&Event::alert("pod down"), "je suis moi");
    assert!(c.contains("allumee depuis 2 min"));
    assert!(c.contains("redemarrages: 3"));
    assert!(c.contains("alerte critique: pod down"));
    assert!(c.contains("Energie: 100/100 (awake)"));
    assert!(c.contains("il aime le cafe"));
}

#[test]
fn a_big_thought_raises_the_budget_check_but_never_freezes_her_forever() {
    // Cap 20 000, default estimate 4 000.
    let cfg = EnergyConfig {
        daily_token_cap: 20_000,
        ..EnergyConfig::default()
    };
    let mut e = Energy::new(cfg, 0);
    let d = Drives::new(0);
    let mut s = Scheduler::new(SchedulerConfig::default());
    e.spend(9_000); // 11 000 left
    assert_eq!(s.decide(&e, &d, &Event::alert("x"), 0), Decision::Wake);
    // She learns that one thought can cost 9 000: 11 000 left still fits...
    s.observe_tokens(9_000);
    assert_eq!(s.decide(&e, &d, &Event::alert("x"), 0), Decision::Wake);
    e.spend(3_000); // ...but 8 000 left does not.
    assert_eq!(
        s.decide(&e, &d, &Event::alert("x"), 0),
        Decision::Skip(SkipReason::NoBudget)
    );
    // A freak 500 000-token answer is clamped to half the cap, not forever.
    s.observe_tokens(500_000);
    assert_eq!(s.est_tokens(20_000), 10_000);
}
