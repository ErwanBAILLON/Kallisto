use kallisto_api::clients::{HttpBrain, HttpHands};
use kallisto_api::handlers::{brain_handler, hands_handler};
use kallisto_api::server::serve;
use kallisto_core::{Config, Engine, HandsPort, LocalPolicy};
use kallisto_cortex::FakeCortex;
use kallisto_hands::{Desktop, DryRun, Hands};
use kallisto_memory::Memory;
use kallisto_policy::{ActPolicy, Action, Focus, Policy, SpeechPolicy};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NOON: i64 = 20_802 * 86_400 + 12 * 3600;

fn focus(app: &str, title: &str) -> Option<Focus> {
    Some(Focus {
        app: app.into(),
        title: title.into(),
    })
}
fn hands_with<D: Desktop + 'static>(d: D, dir: &std::path::Path) -> Hands<D> {
    Hands::new(
        d,
        ActPolicy {
            enabled: true,
            ..ActPolicy::default()
        },
        dir.join("KILL"),
    )
}
fn at_noon() -> Arc<dyn Fn() -> i64 + Send + Sync> {
    Arc::new(|| NOON)
}

#[test]
fn the_hands_service_acts_refuses_and_obeys_the_kill_switch_over_http() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(DryRun::new(focus("notepad.exe", "n")));
    let srv = serve(
        "127.0.0.1:0",
        hands_handler(hands_with(desk.clone(), dir.path()), at_noon()),
    )
    .unwrap();
    let h = HttpHands::new(&srv.url());

    assert!(h
        .perform(&Action::Type {
            text: "salut".into()
        })
        .is_ok());
    assert_eq!(desk.done.lock().unwrap().len(), 1);

    // The user switches to a private window: the hands refuse on their own.
    *desk.focus.lock().unwrap() = focus("KeePassXC.exe", "x");
    let e = h.perform(&Action::Type { text: "x".into() }).unwrap_err();
    assert!(e.contains("403"), "{e}");
    *desk.focus.lock().unwrap() = focus("notepad.exe", "n");

    // Kill switch over HTTP, then lifted.
    h.kill(true);
    let e = h.perform(&Action::Scroll { dy: 1 }).unwrap_err();
    assert!(e.contains("423"), "{e}");
    h.kill(false);
    assert!(h.perform(&Action::Scroll { dy: 1 }).is_ok());
    assert_eq!(desk.done.lock().unwrap().len(), 2);
}

struct Slow {
    steps: AtomicU32,
}
impl Desktop for Slow {
    fn focus_token(&self) -> u64 {
        1
    }
    fn point_in_window(&self, _token: u64, _x: i32, _y: i32) -> bool {
        true
    }
    fn focus(&self) -> Option<Focus> {
        focus("notepad.exe", "n")
    }
    fn perform(&self, _a: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        for _ in 0..200 {
            if cancelled() {
                return Err("cancelled".into());
            }
            self.steps.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
}

#[test]
fn the_kill_switch_interrupts_an_action_in_progress_without_waiting_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(Slow {
        steps: AtomicU32::new(0),
    });
    let srv = serve(
        "127.0.0.1:0",
        hands_handler(hands_with(slow.clone(), dir.path()), at_noon()),
    )
    .unwrap();
    let url = srv.url();
    let typing = std::thread::spawn({
        let url = url.clone();
        move || {
            HttpHands::new(&url).perform(&Action::Type {
                text: "long".into(),
            })
        }
    });
    std::thread::sleep(Duration::from_millis(150));
    let t = Instant::now();
    HttpHands::new(&url).kill(true);
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "kill must not queue behind the action"
    );
    let res = typing.join().unwrap();
    assert!(
        res.is_err(),
        "the interrupted action reports failure: {res:?}"
    );
    assert!(slow.steps.load(Ordering::SeqCst) < 100, "it stopped early");
}

#[test]
fn pausing_the_brain_over_http_cuts_the_hands() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(DryRun::new(focus("notepad.exe", "n")));
    let hands_srv = serve(
        "127.0.0.1:0",
        hands_handler(hands_with(desk.clone(), dir.path()), at_noon()),
    )
    .unwrap();
    let mut engine = Engine::new(
        FakeCortex::scripted(vec![]),
        Memory::open(dir.path().join("mem")).unwrap(),
        LocalPolicy::from_policy(Policy::new(SpeechPolicy::default())),
        Config::default(),
        NOON,
    )
    .unwrap();
    engine.set_hands(Box::new(HttpHands::new(&hands_srv.url())));
    let brain = serve(
        "127.0.0.1:0",
        brain_handler(engine, Arc::new(|_| {}), at_noon()),
    )
    .unwrap();
    let b = HttpBrain::new(&brain.url());
    let direct = HttpHands::new(&hands_srv.url());

    b.set_paused(true).unwrap();
    assert!(direct
        .perform(&Action::Scroll { dy: 1 })
        .unwrap_err()
        .contains("423"));
    b.set_paused(false).unwrap();
    assert!(direct.perform(&Action::Scroll { dy: 1 }).is_ok());
}

#[test]
fn the_brain_learns_the_focus_from_presence_reports() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        FakeCortex::scripted(vec![]),
        Memory::open(dir.path()).unwrap(),
        LocalPolicy::from_policy(Policy::new(SpeechPolicy::default())),
        Config::default(),
        NOON,
    )
    .unwrap();
    let brain = serve(
        "127.0.0.1:0",
        brain_handler(engine, Arc::new(|_| {}), at_noon()),
    )
    .unwrap();
    let b = HttpBrain::new(&brain.url());
    // Both shapes are accepted: with a focus, and without (unknown).
    b.presence_with_focus(true, false, focus("code.exe", "x").as_ref())
        .unwrap();
    b.presence(true, false).unwrap();
}
