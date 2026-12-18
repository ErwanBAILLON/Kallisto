use kallisto_api::clients::{action_from_json, action_to_json, HttpPolicy};
use kallisto_api::handlers::policy_handler;
use kallisto_api::server::serve;
use kallisto_core::PolicyPort;
use kallisto_policy::*;

const NOON: i64 = 20_802 * 86_400 + 12 * 3600;
const CTX: Context = Context {
    day: 20_802,
    hour_local: 12,
    user_busy: false,
};

fn policy(enabled: bool) -> Policy {
    Policy::new(SpeechPolicy::default()).with_acts(ActPolicy {
        enabled,
        ..ActPolicy::default()
    })
}
fn focus(app: &str, title: &str) -> Option<Focus> {
    Some(Focus {
        app: app.into(),
        title: title.into(),
    })
}
fn act(a: Action, f: Option<Focus>) -> Request {
    Request::Act {
        action: a,
        focus: f,
        at: NOON,
    }
}

#[test]
fn every_act_verdict_survives_the_wire_with_its_exact_reason() {
    let srv = serve("127.0.0.1:0", policy_handler(policy(true))).unwrap();
    let p = HttpPolicy::new(&srv.url());
    let ok = focus("notepad.exe", "n");
    let typ = Action::Type {
        text: "salut".into(),
    };
    assert_eq!(p.check(&act(typ.clone(), ok.clone()), &CTX), Verdict::Allow);
    let cases = [
        (act(typ.clone(), None), ActDeny::NoFocus),
        (
            act(typ.clone(), focus("keepassxc.exe", "x")),
            ActDeny::Blacklisted,
        ),
        (
            act(
                Action::Key {
                    combo: "alt+f4".into(),
                },
                ok.clone(),
            ),
            ActDeny::UnsafeAction,
        ),
    ];
    for (req, want) in cases {
        assert_eq!(p.check(&req, &CTX), Verdict::Deny(DenyReason::Act(want)));
    }
    assert_eq!(
        p.check(
            &act(typ.clone(), ok.clone()),
            &Context {
                user_busy: true,
                ..CTX
            }
        ),
        Verdict::Deny(DenyReason::Act(ActDeny::UserBusy))
    );
    let night = Request::Act {
        action: typ,
        focus: ok,
        at: NOON - 10 * 3600,
    };
    assert_eq!(
        p.check(&night, &CTX),
        Verdict::Deny(DenyReason::Act(ActDeny::QuietHours))
    );
}

#[test]
fn a_disabled_policy_service_refuses_acts_and_a_dead_one_does_too() {
    let srv = serve("127.0.0.1:0", policy_handler(policy(false))).unwrap();
    let p = HttpPolicy::new(&srv.url());
    let r = act(Action::Scroll { dy: 1 }, focus("notepad.exe", "n"));
    assert_eq!(
        p.check(&r, &CTX),
        Verdict::Deny(DenyReason::Act(ActDeny::Disabled))
    );
    let dead = HttpPolicy::new("http://127.0.0.1:1");
    assert_eq!(dead.check(&r, &CTX), Verdict::Deny(DenyReason::Unavailable));
}

#[test]
fn actions_round_trip_and_garbage_never_becomes_an_action() {
    for a in [
        Action::Click { x: 1, y: 2 },
        Action::Type {
            text: "é\n".into()
        },
        Action::Key {
            combo: "ctrl+s".into(),
        },
        Action::Scroll { dy: -4 },
    ] {
        assert_eq!(action_from_json(&action_to_json(&a)), Some(a));
    }
    for bad in [
        serde_json::json!({}),
        serde_json::json!({"kind":"click","x":1}),
        serde_json::json!({"kind":"click","x":1e12,"y":2}),
        serde_json::json!({"kind":"format_disk"}),
        serde_json::json!({"kind":"type","text":5}),
    ] {
        assert_eq!(action_from_json(&bad), None, "{bad}");
    }
}
