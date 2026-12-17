use kallisto_policy::{Context, DenyReason, Policy, Request, SpeechPolicy, Verdict};

fn ctx(day: i64, hour: u32, busy: bool) -> Context {
    Context {
        day,
        hour_local: hour,
        user_busy: busy,
    }
}

fn say(spontaneous: bool) -> Request {
    Request::Say { spontaneous }
}

#[test]
fn allows_two_spontaneous_messages_then_denies() {
    let mut p = Policy::new(SpeechPolicy::default());
    assert_eq!(p.check(&say(true), &ctx(1, 10, false)), Verdict::Allow);
    assert_eq!(p.check(&say(true), &ctx(1, 11, false)), Verdict::Allow);
    assert_eq!(
        p.check(&say(true), &ctx(1, 12, false)),
        Verdict::Deny(DenyReason::DailyLimit)
    );
}

#[test]
fn limit_resets_on_the_next_day() {
    let mut p = Policy::new(SpeechPolicy::default());
    for h in [10, 11] {
        p.check(&say(true), &ctx(1, h, false));
    }
    assert_eq!(p.check(&say(true), &ctx(2, 10, false)), Verdict::Allow);
}

#[test]
fn quiet_hours_wrap_midnight() {
    let mut p = Policy::new(SpeechPolicy::default());
    for h in [23, 0, 3, 7] {
        assert_eq!(
            p.check(&say(true), &ctx(1, h, false)),
            Verdict::Deny(DenyReason::QuietHours),
            "hour {h}"
        );
    }
    assert_eq!(p.check(&say(true), &ctx(1, 8, false)), Verdict::Allow);
}

#[test]
fn denied_messages_do_not_use_the_daily_budget() {
    let mut p = Policy::new(SpeechPolicy::default());
    p.check(&say(true), &ctx(1, 3, false));
    p.check(&say(true), &ctx(1, 9, true));
    assert_eq!(p.check(&say(true), &ctx(1, 10, false)), Verdict::Allow);
    assert_eq!(p.check(&say(true), &ctx(1, 11, false)), Verdict::Allow);
}

#[test]
fn busy_user_blocks_spontaneous_speech_only() {
    let mut p = Policy::new(SpeechPolicy::default());
    assert_eq!(
        p.check(&say(true), &ctx(1, 10, true)),
        Verdict::Deny(DenyReason::UserBusy)
    );
    assert_eq!(p.check(&say(false), &ctx(1, 10, true)), Verdict::Allow);
}

#[test]
fn replies_and_notes_are_never_limited() {
    let mut p = Policy::new(SpeechPolicy::default());
    for _ in 0..10 {
        assert_eq!(p.check(&say(false), &ctx(1, 3, false)), Verdict::Allow);
        assert_eq!(p.check(&Request::Note, &ctx(1, 3, true)), Verdict::Allow);
    }
}
