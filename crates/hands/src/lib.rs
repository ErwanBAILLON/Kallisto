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
    /// An opaque id of the top-level window that has the focus (0 = none).
    /// Everything that follows is bound to *this* window, not to "whatever
    /// has the focus at that later instant".
    fn focus_token(&self) -> u64;
    /// True when the point (x, y) is inside the top-level window `token`.
    fn point_in_window(&self, token: u64, x: i32, y: i32) -> bool;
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
        // Name the window first and read it again after: if the foreground moved
        // while we were looking, we looked at nothing consistent.
        let token = self.desktop.focus_token();
        let focus = self.desktop.focus();
        let focus = if token != 0 && self.desktop.focus_token() == token {
            focus
        } else {
            None
        };
        self.state
            .lock()
            .unwrap()
            .check(&self.cfg, action, focus.as_ref(), at, false)
            .map_err(HandsError::Refused)?;
        let checked = focus.expect("a focus is required by the check above");
        if let Action::Click { x, y } = action {
            // The click must land in the window that was checked, not in some
            // other window (of the same or another program) lying under the point.
            if !self.desktop.point_in_window(token, *x, *y) {
                return Err(HandsError::Refused(ActDeny::ClickOutside));
            }
        }
        // While it runs, the action is cancelled the moment she is killed or the
        // user moves to another program (or the same one turns private).
        let still_ok = || {
            if self.is_killed() {
                return false;
            }
            if self.desktop.focus_token() != token {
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
    /// When set, clicks land outside the focused window.
    pub click_outside: Mutex<bool>,
}

impl DryRun {
    pub fn new(focus: Option<Focus>) -> Self {
        Self {
            focus: Mutex::new(focus),
            done: Mutex::new(vec![]),
            click_outside: Mutex::new(false),
        }
    }
}

impl Desktop for DryRun {
    fn focus_token(&self) -> u64 {
        // The dry-run desktop has one window; "none" when no focus is set.
        u64::from(self.focus.lock().unwrap().is_some())
    }
    fn point_in_window(&self, _token: u64, _x: i32, _y: i32) -> bool {
        !*self.click_outside.lock().unwrap()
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

/// Reads the REAL desktop (which window has the focus, where it is) but never
/// sends an input: every action is only logged. This is the honest "dry run" on
/// a real PC, where the rules are exercised against the windows you really have.
pub struct Observe<D: Desktop> {
    inner: D,
    seen: Mutex<Vec<Action>>,
}

impl<D: Desktop> Observe<D> {
    pub fn new(inner: D) -> Self {
        Self {
            inner,
            seen: Mutex::new(Vec::new()),
        }
    }
    /// What would have been done, in order.
    pub fn seen(&self) -> Vec<Action> {
        self.seen.lock().unwrap().clone()
    }
}

impl<D: Desktop> Desktop for Observe<D> {
    fn focus_token(&self) -> u64 {
        self.inner.focus_token()
    }
    fn point_in_window(&self, token: u64, x: i32, y: i32) -> bool {
        self.inner.point_in_window(token, x, y)
    }
    fn focus(&self) -> Option<Focus> {
        self.inner.focus()
    }
    fn perform(&self, action: &Action, _cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        eprintln!(
            "kallisto-hands (observe, nothing sent): {}",
            action.describe()
        );
        self.seen.lock().unwrap().push(action.clone());
        Ok(())
    }
}

impl<T: Desktop + Sync> Desktop for std::sync::Arc<T> {
    fn focus_token(&self) -> u64 {
        (**self).focus_token()
    }
    fn point_in_window(&self, token: u64, x: i32, y: i32) -> bool {
        (**self).point_in_window(token, x, y)
    }
    fn focus(&self) -> Option<Focus> {
        (**self).focus()
    }
    fn perform(&self, action: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        (**self).perform(action, cancelled)
    }
}
