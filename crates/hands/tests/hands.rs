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
