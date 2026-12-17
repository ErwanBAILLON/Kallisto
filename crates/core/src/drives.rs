//! Internal drives: numbers in 0..=1 that grow with time and fall when
//! satisfied. They decide when the cortex is worth waking.

use crate::event::{Event, EventKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Curiosity,
    Bond,
    Care,
    Initiative,
    Improvement,
}

impl Drive {
    pub const ALL: [Drive; 5] = [
        Drive::Curiosity,
        Drive::Bond,
        Drive::Care,
        Drive::Initiative,
        Drive::Improvement,
    ];

    fn index(self) -> usize {
        self as usize
    }

    pub fn name(&self) -> &'static str {
        match self {
            Drive::Curiosity => "curiosite",
            Drive::Bond => "lien",
            Drive::Care => "souci",
            Drive::Initiative => "initiative",
            Drive::Improvement => "amelioration",
        }
    }

    /// How much this drive counts in the wake score.
    fn weight(self) -> f64 {
        match self {
            Drive::Care => 1.5,
            Drive::Improvement => 1.2,
            _ => 1.0,
        }
    }

    fn growth_per_hour(self) -> f64 {
        match self {
            Drive::Curiosity => 0.04,
            Drive::Bond => 0.05,
            Drive::Initiative => 0.03,
            Drive::Care | Drive::Improvement => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Drives {
    levels: [f64; 5],
    last_tick: i64,
}

impl Drives {
    pub fn new(now: i64) -> Self {
        Self {
            levels: [0.0; 5],
            last_tick: now,
        }
    }

    pub fn tick(&mut self, now: i64) {
        let hours = (now - self.last_tick).max(0) as f64 / 3600.0;
        for d in Drive::ALL {
            let l = &mut self.levels[d.index()];
            *l = (*l + d.growth_per_hour() * hours).min(1.0);
        }
        self.last_tick = now;
    }

    pub fn level(&self, d: Drive) -> f64 {
        self.levels[d.index()]
    }

    pub fn bump(&mut self, d: Drive, amount: f64) {
        let l = &mut self.levels[d.index()];
        *l = (*l + amount).clamp(0.0, 1.0);
    }

    pub fn satisfy(&mut self, d: Drive) {
        self.levels[d.index()] = 0.0;
    }

    /// The drive with the highest weighted level, and that weighted level.
    pub fn dominant(&self) -> (Drive, f64) {
        Drive::ALL
            .iter()
            .map(|&d| (d, self.level(d) * d.weight()))
            .fold((Drive::Curiosity, f64::MIN), |best, cur| {
                if cur.1 > best.1 {
                    cur
                } else {
                    best
                }
            })
    }

    /// Let an event move the drives.
    pub fn apply(&mut self, event: &Event) {
        match event.kind {
            EventKind::Alert(_) => self.bump(Drive::Care, 0.5),
            EventKind::CiFailed(_) => {
                self.bump(Drive::Care, 0.3);
                self.bump(Drive::Improvement, 0.4);
            }
            EventKind::UserMessage(_) => self.satisfy(Drive::Bond),
            EventKind::Tick => {}
        }
    }

    pub fn summary(&self) -> String {
        Drive::ALL
            .iter()
            .map(|&d| format!("{} {:.2}", d.name(), self.level(d)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}
