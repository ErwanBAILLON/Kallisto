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
        let focus = self.desktop.focus();
        self.state
            .lock()
            .unwrap()
            .check(&self.cfg, action, focus.as_ref(), at, false)
            .map_err(HandsError::Refused)?;
        // Re-check the switch after the slow part: a kill that arrived while we
        // were deciding still wins.
        if self.is_killed() {
            return Err(HandsError::Killed);
        }
        let _one_at_a_time = self.exec.lock().unwrap_or_else(|e| e.into_inner());
        let res = self
            .desktop
            .perform(action, &|| self.is_killed())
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
}

impl DryRun {
    pub fn new(focus: Option<Focus>) -> Self {
        Self {
            focus: Mutex::new(focus),
            done: Mutex::new(vec![]),
        }
    }
}

impl Desktop for DryRun {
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
    fn focus(&self) -> Option<Focus> {
        (**self).focus()
    }
    fn perform(&self, action: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        (**self).perform(action, cancelled)
    }
}
