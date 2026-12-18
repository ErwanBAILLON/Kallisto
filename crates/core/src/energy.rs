//! The metabolism: an energy gauge fed by time, drained by thinking, plus a
//! hard daily token cap that does not depend on the gauge.

#[derive(Debug, Clone)]
pub struct EnergyConfig {
    pub max: f64,
    pub regen_per_hour: f64,
    pub daily_token_cap: u64,
    /// How many tokens one energy unit is worth (calibrate on real usage).
    pub tokens_per_unit: f64,
}

impl Default for EnergyConfig {
    fn default() -> Self {
        Self {
            max: 100.0,
            regen_per_hour: 6.0,
            daily_token_cap: 150_000,
            tokens_per_unit: 375.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vitality {
    Awake,
    Normal,
    Drowsy,
    Asleep,
}

impl Vitality {
    pub fn name(&self) -> &'static str {
        match self {
            Vitality::Awake => "awake",
            Vitality::Normal => "normal",
            Vitality::Drowsy => "drowsy",
            Vitality::Asleep => "asleep",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Energy {
    cfg: EnergyConfig,
    value: f64,
    last_tick: i64,
    day: i64,
    tokens_today: u64,
}

impl Energy {
    pub fn new(cfg: EnergyConfig, now: i64) -> Self {
        let value = cfg.max;
        Self {
            cfg,
            value,
            last_tick: now,
            day: now.div_euclid(86_400),
            tokens_today: 0,
        }
    }

    /// Advance to `now`: regenerate, and reset the token counter on a new day.
    pub fn tick(&mut self, now: i64) {
        let hours = (now - self.last_tick).max(0) as f64 / 3600.0;
        self.value = (self.value + self.cfg.regen_per_hour * hours).min(self.cfg.max);
        self.last_tick = now;
        let day = now.div_euclid(86_400);
        if day != self.day {
            self.day = day;
            self.tokens_today = 0;
        }
    }

    pub fn daily_token_cap(&self) -> u64 {
        self.cfg.daily_token_cap
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    pub fn tokens_today(&self) -> u64 {
        self.tokens_today
    }

    pub fn vitality(&self) -> Vitality {
        match self.value {
            v if v > 60.0 => Vitality::Awake,
            v if v >= 30.0 => Vitality::Normal,
            v if v >= 10.0 => Vitality::Drowsy,
            _ => Vitality::Asleep,
        }
    }

    /// True when `tokens` fit under the daily cap.
    pub fn within_daily_cap(&self, tokens: u64) -> bool {
        self.tokens_today + tokens <= self.cfg.daily_token_cap
    }

    /// True when both the gauge and the daily cap can pay for `tokens`.
    pub fn can_spend(&self, tokens: u64) -> bool {
        self.within_daily_cap(tokens) && self.value >= tokens as f64 / self.cfg.tokens_per_unit
    }

    pub fn spend(&mut self, tokens: u64) {
        self.value = (self.value - tokens as f64 / self.cfg.tokens_per_unit).max(0.0);
        self.tokens_today += tokens;
    }

    /// Resume after a restart: today's spending and the energy left, so that
    /// restarting her never resets the daily cap.
    pub fn resume(&mut self, tokens_today: u64, energy: f64) {
        self.tokens_today = tokens_today;
        self.value = energy.clamp(0.0, self.cfg.max);
    }

    /// Rest: give energy back (used after the nightly consolidation).
    pub fn restore(&mut self, units: f64) {
        self.value = (self.value + units).min(self.cfg.max);
    }
}
