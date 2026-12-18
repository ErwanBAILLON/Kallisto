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

/// Text that comes from another program: no control characters or newlines
/// (they could forge lines of her card), runs of spaces collapsed, length capped.
pub fn clean(s: &str, max: usize) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    flat.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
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
    // anything that turns typed text into commands
    "powershell",
    "pwsh",
    "cmd.exe",
    "command prompt",
    "invite de commandes",
    "windowsterminal",
    "windows terminal",
    "wt.exe",
    "wsl",
    "bash",
    "mintty",
    "putty",
    "conhost",
    "terminal",
    "xterm",
    "run dialog",
    "executer",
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
            format!("{} - {}", clean(&focus.app, 40), clean(&focus.title, 80))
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
    /// She only ever acts in these executables (file names, case and accents
    /// ignored). A list of what is allowed, because a list of what is
    /// forbidden always misses a program that can run commands.
    pub allowed_apps: Vec<String>,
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
            allowed_apps: vec!["notepad.exe".to_owned()],
            quiet_start_hour: 23,
            quiet_end_hour: 8,
            blacklist: Blacklist::default(),
        }
    }
}

impl ActPolicy {
    pub fn app_allowed(&self, app: &str) -> bool {
        let app = fold(app);
        self.allowed_apps.iter().any(|a| fold(a) == app)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActDeny {
    /// The focused program is not on the allowlist.
    AppNotAllowed,
    /// A click would land outside the window that was checked (hands only).
    ClickOutside,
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

/// Chords are an allowlist: a modifier from `MODIFIERS`, then exactly one key
/// from `plain_key`. Anything else (the Windows key under any name, media keys,
/// unknown names, two keys) is refused, as are the few allowed pieces whose
/// combination closes, quits, switches or opens system surfaces.
const MODIFIERS: &[&str] = &["ctrl", "shift", "alt"];

const FORBIDDEN_COMBOS: &[&str] = &[
    "alt+f4",
    "alt+ctrl+del",
    "ctrl+esc+shift",
    "ctrl+esc",
    "alt+esc",
    "alt+tab",
    "alt+shift+tab",
    "ctrl+w",
    "ctrl+q",
    "ctrl+f4",
    "f12",
    "ctrl+shift+i",
    "ctrl+shift+j",
    "ctrl+shift+n",
    "ctrl+shift+p",
    "ctrl+shift+t",
    "ctrl+t",
    "ctrl+n",
    "ctrl+l",
    "ctrl+shift+del",
    "ctrl+alt+t",
    "ctrl+alt+del",
    // focus an address bar or open a launcher: typed text would become a command
    "alt+d",
    "f4",
    "f6",
    "ctrl+e",
    "alt+space",
    "ctrl+o",
    "ctrl+shift+o",
];

fn plain_key(k: &str) -> bool {
    matches!(
        k,
        "enter"
            | "tab"
            | "esc"
            | "backspace"
            | "del"
            | "space"
            | "left"
            | "up"
            | "right"
            | "down"
            | "home"
            | "end"
            | "pageup"
            | "pagedown"
    ) || (k.chars().count() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()))
        || (k.starts_with('f') && k[1..].parse::<u8>().is_ok_and(|n| (1..=11).contains(&n)))
}

fn normalise_chord(combo: &str) -> Option<String> {
    let mut parts: Vec<String> = combo
        .split('+')
        .map(|p| {
            let p = fold(p.trim());
            match p.as_str() {
                "control" => "ctrl".into(),
                "return" => "enter".into(),
                "escape" => "esc".into(),
                "delete" => "del".into(),
                "pgup" => "pageup".into(),
                "pgdn" => "pagedown".into(),
                _ => p,
            }
        })
        .collect();
    parts.sort();
    // The same key twice is nonsense, not a chord.
    let before = parts.len();
    parts.dedup();
    if before != parts.len() || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    let keys = parts
        .iter()
        .filter(|p| !MODIFIERS.contains(&p.as_str()))
        .count();
    let known = parts
        .iter()
        .all(|p| MODIFIERS.contains(&p.as_str()) || plain_key(p));
    (keys == 1 && known && parts.len() <= 4).then(|| parts.join("+"))
}

fn chord_is_forbidden(combo: &str) -> bool {
    match normalise_chord(combo) {
        None => true,
        Some(n) => FORBIDDEN_COMBOS
            .iter()
            .any(|f| normalise_chord(f).is_some_and(|f| f == n)),
    }
}

fn action_is_unsafe(a: &Action, max_text: usize) -> bool {
    match a {
        Action::Click { x, y } => !(0..=20_000).contains(x) || !(0..=20_000).contains(y),
        Action::Scroll { dy } => dy.abs() > 20,
        Action::Key { combo } => chord_is_forbidden(combo),
        Action::Type { text } => {
            text.is_empty()
                || text.chars().count() > max_text
                || text.chars().any(|c| c.is_control())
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
        if !cfg.app_allowed(&focus.app) {
            return Err(ActDeny::AppNotAllowed);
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
