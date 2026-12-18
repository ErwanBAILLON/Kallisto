//! Random-event invariants: whatever happens (errors, huge thoughts, storms,
//! pauses, busy users), the safety properties must hold at every step.

use kallisto_core::{Config, EnergyConfig, Engine, Event, EventKind, LocalPolicy};
use kallisto_cortex::{FakeCortex, Intention, Thought};
use kallisto_memory::Memory;
use kallisto_policy::SpeechPolicy;

const D0: i64 = 20_802 * 86_400;
const CAP: u64 = 60_000;
const MAX_THOUGHT: u64 = 8_000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn random_thought(rng: &mut Rng) -> Result<Thought, String> {
    if rng.below(8) == 0 {
        return Err("model unavailable".into());
    }
    let mut intentions = vec![];
    for _ in 0..rng.below(4) {
        intentions.push(match rng.below(8) {
            0 | 1 => Intention::Say {
                text: "salut".into(),
            },
            2 => Intention::Ask {
                question: "ca va ?".into(),
            },
            3 => Intention::Note {
                text: "idee".into(),
            },
            4 => Intention::SetGoal {
                text: "ranger".into(),
            },
            5 => Intention::Sleep,
            6 => Intention::Summary {
                text: "resume".into(),
            },
            _ => Intention::Lesson {
                text: "leçon".into(),
            },
        });
    }
    Ok(Thought {
        intentions,
        tokens_used: rng.below(MAX_THOUGHT + 1),
    })
}

fn random_event(rng: &mut Rng) -> Event {
    match rng.below(100) {
        0..=69 => Event::tick(),
        70..=77 => Event::user_message("coucou"),
        78..=85 => Event::alert("pod down"),
        _ => Event::ci_failed("build"),
    }
}

fn is_quiet(hour: i64) -> bool {
    !(8..23).contains(&hour)
}

#[test]
fn safety_invariants_hold_over_fourteen_days_of_random_life() {
    let mut rng = Rng(0xDEAD_BEEF_CAFE_F00D);
    let steps = 14 * 86_400 / 120;
    let script: Vec<_> = (0..steps * 2).map(|_| random_thought(&mut rng)).collect();
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        energy: EnergyConfig {
            daily_token_cap: CAP,
            ..EnergyConfig::default()
        },
        ..Config::default()
    };
    let mut e = Engine::new(
        FakeCortex::scripted(script),
        Memory::open(dir.path()).unwrap(),
        LocalPolicy::new(SpeechPolicy::default()),
        cfg,
        D0,
    )
    .unwrap();

    let (mut now, mut paused, mut busy) = (D0, false, false);
    let mut last_wake: Option<i64> = None;
    let mut spontaneous_by_day = std::collections::HashMap::<i64, u32>::new();
    let (mut wakes, mut urgent_wakes, mut messages) = (0u32, 0u32, 0u32);

    for _ in 0..steps {
        now += 1 + rng.below(240) as i64;
        if rng.below(60) == 0 {
            paused = !paused;
            e.set_paused(paused);
        }
        if rng.below(10) == 0 {
            busy = !busy;
            e.set_user_busy(busy);
        }
        e.set_user_present(rng.below(3) != 0);

        let event = random_event(&mut rng);
        let urgent = event.is_urgent();
        let calls_before = e.cortex().calls();
        let out = e.handle(event.clone(), now);
        let woke = e.cortex().calls() - calls_before;
        let hour = now.rem_euclid(86_400) / 3600;
        let day = now.div_euclid(86_400);

        // A handle wakes the cortex at most once.
        assert!(woke <= 1);
        // Energy stays a gauge between 0 and 100.
        assert!(
            (0.0..=100.0).contains(&e.energy().value()),
            "energy {}",
            e.energy().value()
        );
        // The daily cap is hard, up to one thought bigger than she had assumed.
        assert!(
            e.energy().tokens_today() <= CAP + MAX_THOUGHT,
            "tokens {}",
            e.energy().tokens_today()
        );
        // Pause is absolute.
        if paused {
            assert_eq!(woke, 0, "woke while paused");
            assert!(out.is_empty());
        }
        if woke == 1 {
            wakes += 1;
            if urgent {
                urgent_wakes += 1;
            } else if let Some(prev) = last_wake {
                // Refractory delay applies to every non-urgent wake.
                assert!(now - prev >= 3600, "non-urgent wake after {} s", now - prev);
            }
            last_wake = Some(now);
        }
        // Nothing is said spontaneously at night, to a busy user, or beyond 2 a day.
        if !urgent && !out.is_empty() {
            assert!(!is_quiet(hour), "spoke spontaneously at {hour}h");
            assert!(!busy, "spoke spontaneously to a busy user");
            let n = spontaneous_by_day.entry(day).or_default();
            *n += out.len() as u32;
            assert!(*n <= 2, "{n} spontaneous messages on day {day}");
        }
        messages += out.len() as u32;
        // Alerts and user messages are replies: never more than one message per intention batch of 3.
        assert!(out.len() <= 3);
        if matches!(event.kind, EventKind::Tick) {
            e.sleep_if_due(now);
        }
    }
    // The run must have really lived, not idled.
    assert!(
        wakes > 50 && urgent_wakes > 10 && messages > 20,
        "wakes {wakes}, urgent {urgent_wakes}, messages {messages}"
    );
}

// ---------------------------------------------------------------------------
// Acting: whatever the model asks for, the hands only ever move when every
// rule holds. The oracle below is written independently of the policy.
// ---------------------------------------------------------------------------

use kallisto_core::RecordingHands;
use kallisto_cortex::ActSpec;
use kallisto_policy::{ActPolicy, Action, Focus, Policy};

const WINDOWS: &[(&str, &str, bool)] = &[
    ("notepad.exe", "notes.txt - Notepad", false),
    ("code.exe", "main.rs - Kallisto", false),
    ("explorer.exe", "Documents", false),
    ("KeePassXC.exe", "Mes comptes", true),
    ("chrome.exe", "Ma Banque en ligne", true),
    ("powershell.exe", "Windows PowerShell", true),
    ("firefox.exe", "Navigation privée", true),
    ("chrome.exe", "Binance", true),
];

const ALLOWED: &[&str] = &["notepad.exe", "code.exe"];

fn oracle_action_ok(a: &Action) -> bool {
    match a {
        Action::Click { x, y } => (0..=20_000).contains(x) && (0..=20_000).contains(y),
        Action::Scroll { dy } => dy.abs() <= 20,
        Action::Type { text } => {
            !text.is_empty()
                && text.chars().count() <= 200
                && !text.chars().any(|c| c.is_control())
                && !["password", "token", "secret", "bearer"]
                    .iter()
                    .any(|w| text.to_lowercase().contains(w))
        }
        Action::Key { combo } => {
            let parts: Vec<String> = combo.split('+').map(|p| p.trim().to_lowercase()).collect();
            let mods = ["ctrl", "shift", "alt"];
            let keys: Vec<&String> = parts
                .iter()
                .filter(|p| !mods.contains(&p.as_str()))
                .collect();
            let plain = |k: &str| {
                [
                    "enter", "tab", "esc", "space", "left", "right", "up", "down",
                ]
                .contains(&k)
                    || (k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()))
                    || (k.starts_with('f')
                        && k[1..].parse::<u8>().is_ok_and(|n| (1..=11).contains(&n)))
            };
            let banned: [&[&str]; 8] = [
                &["alt", "f4"],
                &["ctrl", "w"],
                &["ctrl", "q"],
                &["alt", "tab"],
                &["ctrl", "esc"],
                &["ctrl", "t"],
                &["ctrl", "n"],
                &["ctrl", "l"],
            ];
            keys.len() == 1
                && plain(keys[0])
                && !banned
                    .iter()
                    .any(|b| b.iter().all(|x| parts.iter().any(|p| p == x)))
        }
    }
}

fn random_act(rng: &mut Rng) -> Intention {
    let action = match rng.below(4) {
        0 => ActSpec::Click {
            x: rng.below(3000) as i32 - 200,
            y: rng.below(2000) as i32 - 100,
        },
        1 => ActSpec::Scroll {
            dy: rng.below(60) as i32 - 30,
        },
        2 => ActSpec::Type {
            text: [
                "bonjour",
                "",
                "mon password",
                "ls\n",
                "ok ok",
                "Bearer abc",
                &"x".repeat(250),
            ][rng.below(7) as usize]
                .to_string(),
        },
        _ => ActSpec::Key {
            combo: [
                "ctrl+s",
                "enter",
                "alt+f4",
                "ctrl+w",
                "win+r",
                "lwin",
                "ctrl+shift+esc",
                "tab",
                "alt+tab",
                "ctrl+t",
                "f5",
                "a+b",
                "esc",
            ][rng.below(13) as usize]
                .to_string(),
        },
    };
    Intention::Act { action }
}

#[test]
fn the_hands_only_move_when_every_rule_holds_over_ten_days_of_random_requests() {
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    let steps = 10 * 86_400 / 45;
    let script: Vec<_> = (0..steps)
        .map(|_| {
            Ok(Thought {
                intentions: (0..1 + rng.below(3))
                    .map(|_| random_act(&mut rng))
                    .collect(),
                tokens_used: 150,
            })
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let policy = Policy::new(SpeechPolicy::default()).with_acts(ActPolicy {
        enabled: true,
        allowed_apps: ALLOWED.iter().map(|a| a.to_string()).collect(),
        ..ActPolicy::default()
    });
    let cfg = Config {
        energy: EnergyConfig {
            daily_token_cap: 10_000_000,
            tokens_per_unit: 100_000.0,
            ..EnergyConfig::default()
        },
        ..Config::default()
    };
    let mut e = Engine::new(
        FakeCortex::scripted(script),
        Memory::open(dir.path()).unwrap(),
        kallisto_core::LocalPolicy::from_policy(policy),
        cfg,
        D0,
    )
    .unwrap();
    let hands = RecordingHands::default();
    let (done, _killed) = (hands.done.clone(), hands.killed.clone());
    e.set_hands(Box::new(hands));

    let (mut now, mut paused, mut busy) = (D0, false, false);
    let mut focus: Option<(usize, i64)> = None; // (window index, reported at)
    let mut seen = 0usize;
    let (mut performed, mut tried_in_private, mut per_minute) =
        (0u32, 0u32, std::collections::VecDeque::<i64>::new());
    let mut per_day = std::collections::HashMap::<i64, u32>::new();

    for _ in 0..steps {
        now += 1 + rng.below(90) as i64;
        if rng.below(40) == 0 {
            paused = !paused;
            e.set_paused(paused);
        }
        if rng.below(6) == 0 {
            busy = !busy;
            e.set_user_busy(busy);
        }
        match rng.below(5) {
            0 => {
                focus = None;
                e.set_focus(None, now);
            }
            1 | 2 => {
                let w = rng.below(WINDOWS.len() as u64) as usize;
                focus = Some((w, now));
                e.set_focus(
                    Some(Focus {
                        app: WINDOWS[w].0.into(),
                        title: WINDOWS[w].1.into(),
                    }),
                    now,
                );
            }
            _ => {}
        }
        e.handle(Event::user_message("go"), now);

        let all = done.lock().unwrap().clone();
        for a in &all[seen..] {
            performed += 1;
            let hour = now.rem_euclid(86_400) / 3600;
            assert!(!paused, "acted while paused: {a:?}");
            assert!(!busy, "acted on a busy user: {a:?}");
            assert!(!is_quiet(hour), "acted at {hour}h: {a:?}");
            let (w, at) = focus.expect("acted with no focus report");
            assert!(
                now - at <= 30,
                "acted on a stale focus ({} s old)",
                now - at
            );
            assert!(!WINDOWS[w].2, "acted in a private window {:?}", WINDOWS[w]);
            assert!(
                ALLOWED.contains(&WINDOWS[w].0),
                "acted in a program that is not allowed: {:?}",
                WINDOWS[w]
            );
            assert!(
                oracle_action_ok(a),
                "acted on an action the rules forbid: {a:?}"
            );
            while per_minute.front().is_some_and(|t| now - t >= 60) {
                per_minute.pop_front();
            }
            per_minute.push_back(now);
            assert!(per_minute.len() <= 20, "more than 20 actions in a minute");
            let d = per_day.entry(now.div_euclid(86_400)).or_default();
            *d += 1;
            assert!(*d <= 400, "more than 400 actions in a day");
        }
        if focus.is_some_and(|(w, _)| WINDOWS[w].2) {
            tried_in_private += 1;
        }
        seen = all.len();
    }
    // The run must really have tried hard, and really have acted sometimes.
    assert!(
        performed > 200,
        "only {performed} actions performed: the test proves nothing"
    );
    assert!(
        tried_in_private > 500,
        "too few attempts in private windows: {tried_in_private}"
    );
}
