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
            est_tokens: 4000,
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
}

impl Scheduler {
    pub fn new(cfg: SchedulerConfig) -> Self {
        Self {
            cfg,
            last_wake: None,
        }
    }

    pub fn est_tokens(&self) -> u64 {
        self.cfg.est_tokens
    }

    pub fn decide(&self, energy: &Energy, drives: &Drives, event: &Event, now: i64) -> Decision {
        match energy.vitality() {
            Vitality::Asleep => return Decision::Skip(SkipReason::Asleep),
            Vitality::Drowsy if !matches!(event.kind, EventKind::Alert(_)) => {
                return Decision::Skip(SkipReason::Drowsy)
            }
            _ => {}
        }
        if !energy.can_spend(self.cfg.est_tokens) {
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
