/// Something the senses noticed.
#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    Tick,
    UserMessage(String),
    Alert(String),
    CiFailed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    /// How much this event matters on its own, 0.0 to 1.0.
    pub salience: f64,
}

impl Event {
    pub fn tick() -> Self {
        Self {
            kind: EventKind::Tick,
            salience: 0.0,
        }
    }
    pub fn user_message(text: impl Into<String>) -> Self {
        Self {
            kind: EventKind::UserMessage(text.into()),
            salience: 1.0,
        }
    }
    pub fn alert(text: impl Into<String>) -> Self {
        Self {
            kind: EventKind::Alert(text.into()),
            salience: 1.0,
        }
    }
    pub fn ci_failed(text: impl Into<String>) -> Self {
        Self {
            kind: EventKind::CiFailed(text.into()),
            salience: 0.6,
        }
    }

    /// Urgent events bypass the refractory delay and the drive threshold.
    pub fn is_urgent(&self) -> bool {
        matches!(self.kind, EventKind::UserMessage(_) | EventKind::Alert(_))
    }

    pub fn describe(&self) -> String {
        match &self.kind {
            EventKind::Tick => "rien de particulier".into(),
            EventKind::UserMessage(t) => format!("message de l'utilisateur: {t}"),
            EventKind::Alert(t) => format!("alerte critique: {t}"),
            EventKind::CiFailed(t) => format!("CI en echec: {t}"),
        }
    }
}
