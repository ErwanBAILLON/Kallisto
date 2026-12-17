//! Compiled red zones. This crate depends on nothing but `std`, so the
//! cortex can never influence how it decides.

/// What the engine wants to do; the policy answers allow or deny.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Speak to the user. `spontaneous` is true when nobody asked.
    Say { spontaneous: bool },
    /// Write a note in the journal.
    Note,
}

/// Facts about the moment of the request, supplied by the engine.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    /// Days since the epoch, in local time.
    pub day: i64,
    /// Hour of the day, 0 to 23, local time.
    pub hour_local: u32,
    /// True when the user is actively typing or in a focused session.
    pub user_busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    QuietHours,
    UserBusy,
    DailyLimit,
    /// The policy could not be reached: everything is denied (fail closed).
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(DenyReason),
}

#[derive(Debug, Clone)]
pub struct SpeechPolicy {
    pub max_spontaneous_per_day: u32,
    /// Quiet window start (inclusive) and end (exclusive); wraps midnight.
    pub quiet_start_hour: u32,
    pub quiet_end_hour: u32,
}

impl Default for SpeechPolicy {
    fn default() -> Self {
        Self {
            max_spontaneous_per_day: 2,
            quiet_start_hour: 23,
            quiet_end_hour: 8,
        }
    }
}

#[derive(Debug)]
pub struct Policy {
    cfg: SpeechPolicy,
    day: i64,
    spontaneous_today: u32,
}

impl Policy {
    pub fn new(cfg: SpeechPolicy) -> Self {
        Self {
            cfg,
            day: i64::MIN,
            spontaneous_today: 0,
        }
    }

    /// Decide on a request. An allowed spontaneous `Say` counts toward the
    /// daily limit; replies to the user and notes are never limited.
    pub fn check(&mut self, req: &Request, ctx: &Context) -> Verdict {
        if ctx.day != self.day {
            self.day = ctx.day;
            self.spontaneous_today = 0;
        }
        match req {
            Request::Note | Request::Say { spontaneous: false } => Verdict::Allow,
            Request::Say { spontaneous: true } => {
                if self.in_quiet_hours(ctx.hour_local) {
                    return Verdict::Deny(DenyReason::QuietHours);
                }
                if ctx.user_busy {
                    return Verdict::Deny(DenyReason::UserBusy);
                }
                if self.spontaneous_today >= self.cfg.max_spontaneous_per_day {
                    return Verdict::Deny(DenyReason::DailyLimit);
                }
                self.spontaneous_today += 1;
                Verdict::Allow
            }
        }
    }

    fn in_quiet_hours(&self, hour: u32) -> bool {
        let (s, e) = (self.cfg.quiet_start_hour, self.cfg.quiet_end_hour);
        if s <= e {
            hour >= s && hour < e
        } else {
            hour >= s || hour < e
        }
    }
}
