//! Decides whether an event is worth waking the (expensive) cortex.

use crate::drives::Drives;
use crate::energy::{Energy, Vitality};
use crate::event::{Event, EventKind};

#[derive(Debug, Clone)]
pub struct SchedulerConfig {
    /// Minimum (weighted drive + event salience) to wake on a non-urgent event.
    pub threshold: f64,
    /// Minimum seconds between two non-urgent wakes.
    pub refractory_secs: i64,
    /// Tokens assumed for one wake when checking the budget.
    pub est_tokens: u64,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            threshold: 0.9,
            refractory_secs: 3600,
            est_tokens: 5_500,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    Asleep,
    Drowsy,
    NoBudget,
    Refractory,
    BelowThreshold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Wake,
    Skip(SkipReason),
}

#[derive(Debug)]
pub struct Scheduler {
    cfg: SchedulerConfig,
    last_wake: Option<i64>,
    /// Largest thought seen so far: the budget check never assumes less.
    max_seen: u64,
}

impl Scheduler {
    pub fn new(cfg: SchedulerConfig) -> Self {
        Self {
            cfg,
            last_wake: None,
            max_seen: 0,
        }
    }

    /// Tokens assumed for the next thought: the configured estimate, or the
    /// largest real thought so far if bigger (that learned part is capped at
    /// half the daily cap: one freak answer must not freeze her forever).
    pub fn est_tokens(&self, daily_cap: u64) -> u64 {
        self.cfg
            .est_tokens
            .max(self.max_seen.min((daily_cap / 2).max(1)))
    }

    /// Learn from a real thought, so the cap cannot be overshot twice by the
    /// same kind of answer.
    pub fn observe_tokens(&mut self, tokens: u64) {
        self.max_seen = self.max_seen.max(tokens);
    }

    pub fn decide(&self, energy: &Energy, drives: &Drives, event: &Event, now: i64) -> Decision {
        match energy.vitality() {
            Vitality::Asleep => return Decision::Skip(SkipReason::Asleep),
            Vitality::Drowsy if !matches!(event.kind, EventKind::Alert(_)) => {
                return Decision::Skip(SkipReason::Drowsy)
            }
            _ => {}
        }
        if !energy.can_spend(self.est_tokens(energy.daily_token_cap())) {
            return Decision::Skip(SkipReason::NoBudget);
        }
        if event.is_urgent() {
            return Decision::Wake;
        }
        if let Some(last) = self.last_wake {
            if now - last < self.cfg.refractory_secs {
                return Decision::Skip(SkipReason::Refractory);
            }
        }
        let (_, weighted) = drives.dominant();
        if weighted + event.salience >= self.cfg.threshold {
            Decision::Wake
        } else {
            Decision::Skip(SkipReason::BelowThreshold)
        }
    }

    /// Call on every attempt to think, even a failed one, so a broken
    /// cortex is retried at the refractory pace instead of in a loop.
    pub fn record_wake(&mut self, now: i64) {
        self.last_wake = Some(now);
    }
}
