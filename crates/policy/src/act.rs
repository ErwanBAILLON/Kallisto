//! Red zones for acting on the desktop (v0.3) and for what she may look at
//! (v0.2). Std only, decided in this process, never by the model.

use std::collections::VecDeque;

/// One thing she can do with the keyboard or mouse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Click {
        x: i32,
        y: i32,
    },
    Type {
        text: String,
    },
    /// A key or chord such as `enter`, `ctrl+s`, `alt+tab`.
    Key {
        combo: String,
    },
    Scroll {
        dy: i32,
    },
}

impl Action {
    pub fn describe(&self) -> String {
        match self {
            Action::Click { x, y } => format!("clic ({x}, {y})"),
            Action::Type { text } => format!("tape {} caractere(s)", text.chars().count()),
            Action::Key { combo } => format!("touche {combo}"),
            Action::Scroll { dy } => format!("defile {dy}"),
        }
    }
}

/// The window that has the keyboard focus right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    /// Executable name, e.g. `notepad.exe`.
    pub app: String,
    pub title: String,
}

/// Apps and titles she must neither read nor touch.
#[derive(Debug, Clone)]
pub struct Blacklist {
    needles: Vec<String>,
}

const BUILT_IN: &[&str] = &[
    // password managers and key stores
    "keepass",
    "bitwarden",
    "1password",
    "lastpass",
    "dashlane",
    "keychain",
    "mot de passe",
    "password",
    "passphrase",
    "gpg",
    "seahorse",
    "authenticator",
    // money
    "banque",
    "bank",
    "paypal",
    "qonto",
    "boursorama",
    "revolut",
    "credit agricole",
    "bnp",
    "societe generale",
    "caisse d'epargne",
    "impots",
    "ameli",
    "stripe",
    "paiement",
    "payment",
    "checkout",
    "carte bancaire",
    // crypto
    "metamask",
    "ledger",
    "trezor",
    "wallet",
    "binance",
    "coinbase",
    "kraken",
    "hyperliquid",
    // secrets and admin
    "vault",
    ".env",
    "id_rsa",
    "ssh",
    "credentials",
    "secret",
    "token",
    "kubeconfig",
    "gitea",
    "settings - security",
    "regedit",
    "uac",
    "user account control",
    // her own off switch and the OS lock
    "task manager",
    "gestionnaire des taches",
    "windows security",
    "securite windows",
    // private browsing
    "incognito",
    "inprivate",
    "navigation privee",
    "private browsing",
];

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

impl Default for Blacklist {
    fn default() -> Self {
        Self {
            needles: BUILT_IN.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

impl Blacklist {
    /// The built-in list plus the user's own entries (case and accents ignored).
    pub fn with_extra<I: IntoIterator<Item = String>>(extra: I) -> Self {
        let mut b = Self::default();
        for e in extra {
            let e = fold(e.trim());
            if !e.is_empty() && !b.needles.contains(&e) {
                b.needles.push(e);
            }
        }
        b
    }

    pub fn hits(&self, focus: &Focus) -> bool {
        let hay = fold(&format!("{} {}", focus.app, focus.title));
        self.needles.iter().any(|n| hay.contains(n.as_str()))
    }

    /// What she is allowed to know about the focused window. A blacklisted
    /// window is replaced by a fixed phrase: neither the title nor the app
    /// ever reaches the model.
    pub fn redact(&self, focus: &Focus) -> String {
        if self.hits(focus) {
            "fenetre privee (masquee)".to_owned()
        } else {
            let title: String = focus.title.chars().take(80).collect();
            format!("{} - {}", focus.app, title)
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActPolicy {
    /// Off by default: a fresh install can look but never touch.
    pub enabled: bool,
    pub max_per_minute: u32,
    pub max_per_day: u32,
    pub max_text_chars: usize,
    pub quiet_start_hour: u32,
    pub quiet_end_hour: u32,
    pub blacklist: Blacklist,
}

impl Default for ActPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            max_per_minute: 20,
            max_per_day: 400,
            max_text_chars: 200,
            quiet_start_hour: 23,
            quiet_end_hour: 8,
            blacklist: Blacklist::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActDeny {
    Disabled,
    QuietHours,
    UserBusy,
    /// She does not know which window has the focus: she does not act blind.
    NoFocus,
    Blacklisted,
    RateLimit,
    DailyLimit,
    /// A chord, a text or a coordinate that is never allowed.
    UnsafeAction,
}

const FORBIDDEN_CHORDS: &[&str] = &[
    "alt+f4",
    "ctrl+alt+delete",
    "ctrl+alt+del",
    "ctrl+shift+escape",
    "ctrl+shift+esc",
    "win+r",
    "win+l",
    "win+x",
    "win+e",
    "win+pause",
    "ctrl+w",
    "ctrl+q",
    "alt+tab",
    "ctrl+alt+t",
    "win+d",
    "win+tab",
    "f12",
    "ctrl+shift+i",
    "ctrl+shift+j",
];

fn normalise_chord(combo: &str) -> String {
    let mut parts: Vec<String> = combo
        .split('+')
        .map(|p| {
            let p = fold(p.trim());
            match p.as_str() {
                "control" => "ctrl".into(),
                "windows" | "super" | "meta" | "cmd" => "win".into(),
                "return" => "enter".into(),
                "escape" => "esc".into(),
                "delete" => "del".into(),
                _ => p,
            }
        })
        .collect();
    // A chord is a set: the order it is spelled in does not matter.
    parts.retain(|p| !p.is_empty());
    parts.sort();
    parts.dedup();
    parts.join("+")
}

fn chord_is_forbidden(combo: &str) -> bool {
    let n = normalise_chord(combo);
    if n.is_empty() || n.len() > 40 {
        return true;
    }
    // The chord list is compared on a normalised form with sorted modifiers.
    FORBIDDEN_CHORDS.iter().any(|f| normalise_chord(f) == n)
        // Any chord holding the Windows key plus a letter opens or controls the shell.
        || (n.split('+').any(|p| p == "win") && n.split('+').count() > 1)
}

fn action_is_unsafe(a: &Action, max_text: usize) -> bool {
    match a {
        Action::Click { x, y } => !(0..=20_000).contains(x) || !(0..=20_000).contains(y),
        Action::Scroll { dy } => dy.abs() > 20,
        Action::Key { combo } => chord_is_forbidden(combo),
        Action::Type { text } => {
            text.is_empty()
                || text.chars().count() > max_text
                || text.chars().any(|c| c.is_control() && c != '\n')
                || looks_like_secret(text)
        }
    }
}

/// A long run of letters and digits with no spaces is probably a token.
fn looks_like_secret(text: &str) -> bool {
    let lower = fold(text);
    if [
        "password",
        "mot de passe",
        "token",
        "secret",
        "apikey",
        "api_key",
        "bearer ",
        "-----begin",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return true;
    }
    text.split_whitespace().any(|w| {
        w.chars().count() >= 24
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_=+/".contains(c))
            && w.chars().any(|c| c.is_ascii_digit())
            && w.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// Rolling state for the rate limits.
#[derive(Debug, Default)]
pub struct ActState {
    recent: VecDeque<i64>,
    day: i64,
    today: u32,
}

impl ActState {
    pub fn check(
        &mut self,
        cfg: &ActPolicy,
        action: &Action,
        focus: Option<&Focus>,
        at: i64,
        user_busy: bool,
    ) -> Result<(), ActDeny> {
        if !cfg.enabled {
            return Err(ActDeny::Disabled);
        }
        let hour = (at.rem_euclid(86_400) / 3600) as u32;
        let (s, e) = (cfg.quiet_start_hour, cfg.quiet_end_hour);
        let quiet = if s <= e {
            hour >= s && hour < e
        } else {
            hour >= s || hour < e
        };
        if quiet {
            return Err(ActDeny::QuietHours);
        }
        if user_busy {
            return Err(ActDeny::UserBusy);
        }
        let focus = focus.ok_or(ActDeny::NoFocus)?;
        if cfg.blacklist.hits(focus) {
            return Err(ActDeny::Blacklisted);
        }
        if action_is_unsafe(action, cfg.max_text_chars) {
            return Err(ActDeny::UnsafeAction);
        }
        let day = at.div_euclid(86_400);
        if day != self.day {
            self.day = day;
            self.today = 0;
        }
        while self.recent.front().is_some_and(|t| at - t >= 60) {
            self.recent.pop_front();
        }
        if self.recent.len() as u32 >= cfg.max_per_minute {
            return Err(ActDeny::RateLimit);
        }
        if self.today >= cfg.max_per_day {
            return Err(ActDeny::DailyLimit);
        }
        self.recent.push_back(at);
        self.today += 1;
        Ok(())
    }
}
