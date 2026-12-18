use kallisto_hands::{DryRun, Hands, HandsError};
use kallisto_policy::{ActDeny, ActPolicy, Action, Focus};
use std::sync::Arc;

const NOON: i64 = 20_802 * 86_400 + 12 * 3600;

fn focus(app: &str, title: &str) -> Option<Focus> {
    Some(Focus {
        app: app.into(),
        title: title.into(),
    })
}
fn rig(f: Option<Focus>, enabled: bool) -> (tempfile::TempDir, Arc<DryRun>, Hands<Arc<DryRun>>) {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(DryRun::new(f));
    let hands = Hands::new(
        desk.clone(),
        ActPolicy {
            enabled,
            ..ActPolicy::default()
        },
        dir.path().join("KILL"),
    );
    (dir, desk, hands)
}
fn typ(t: &str) -> Action {
    Action::Type { text: t.into() }
}

#[test]
fn it_acts_in_a_harmless_window() {
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), true);
    h.act(&typ("salut"), NOON).unwrap();
    assert_eq!(desk.done.lock().unwrap().len(), 1);
}

#[test]
fn it_checks_the_real_focus_not_the_one_the_brain_believed() {
    // The brain thought it was in Notepad; the user has since switched to the bank.
    let (_d, desk, h) = rig(focus("chrome.exe", "Ma Banque - Virement"), true);
    assert_eq!(
        h.act(&typ("1000"), NOON),
        Err(HandsError::Refused(ActDeny::Blacklisted))
    );
    assert!(desk.done.lock().unwrap().is_empty());
    // And with no focus at all it does not act blind.
    *desk.focus.lock().unwrap() = None;
    assert_eq!(
        h.act(&typ("x"), NOON),
        Err(HandsError::Refused(ActDeny::NoFocus))
    );
}

#[test]
fn it_is_off_unless_the_user_turned_it_on() {
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), false);
    assert_eq!(
        h.act(&typ("x"), NOON),
        Err(HandsError::Refused(ActDeny::Disabled))
    );
    assert!(desk.done.lock().unwrap().is_empty());
}

#[test]
fn the_kill_flag_stops_everything_and_can_be_lifted() {
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), true);
    h.set_killed(true);
    assert_eq!(h.act(&typ("x"), NOON), Err(HandsError::Killed));
    h.set_killed(false);
    assert!(h.act(&typ("x"), NOON).is_ok());
    assert_eq!(desk.done.lock().unwrap().len(), 1);
}

#[test]
fn the_kill_file_works_even_if_nothing_else_does() {
    let (dir, desk, h) = rig(focus("notepad.exe", "n"), true);
    std::fs::write(dir.path().join("KILL"), "").unwrap();
    assert_eq!(h.act(&typ("x"), NOON), Err(HandsError::Killed));
    std::fs::remove_file(dir.path().join("KILL")).unwrap();
    assert!(h.act(&typ("x"), NOON).is_ok());
    assert_eq!(desk.done.lock().unwrap().len(), 1);
}

#[test]
fn it_enforces_its_own_rate_limit_whatever_the_caller_says() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(DryRun::new(focus("notepad.exe", "n")));
    let cfg = ActPolicy {
        enabled: true,
        max_per_minute: 2,
        ..ActPolicy::default()
    };
    let h = Hands::new(desk.clone(), cfg, dir.path().join("KILL"));
    assert!(h.act(&Action::Scroll { dy: 1 }, NOON).is_ok());
    assert!(h.act(&Action::Scroll { dy: 1 }, NOON + 1).is_ok());
    assert_eq!(
        h.act(&Action::Scroll { dy: 1 }, NOON + 2),
        Err(HandsError::Refused(ActDeny::RateLimit))
    );
    assert_eq!(desk.done.lock().unwrap().len(), 2);
}

#[test]
fn dangerous_chords_never_reach_the_desktop() {
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), true);
    for c in ["alt+f4", "win+r", "ctrl+alt+del"] {
        assert_eq!(
            h.act(&Action::Key { combo: c.into() }, NOON),
            Err(HandsError::Refused(ActDeny::UnsafeAction))
        );
    }
    assert!(desk.done.lock().unwrap().is_empty());
}

#[test]
fn chords_parse_to_virtual_keys_and_nonsense_does_not() {
    use kallisto_hands::keys::{parse_chord, VK_CONTROL, VK_MENU, VK_SHIFT};
    assert_eq!(parse_chord("ctrl+s"), Some((vec![VK_CONTROL], b'S' as u16)));
    assert_eq!(
        parse_chord("Ctrl + Shift + a"),
        Some((vec![VK_CONTROL, VK_SHIFT], b'A' as u16))
    );
    assert_eq!(parse_chord("alt+left"), Some((vec![VK_MENU], 0x25)));
    assert_eq!(parse_chord("f5"), Some((vec![], 0x74)));
    assert_eq!(parse_chord("enter"), Some((vec![], 0x0D)));
    for bad in ["", "ctrl+", "a+b", "win+r", "ctrl+f99", "ctrl+é", "format"] {
        assert_eq!(parse_chord(bad), None, "{bad:?}");
    }
}

use kallisto_hands::Desktop;
use std::sync::atomic::{AtomicU32, Ordering};

/// A desktop whose focus changes while an action is running.
struct Shifty {
    polls: AtomicU32,
    switch_after: u32,
    steps_done: AtomicU32,
    to: (&'static str, &'static str),
}
impl Desktop for Shifty {
    fn focus(&self) -> Option<Focus> {
        let n = self.polls.fetch_add(1, Ordering::SeqCst);
        if n < self.switch_after {
            focus("notepad.exe", "n")
        } else {
            focus(self.to.0, self.to.1)
        }
    }
    fn focus_token(&self) -> u64 {
        1
    }
    fn point_in_window(&self, _token: u64, _x: i32, _y: i32) -> bool {
        true
    }
    fn perform(&self, _a: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        for _ in 0..50 {
            if cancelled() {
                return Err("cancelled".into());
            }
            self.steps_done.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

fn shifty(
    to: (&'static str, &'static str),
) -> (tempfile::TempDir, Arc<Shifty>, Hands<Arc<Shifty>>) {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(Shifty {
        polls: AtomicU32::new(0),
        switch_after: 5,
        steps_done: AtomicU32::new(0),
        to,
    });
    let h = Hands::new(
        desk.clone(),
        ActPolicy {
            enabled: true,
            ..ActPolicy::default()
        },
        dir.path().join("KILL"),
    );
    (dir, desk, h)
}

#[test]
fn an_action_stops_when_the_user_switches_to_another_program_mid_way() {
    let (_d, desk, h) = shifty(("chrome.exe", "Wikipedia"));
    assert!(matches!(
        h.act(&typ("long text"), NOON),
        Err(HandsError::Failed(_))
    ));
    assert!(desk.steps_done.load(Ordering::SeqCst) < 10, "stopped early");
}

#[test]
fn an_action_stops_when_the_same_program_turns_private() {
    let (_d, desk, h) = shifty(("notepad.exe", "Mot de passe - Notepad"));
    assert!(h.act(&typ("long text"), NOON).is_err());
    assert!(desk.steps_done.load(Ordering::SeqCst) < 10);
}

#[test]
fn a_title_that_merely_changes_does_not_interrupt_typing() {
    // Notepad prefixes the title with * after the first keystroke.
    let (_d, desk, h) = shifty(("notepad.exe", "*notes.txt - Notepad"));
    assert!(h.act(&typ("long text"), NOON).is_ok());
    assert_eq!(desk.steps_done.load(Ordering::SeqCst), 50);
}

#[test]
fn clicks_must_land_in_the_window_that_was_checked() {
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), true);
    let click = Action::Click { x: 50, y: 60 };
    assert!(h.act(&click, NOON).is_ok());
    // Another window (even one of the same program, or the bank's) lies under the point.
    *desk.click_outside.lock().unwrap() = true;
    assert_eq!(
        h.act(&click, NOON + 1),
        Err(HandsError::Refused(ActDeny::ClickOutside))
    );
    assert_eq!(desk.done.lock().unwrap().len(), 1);
    // Typing is unaffected by where the mouse is.
    assert!(h.act(&typ("x"), NOON + 2).is_ok());
}

#[test]
fn only_one_physical_action_runs_at_a_time_and_each_is_checked_on_its_own_turn() {
    // Two threads: the second must see the focus as it is when its own turn comes.
    let (_d, desk, h) = rig(focus("notepad.exe", "n"), true);
    let h = Arc::new(h);
    let a = {
        let h = h.clone();
        std::thread::spawn(move || h.act(&typ("a"), NOON))
    };
    let b = {
        let h = h.clone();
        std::thread::spawn(move || h.act(&typ("b"), NOON))
    };
    a.join().unwrap().unwrap();
    b.join().unwrap().unwrap();
    assert_eq!(desk.done.lock().unwrap().len(), 2);
}

/// The foreground flips between two reads: the hands must refuse rather than
/// act on a window they did not consistently see.
struct Flicker {
    n: AtomicU32,
}
impl Desktop for Flicker {
    fn focus_token(&self) -> u64 {
        1 + u64::from(self.n.fetch_add(1, Ordering::SeqCst)) // a new window each time
    }
    fn focus(&self) -> Option<Focus> {
        focus("notepad.exe", "n")
    }
    fn point_in_window(&self, _t: u64, _x: i32, _y: i32) -> bool {
        true
    }
    fn perform(&self, _a: &Action, _c: &dyn Fn() -> bool) -> Result<(), String> {
        panic!("must never be reached");
    }
}

#[test]
fn a_foreground_that_moves_while_being_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let h = Hands::new(
        Flicker {
            n: AtomicU32::new(0),
        },
        ActPolicy {
            enabled: true,
            ..ActPolicy::default()
        },
        dir.path().join("KILL"),
    );
    assert_eq!(
        h.act(&typ("x"), NOON),
        Err(HandsError::Refused(ActDeny::NoFocus))
    );
}

/// The foreground becomes another window of the *same* program during the action.
struct SwapWindow {
    polls: AtomicU32,
    steps: AtomicU32,
}
impl Desktop for SwapWindow {
    fn focus_token(&self) -> u64 {
        if self.polls.fetch_add(1, Ordering::SeqCst) < 6 {
            7
        } else {
            8
        }
    }
    fn focus(&self) -> Option<Focus> {
        focus("notepad.exe", "n")
    }
    fn point_in_window(&self, _t: u64, _x: i32, _y: i32) -> bool {
        true
    }
    fn perform(&self, _a: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        for _ in 0..40 {
            if cancelled() {
                return Err("cancelled".into());
            }
            self.steps.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[test]
fn another_window_of_the_same_program_also_interrupts_an_action() {
    let dir = tempfile::tempdir().unwrap();
    let desk = Arc::new(SwapWindow {
        polls: AtomicU32::new(0),
        steps: AtomicU32::new(0),
    });
    let h = Hands::new(
        desk.clone(),
        ActPolicy {
            enabled: true,
            ..ActPolicy::default()
        },
        dir.path().join("KILL"),
    );
    assert!(matches!(h.act(&typ("x"), NOON), Err(HandsError::Failed(_))));
    assert!(desk.steps.load(Ordering::SeqCst) < 10);
}

fn observing(
    f: Option<Focus>,
) -> (
    tempfile::TempDir,
    Arc<DryRun>,
    Hands<kallisto_hands::Observe<Arc<DryRun>>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let inner = Arc::new(DryRun::new(f));
    let hands = Hands::new(
        kallisto_hands::Observe::new(inner.clone()),
        ActPolicy {
            enabled: true,
            ..ActPolicy::default()
        },
        dir.path().join("KILL"),
    );
    (dir, inner, hands)
}

#[test]
fn observe_reads_the_real_focus_but_sends_nothing() {
    let (_d, inner, h) = observing(focus("notepad.exe", "scratch.txt"));
    assert_eq!(h.act(&typ("bonjour"), NOON), Ok(()));
    // the rules ran against the real focus, and the inner desktop received no input
    assert!(
        inner.done.lock().unwrap().is_empty(),
        "observe must never forward an action"
    );
}

#[test]
fn observe_still_refuses_the_wrong_window() {
    let (_d, inner, h) = observing(focus("chrome.exe", "YouTube"));
    assert_eq!(
        h.act(&typ("bonjour"), NOON),
        Err(HandsError::Refused(ActDeny::AppNotAllowed))
    );
    assert!(inner.done.lock().unwrap().is_empty());
}
