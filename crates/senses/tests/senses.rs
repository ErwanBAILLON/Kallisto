use kallisto_senses::*;
use serde_json::json;

fn run(id: u64, conclusion: &str) -> Run {
    Run {
        id,
        conclusion: conclusion.into(),
        title: "build".into(),
    }
}

#[test]
fn parses_a_gitea_runs_answer() {
    let v = json!({"workflow_runs":[{"id":7,"status":"completed","conclusion":"failure","display_title":"fix: x"}]});
    assert_eq!(
        parse_latest_run(&v),
        Some(Run {
            id: 7,
            conclusion: "failure".into(),
            title: "fix: x".into()
        })
    );
    assert_eq!(parse_latest_run(&json!({"workflow_runs":[]})), None);
    assert_eq!(parse_latest_run(&json!({})), None);
}

#[test]
fn ci_watch_alerts_once_per_new_failing_run_and_never_at_boot() {
    let mut w = CiWatch::default();
    assert_eq!(w.observe("a/b", &run(1, "failure")), None, "priming");
    assert_eq!(w.observe("a/b", &run(1, "failure")), None, "same run");
    assert_eq!(w.observe("a/b", &run(2, "success")), None);
    assert_eq!(
        w.observe("a/b", &run(3, "failure")),
        Some("a/b: build".into())
    );
    assert_eq!(w.observe("a/b", &run(3, "failure")), None, "already told");
}

fn pods() -> serde_json::Value {
    json!({"items":[
        {"metadata":{"namespace":"database","name":"pg-1"},"status":{"phase":"Running","containerStatuses":[{"state":{"running":{}}}]}},
        {"metadata":{"namespace":"bots","name":"vigie"},"status":{"phase":"Running","containerStatuses":[{"state":{"waiting":{"reason":"CrashLoopBackOff"}}}]}},
        {"metadata":{"namespace":"projects","name":"job"},"status":{"phase":"Succeeded"}},
        {"metadata":{"namespace":"media","name":"x"},"status":{"phase":"Pending"}}
    ]})
}

#[test]
fn finds_unhealthy_pods_with_reasons() {
    assert_eq!(
        parse_unhealthy_pods(&pods()),
        vec!["bots/vigie: CrashLoopBackOff", "media/x: Pending"]
    );
}

#[test]
fn pod_watch_primes_then_reports_only_new_trouble() {
    let mut w = PodWatch::default();
    assert_eq!(
        w.observe(vec!["bots/vigie: CrashLoopBackOff".into()]),
        None,
        "priming"
    );
    assert_eq!(
        w.observe(vec!["bots/vigie: CrashLoopBackOff".into()]),
        None,
        "unchanged"
    );
    let msg = w
        .observe(vec![
            "bots/vigie: CrashLoopBackOff".into(),
            "media/x: Pending".into(),
        ])
        .unwrap();
    assert!(msg.contains("1 pod(s)") && msg.contains("media/x"));
    assert_eq!(w.observe(vec![]), None, "recovery is not an alert");
}

#[test]
fn idle_is_unknown_off_windows() {
    if !cfg!(windows) {
        assert_eq!(idle_secs(), None);
    }
}

#[cfg(windows)]
#[test]
fn idle_time_does_not_panic_on_windows() {
    // On a CI runner there may be no interactive session; either answer is fine,
    // but asking must never crash. The value is printed for the logs.
    let v = idle_secs();
    println!("idle_secs on this machine: {v:?}");
}
