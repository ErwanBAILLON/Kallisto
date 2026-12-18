//! Ports: what the engine needs from the outside. Each one has an in-process
//! implementation (tests, simulations) and an HTTP client (the services).

use kallisto_memory::{Memory, Usage};
use kallisto_policy::{Action, Context, Policy, Request, SpeechPolicy, Verdict};
use std::io;
use std::sync::Mutex;

pub trait MemoryPort {
    fn append_journal(&self, day: &str, time: &str, line: &str) -> io::Result<()>;
    fn journal_tail(&self, day: &str, max_lines: usize) -> io::Result<Vec<String>>;
    fn read_self(&self) -> io::Result<String>;
    fn read_user(&self) -> io::Result<String>;
    fn append_lesson(&self, day: &str, text: &str) -> io::Result<()>;
    fn write_summary(&self, day: &str, text: &str) -> io::Result<()>;
    fn write_proposal(&self, day: &str, diff: &str) -> io::Result<()>;
    fn bump_restarts(&self) -> io::Result<u64>;
    fn size_bytes(&self) -> io::Result<u64>;
    fn compact(&self, today: &str, keep_days: i64) -> io::Result<usize>;
    fn read_usage(&self) -> io::Result<Option<Usage>>;
    fn write_usage(&self, usage: &Usage) -> io::Result<()>;
}

impl MemoryPort for Memory {
    fn append_journal(&self, day: &str, time: &str, line: &str) -> io::Result<()> {
        Memory::append_journal(self, day, time, line)
    }
    fn journal_tail(&self, day: &str, max_lines: usize) -> io::Result<Vec<String>> {
        Memory::journal_tail(self, day, max_lines)
    }
    fn read_self(&self) -> io::Result<String> {
        Memory::read_self(self)
    }
    fn read_user(&self) -> io::Result<String> {
        Memory::read_user(self)
    }
    fn append_lesson(&self, day: &str, text: &str) -> io::Result<()> {
        Memory::append_lesson(self, day, text)
    }
    fn write_summary(&self, day: &str, text: &str) -> io::Result<()> {
        Memory::write_summary(self, day, text)
    }
    fn write_proposal(&self, day: &str, diff: &str) -> io::Result<()> {
        Memory::write_proposal(self, day, diff).map(|_| ())
    }
    fn bump_restarts(&self) -> io::Result<u64> {
        Memory::bump_restarts(self)
    }
    fn size_bytes(&self) -> io::Result<u64> {
        Memory::size_bytes(self)
    }
    fn compact(&self, today: &str, keep_days: i64) -> io::Result<usize> {
        Memory::compact(self, today, keep_days)
    }
    fn read_usage(&self) -> io::Result<Option<Usage>> {
        Memory::read_usage(self)
    }
    fn write_usage(&self, usage: &Usage) -> io::Result<()> {
        Memory::write_usage(self, usage)
    }
}

/// The only gate between an intention and the world. Implementations must
/// fail closed: if they cannot decide, they deny.
pub trait PolicyPort {
    fn check(&self, req: &Request, ctx: &Context) -> Verdict;
}

pub struct LocalPolicy(Mutex<Policy>);

impl LocalPolicy {
    pub fn new(cfg: SpeechPolicy) -> Self {
        Self(Mutex::new(Policy::new(cfg)))
    }
}

impl LocalPolicy {
    pub fn from_policy(policy: Policy) -> Self {
        Self(Mutex::new(policy))
    }
}

impl PolicyPort for LocalPolicy {
    fn check(&self, req: &Request, ctx: &Context) -> Verdict {
        self.0.lock().unwrap().check(req, ctx)
    }
}

/// The hands: whatever really presses keys. Its own process re-checks the
/// red zones against the *real* focused window, so a refusal can come from
/// either side.
pub trait HandsPort {
    fn perform(&self, action: &Action) -> Result<(), String>;
    /// Cut (or restore) the hands. Called whenever she is paused or resumed.
    fn kill(&self, killed: bool);
}

/// In-process hands for tests: records what it was asked to do.
#[derive(Default)]
pub struct RecordingHands {
    pub done: std::sync::Arc<Mutex<Vec<Action>>>,
    pub killed: std::sync::Arc<Mutex<Vec<bool>>>,
    pub fail: bool,
}

impl HandsPort for RecordingHands {
    fn perform(&self, action: &Action) -> Result<(), String> {
        if self.fail {
            return Err("hands unavailable".into());
        }
        self.done.lock().unwrap().push(action.clone());
        Ok(())
    }
    fn kill(&self, killed: bool) {
        self.killed.lock().unwrap().push(killed);
    }
}
