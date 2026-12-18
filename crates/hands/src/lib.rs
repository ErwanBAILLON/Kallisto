//! The hands: the only code that presses keys. It trusts nobody, not even
//! the brain: before every action it checks the kill file, asks the desktop
//! which window *really* has the focus, and runs the compiled red zones again.

use kallisto_policy::{ActDeny, ActPolicy, ActState, Action, Focus};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub mod keys;
#[cfg(windows)]
pub mod windows;

/// Whatever can look at the focused window and press keys.
pub trait Desktop: Send + Sync {
    fn focus(&self) -> Option<Focus>;
    /// `cancelled` turns true when the kill switch is thrown: long actions
    /// (typing) must poll it between steps and stop.
    fn perform(&self, action: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String>;
    /// The program that owns the window under the point (x, y), if any.
    /// Used to make sure a click lands in the window that was checked.
    fn app_at(&self, x: i32, y: i32) -> Option<String>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum HandsError {
    /// The kill switch (flag or file) is on.
    Killed,
    /// The red zones refused, against the real focused window.
    Refused(ActDeny),
    Failed(String),
}

impl std::fmt::Display for HandsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HandsError::Killed => write!(f, "killed"),
            HandsError::Refused(d) => write!(f, "refused: {d:?}"),
            HandsError::Failed(e) => write!(f, "failed: {e}"),
        }
    }
}

pub struct Hands<D: Desktop> {
    desktop: D,
    cfg: ActPolicy,
    state: Mutex<ActState>,
    killed: AtomicBool,
    kill_file: PathBuf,
    /// Held while a physical action runs, never by the kill switch.
    exec: Mutex<()>,
}

impl<D: Desktop> Hands<D> {
    /// `kill_file`: if this file exists, nothing is ever done. The user can
    /// create it by hand to stop her instantly, whatever else is broken.
    pub fn new(desktop: D, cfg: ActPolicy, kill_file: PathBuf) -> Self {
        Self {
            desktop,
            cfg,
            state: Mutex::new(ActState::default()),
            killed: AtomicBool::new(false),
            kill_file,
            exec: Mutex::new(()),
        }
    }

    pub fn set_killed(&self, killed: bool) {
        self.killed.store(killed, Ordering::SeqCst);
    }

    pub fn is_killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst) || self.kill_file.exists()
    }

    /// `at` is local epoch seconds. The caller (the brain) has already asked
    /// the policy service; this is the second, independent check.
    pub fn act(&self, action: &Action, at: i64) -> Result<(), HandsError> {
        if self.is_killed() {
            return Err(HandsError::Killed);
        }
        // One physical action at a time, and the checks happen *after* taking
        // the turn, so the window judged is the one the action will hit.
        let _one_at_a_time = self.exec.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_killed() {
            return Err(HandsError::Killed);
        }
        let focus = self.desktop.focus();
        self.state
            .lock()
            .unwrap()
            .check(&self.cfg, action, focus.as_ref(), at, false)
            .map_err(HandsError::Refused)?;
        let checked = focus.expect("a focus is required by the check above");
        if let Action::Click { x, y } = action {
            // The click must land in the program that was checked.
            let target = self.desktop.app_at(*x, *y);
            let inside = target
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case(&checked.app));
            if !inside {
                return Err(HandsError::Refused(ActDeny::ClickOutside));
            }
        }
        // While it runs, the action is cancelled the moment she is killed or the
        // user moves to another program (or the same one turns private).
        let still_ok = || {
            if self.is_killed() {
                return false;
            }
            match self.desktop.focus() {
                Some(now) => {
                    now.app.eq_ignore_ascii_case(&checked.app) && !self.cfg.blacklist.hits(&now)
                }
                None => false,
            }
        };
        let res = self
            .desktop
            .perform(action, &|| !still_ok())
            .map_err(HandsError::Failed);
        if res.is_ok() && self.is_killed() {
            return Err(HandsError::Killed);
        }
        res
    }
}

/// A desktop that does nothing and records everything: the default until
/// the user explicitly asks for live hands, and the test double.
pub struct DryRun {
    pub focus: Mutex<Option<Focus>>,
    pub done: Mutex<Vec<Action>>,
    /// Which program a click lands in. `None` (default) means "the focused one".
    pub click_lands_in: Mutex<Option<Option<String>>>,
}

impl DryRun {
    pub fn new(focus: Option<Focus>) -> Self {
        Self {
            focus: Mutex::new(focus),
            done: Mutex::new(vec![]),
            click_lands_in: Mutex::new(None),
        }
    }
}

impl Desktop for DryRun {
    fn app_at(&self, _x: i32, _y: i32) -> Option<String> {
        match self.click_lands_in.lock().unwrap().clone() {
            Some(over) => over,
            None => self.focus().map(|f| f.app),
        }
    }
    fn focus(&self) -> Option<Focus> {
        self.focus.lock().unwrap().clone()
    }
    fn perform(&self, action: &Action, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        eprintln!("kallisto-hands (dry run): {}", action.describe());
        self.done.lock().unwrap().push(action.clone());
        Ok(())
    }
}

impl<T: Desktop + Sync> Desktop for std::sync::Arc<T> {
    fn app_at(&self, x: i32, y: i32) -> Option<String> {
        (**self).app_at(x, y)
    }
    fn focus(&self) -> Option<Focus> {
        (**self).focus()
    }
    fn perform(&self, action: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        (**self).perform(action, cancelled)
    }
}
