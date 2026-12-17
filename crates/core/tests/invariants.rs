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
