//! Thirty simulated days in a blink: a fake cortex, a fast clock, alert
//! storms. The budget and the speech limits must hold every single day.

use kallisto_core::{Config, EnergyConfig, Engine, Event, LocalPolicy, Outgoing};
use kallisto_cortex::{FakeCortex, Intention, Thought};
use kallisto_memory::Memory;
use kallisto_policy::SpeechPolicy;

const D0: i64 = 20_802 * 86_400;
const STEP: i64 = 300; // five minutes

struct Report {
    max_tokens_in_a_day: u64,
    max_spontaneous_in_a_day: u32,
    wakes: u32,
}

fn run(cap: u64) -> Report {
    let dir = tempfile::tempdir().unwrap();
    let mem = Memory::open(dir.path()).unwrap();
    let cortex = FakeCortex::repeating(Thought {
        intentions: vec![
            Intention::Say {
                text: "je pense a toi".into(),
            },
            Intention::Note {
                text: "une idee".into(),
            },
            Intention::Summary {
                text: "resume".into(),
            },
        ],
        tokens_used: 3000,
    });
    let cfg = Config {
        energy: EnergyConfig {
            daily_token_cap: cap,
            ..EnergyConfig::default()
        },
        ..Config::default()
    };
    let mut e = Engine::new(
        cortex,
        mem,
        LocalPolicy::new(SpeechPolicy::default()),
        cfg,
        D0,
    )
    .unwrap();

    let mut report = Report {
        max_tokens_in_a_day: 0,
        max_spontaneous_in_a_day: 0,
        wakes: 0,
    };
    let mut spontaneous_today = 0u32;
    let mut current_day = 0i64;
    for step in 0..(30 * 86_400 / STEP) {
        let now = D0 + step * STEP;
        let day = now.div_euclid(86_400);
        let hour = now.rem_euclid(86_400) / 3600;
        if day != current_day {
            current_day = day;
            spontaneous_today = 0;
        }
        e.set_user_present((9..23).contains(&hour));
        e.set_user_busy(hour == 10);

        // Alert storm: every third day, 14:00-16:00, ten alerts per step.
        let storm = day % 3 == 0 && (14..16).contains(&hour);
        if storm {
            for _ in 0..10 {
                e.handle(Event::alert("pod en CrashLoop"), now);
            }
        }
        // Someone talks to her every six hours.
        if step % (6 * 3600 / STEP) == 0 {
            e.handle(Event::user_message("ca va ?"), now);
        }
        // A CI failure once a day at 11:00.
        if hour == 11 && now.rem_euclid(3600) == 0 {
            let out = e.handle(Event::ci_failed("build"), now);
            spontaneous_today += out
                .iter()
                .filter(|o| matches!(o, Outgoing::Bubble(_) | Outgoing::Telegram(_)))
                .count() as u32;
        }
        let out = e.handle(Event::tick(), now);
        spontaneous_today += out.len() as u32;
        e.sleep_if_due(now);

        report.max_tokens_in_a_day = report.max_tokens_in_a_day.max(e.energy().tokens_today());
        report.max_spontaneous_in_a_day = report.max_spontaneous_in_a_day.max(spontaneous_today);
    }
    report.wakes = e.cortex().calls();
    report
}

#[test]
fn default_budget_and_speech_limits_hold_for_thirty_days() {
    let r = run(EnergyConfig::default().daily_token_cap);
    assert!(
        r.max_tokens_in_a_day <= 150_000,
        "tokens/day {}",
        r.max_tokens_in_a_day
    );
    assert!(
        r.max_spontaneous_in_a_day <= 2,
        "spontaneous/day {}",
        r.max_spontaneous_in_a_day
    );
    assert!(r.wakes > 30, "she should actually live: {} wakes", r.wakes);
}

#[test]
fn a_tight_cap_is_never_exceeded_even_under_alert_storms() {
    let r = run(20_000);
    assert!(
        r.max_tokens_in_a_day <= 20_000,
        "tokens/day {}",
        r.max_tokens_in_a_day
    );
}
