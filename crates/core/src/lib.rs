//! Kallisto's core: events, energy, drives, scheduling and the engine that
//! ties them to the cortex, the memory and the policy.
//!
//! All times are "local epoch seconds": the caller adds the UTC offset
//! before passing `now`, so day boundaries and hours are local.

pub mod card;
pub mod drives;
pub mod energy;
pub mod engine;
pub mod event;
pub mod ports;
pub mod scheduler;

pub use drives::{Drive, Drives};
pub use energy::{Energy, EnergyConfig, Vitality};
pub use engine::{Config, Engine, Outgoing};
pub use event::{Event, EventKind};
pub use ports::{HandsPort, LocalPolicy, MemoryPort, PolicyPort, RecordingHands};
pub use scheduler::{Decision, Scheduler, SchedulerConfig, SkipReason};
