//! Each test starts real HTTP servers on free ports and talks to them
//! through the real clients: this is the microservice boundary itself.

use kallisto_api::clients::{HttpBrain, HttpCortex, HttpGateway, HttpMemory, HttpPolicy};
use kallisto_api::handlers::{
    brain_handler, cortex_handler, gateway_handler, memory_handler, policy_handler,
};
use kallisto_api::server::serve;
use kallisto_core::{Config, Engine, MemoryPort, Outgoing, PolicyPort};
use kallisto_cortex::{Cortex, CortexError, FakeCortex, Intention, Thought};
use kallisto_memory::Memory;
use kallisto_policy::{Context, DenyReason, Policy, Request, SpeechPolicy, Verdict};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const D0: i64 = 20_802 * 86_400;
const H: i64 = 3600;

fn say(t: &str) -> Intention {
    Intention::Say { text: t.into() }
}

#[test]
fn memory_service_round_trips_every_operation() {
    let dir = tempfile::tempdir().unwrap();
    let srv = serve(
        "127.0.0.1:0",
        memory_handler(Memory::open(dir.path()).unwrap()),
    )
    .unwrap();
    let m = HttpMemory::new(&srv.url());

    m.append_journal("2026-12-15", "10:00", "bonjour").unwrap();
    m.append_journal("2026-12-15", "10:05", "re").unwrap();
    assert_eq!(m.journal_tail("2026-12-15", 1).unwrap(), vec!["- 10:05 re"]);
    assert!(m.read_self().unwrap().contains("Kallisto"));
    assert!(m.read_user().unwrap().contains("pas bien"));
    m.append_lesson("2026-12-15", "ne pas insister").unwrap();
    m.write_summary("2026-12-15", "calme").unwrap();
    m.write_proposal("2026-12-15", "+ concise").unwrap();
    assert_eq!(m.bump_restarts().unwrap(), 1);
    assert_eq!(m.bump_restarts().unwrap(), 2);
    assert!(m.size_bytes().unwrap() > 0);
    assert_eq!(m.compact("2026-12-17", 30).unwrap(), 0);
    assert!(dir.path().join("summaries/2026-12-15.md").exists());
    assert!(dir.path().join("proposals/2026-12-15.md").exists());
}

#[test]
fn policy_service_decides_and_counts_across_calls() {
    let srv = serve(
        "127.0.0.1:0",
        policy_handler(Policy::new(SpeechPolicy::default())),
    )
    .unwrap();
    let p = HttpPolicy::new(&srv.url());
    let ctx = Context {
        day: 1,
        hour_local: 10,
        user_busy: false,
    };
    let spontaneous = Request::Say { spontaneous: true };
    assert_eq!(p.check(&spontaneous, &ctx), Verdict::Allow);
    assert_eq!(p.check(&spontaneous, &ctx), Verdict::Allow);
    assert_eq!(
        p.check(&spontaneous, &ctx),
        Verdict::Deny(DenyReason::DailyLimit)
    );
    let night = Context {
        hour_local: 3,
        ..ctx
    };
    assert_eq!(
        p.check(&spontaneous, &Context { day: 2, ..night }),
        Verdict::Deny(DenyReason::QuietHours)
    );
}

#[test]
fn policy_client_fails_closed_when_the_service_is_down() {
    // Nothing listens on port 1.
    let p = HttpPolicy::new("http://127.0.0.1:1");
    let ctx = Context {
        day: 1,
        hour_local: 10,
        user_busy: false,
    };
    assert_eq!(
        p.check(&Request::Note, &ctx),
        Verdict::Deny(DenyReason::Unavailable)
    );
    assert_eq!(
        p.check(&Request::Say { spontaneous: false }, &ctx),
        Verdict::Deny(DenyReason::Unavailable)
    );
}

#[test]
fn policy_service_rejects_garbage_with_400() {
    let srv = serve(
        "127.0.0.1:0",
        policy_handler(Policy::new(SpeechPolicy::default())),
    )
    .unwrap();
    let res = ureq::post(&format!("{}/v1/check", srv.url()))
        .set("Content-Type", "application/json")
        .send_string("{\"request\":{\"kind\":\"click\"}}");
    match res {
        Err(ureq::Error::Status(400, _)) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn cortex_service_returns_thoughts_and_maps_errors() {
    let fake = FakeCortex::scripted(vec![
        Ok(Thought {
            intentions: vec![say("salut")],
            tokens_used: 42,
        }),
        Err("quota".into()),
    ]);
    let srv = serve("127.0.0.1:0", cortex_handler(fake)).unwrap();
    let c = HttpCortex::new(&srv.url(), Duration::from_secs(5));
    let t = c.think("carte").unwrap();
    assert_eq!(t.intentions, vec![say("salut")]);
    assert_eq!(t.tokens_used, 42);
    match c.think("carte") {
        Err(CortexError::Api(m)) => assert!(m.contains("quota")),
        other => panic!("{other:?}"),
    }
}

/// Brain + memory + policy + cortex, each behind its own HTTP server.
struct Stack {
    brain_url: String,
    delivered: Arc<Mutex<Vec<Outgoing>>>,
    _dir: tempfile::TempDir,
    _servers: Vec<kallisto_api::server::ServerHandle>,
}

fn stack(cortex: FakeCortex, policy_url: Option<String>) -> Stack {
    let dir = tempfile::tempdir().unwrap();
    let mem_srv = serve(
        "127.0.0.1:0",
        memory_handler(Memory::open(dir.path()).unwrap()),
    )
    .unwrap();
    let pol_srv = serve(
        "127.0.0.1:0",
        policy_handler(Policy::new(SpeechPolicy::default())),
    )
    .unwrap();
    let cor_srv = serve("127.0.0.1:0", cortex_handler(cortex)).unwrap();

    let engine = Engine::new(
        HttpCortex::new(&cor_srv.url(), Duration::from_secs(5)),
        HttpMemory::new(&mem_srv.url()),
        HttpPolicy::new(&policy_url.unwrap_or_else(|| pol_srv.url())),
        Config::default(),
        D0,
    )
    .unwrap();

    let delivered = Arc::new(Mutex::new(vec![]));
    let sink = delivered.clone();
    let now = Arc::new(Mutex::new(D0 + 12 * H));
    let clock = {
        let now = now.clone();
        Arc::new(move || {
            let mut n = now.lock().unwrap();
            *n += 1;
            *n
        })
    };
    let brain = serve(
        "127.0.0.1:0",
        brain_handler(
            engine,
            Arc::new(move |o: &Outgoing| sink.lock().unwrap().push(o.clone())),
            clock,
        ),
    )
    .unwrap();
    Stack {
        brain_url: brain.url(),
        delivered,
        _dir: dir,
        _servers: vec![mem_srv, pol_srv, cor_srv, brain],
    }
}

#[test]
fn a_user_message_travels_through_every_service_and_comes_back() {
    let s = stack(
        FakeCortex::repeating(Thought {
            intentions: vec![say("Je suis la.")],
            tokens_used: 3000,
        }),
        None,
    );
    let brain = HttpBrain::new(&s.brain_url);
    brain.presence(true, false).unwrap();
    brain.event("user_message", "tu es la ?").unwrap();
    assert_eq!(
        *s.delivered.lock().unwrap(),
        vec![Outgoing::Bubble("Je suis la.".into())]
    );
    let status = brain.status().unwrap();
    assert_eq!(status["paused"], false);
    assert_eq!(status["tokens_today"], 3000);
    assert_eq!(status["vitality"], "awake");

    // The journal was written by the memory service during the wake.
    let journal = std::fs::read_dir(s._dir.path().join("journal"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let text = std::fs::read_to_string(journal).unwrap();
    assert!(text.contains("dit: Je suis la."));
}

#[test]
fn pause_over_http_silences_the_brain() {
    let s = stack(
        FakeCortex::repeating(Thought {
            intentions: vec![say("x")],
            tokens_used: 10,
        }),
        None,
    );
    let brain = HttpBrain::new(&s.brain_url);
    brain.set_paused(true).unwrap();
    brain.event("alert", "pod down").unwrap();
    assert!(s.delivered.lock().unwrap().is_empty());
    assert_eq!(brain.status().unwrap()["paused"], true);
    brain.set_paused(false).unwrap();
    brain.event("alert", "pod down").unwrap();
    assert_eq!(s.delivered.lock().unwrap().len(), 1);
}

#[test]
fn a_dead_policy_service_silences_her_instead_of_freeing_her() {
    let s = stack(
        FakeCortex::repeating(Thought {
            intentions: vec![say("x")],
            tokens_used: 10,
        }),
        Some("http://127.0.0.1:1".into()),
    );
    let brain = HttpBrain::new(&s.brain_url);
    brain.event("user_message", "salut").unwrap();
    assert!(s.delivered.lock().unwrap().is_empty());
}

#[test]
fn brain_rejects_unknown_event_kinds() {
    let s = stack(
        FakeCortex::repeating(Thought {
            intentions: vec![],
            tokens_used: 0,
        }),
        None,
    );
    let brain = HttpBrain::new(&s.brain_url);
    assert!(brain.event("click", "x").is_err());
}

#[test]
fn gateway_delivers_to_the_requested_channel_and_reports_failures() {
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(vec![]));
    let sink = seen.clone();
    let send = Arc::new(move |channel: &str, text: &str| {
        if channel == "telegram" && text == "fail" {
            return Err("telegram down".to_string());
        }
        sink.lock()
            .unwrap()
            .push((channel.to_owned(), text.to_owned()));
        Ok(())
    });
    let srv = serve("127.0.0.1:0", gateway_handler(send)).unwrap();
    let g = HttpGateway::new(&srv.url());
    g.deliver("bubble", "coucou").unwrap();
    assert!(g.deliver("telegram", "fail").is_err());
    assert_eq!(
        *seen.lock().unwrap(),
        vec![("bubble".to_string(), "coucou".to_string())]
    );
}

#[test]
fn usage_survives_over_http_and_bad_input_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let srv = serve(
        "127.0.0.1:0",
        memory_handler(Memory::open(dir.path()).unwrap()),
    )
    .unwrap();
    let m = HttpMemory::new(&srv.url());
    assert_eq!(m.read_usage().unwrap(), None);
    let u = kallisto_memory::Usage {
        day: "2026-12-18".into(),
        tokens: 4_683,
        energy: 87.5,
    };
    m.write_usage(&u).unwrap();
    assert_eq!(m.read_usage().unwrap(), Some(u));
    let bad = kallisto_memory::Usage {
        day: "../../x".into(),
        tokens: 1,
        energy: 1.0,
    };
    assert!(m.write_usage(&bad).is_err());
}
