use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub chat_id: i64,
    pub text: String,
}

/// Messages and the next `offset` from a `getUpdates` answer.
pub fn parse_updates(v: &Value) -> (Vec<Incoming>, Option<i64>) {
    let mut out = vec![];
    let mut next = None;
    for u in v["result"].as_array().into_iter().flatten() {
        if let Some(id) = u["update_id"].as_i64() {
            next = Some(next.map_or(id + 1, |n: i64| n.max(id + 1)));
        }
        let m = &u["message"];
        if let (Some(chat_id), Some(text)) = (m["chat"]["id"].as_i64(), m["text"].as_str()) {
            out.push(Incoming {
                chat_id,
                text: text.to_owned(),
            });
        }
    }
    (out, next)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Stop,
    Resume,
    Status,
    Say(String),
}

pub fn classify(text: &str) -> Command {
    match text.trim() {
        "/stop" => Command::Stop,
        "/resume" => Command::Resume,
        "/status" => Command::Status,
        other => Command::Say(other.to_owned()),
    }
}

/// Only the configured chat may talk to her or stop her.
pub fn is_authorized(chat_id: i64, allowed: i64) -> bool {
    chat_id == allowed
}

/// Telegram refuses a message longer than 4096 characters.
pub const MAX_MESSAGE_CHARS: usize = 4000;

/// Cut `text` into pieces of at most `max` characters (never in the middle of
/// a character), preferring to break at a newline or a space.
pub fn split_message(text: &str, max: usize) -> Vec<String> {
    let mut out = vec![];
    let mut rest = text.trim();
    while rest.chars().count() > max {
        let cut_byte = rest.char_indices().nth(max).map_or(rest.len(), |(i, _)| i);
        let head = &rest[..cut_byte];
        let at = head
            .rfind('\n')
            .or_else(|| head.rfind(' '))
            .filter(|&i| i > cut_byte / 2)
            .unwrap_or(cut_byte);
        out.push(rest[..at].trim_end().to_owned());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_owned());
    }
    out
}

/// What to tell the user when `getMe` fails: a refused token (401/404) is not a
/// network problem, and the other way round.
pub fn explain_start_error(e: &str) -> String {
    if e.contains("401") || e.contains("404") {
        format!("Telegram refused the token ({e}); check KALLISTO_TELEGRAM_TOKEN")
    } else {
        format!("Telegram is not reachable yet ({e}); will keep retrying")
    }
}

/// What the bridge needs from the brain (so it can be tested without one).
pub trait Brain {
    fn say(&self, text: &str) -> Result<(), String>;
    fn set_paused(&self, paused: bool) -> Result<(), String>;
    fn status_line(&self) -> Result<String, String>;
}

/// Handle one `getUpdates` answer: only the allowed chat is heard, commands are
/// run, anything else is said to her. Returns the next `offset`.
pub fn handle_updates(
    tg: &Telegram,
    allowed: i64,
    brain: &dyn Brain,
    answer: &Value,
) -> Option<i64> {
    let (msgs, next) = parse_updates(answer);
    for m in msgs
        .into_iter()
        .filter(|m| is_authorized(m.chat_id, allowed))
    {
        let reply = match classify(&m.text) {
            Command::Stop => brain
                .set_paused(true)
                .map(|()| "Je me mets en pause.".to_string()),
            Command::Resume => brain.set_paused(false).map(|()| "Je reprends.".to_string()),
            Command::Status => brain.status_line(),
            Command::Say(text) => brain.say(&text).map(|()| String::new()),
        };
        match reply {
            Ok(t) if !t.is_empty() => {
                let _ = tg.send(allowed, &t);
            }
            Ok(_) => {}
            Err(e) => eprintln!("kallisto-gateway: brain error: {e}"),
        }
    }
    next
}

pub struct Telegram {
    token: String,
    base: String,
    agent: ureq::Agent,
}

impl Telegram {
    pub fn new(token: impl Into<String>) -> Self {
        Self::build(token.into(), "https://api.telegram.org".into())
    }

    /// Use another API address, for tests. Only the local machine is accepted:
    /// the token travels in the URL and must never be sent anywhere else.
    pub fn with_api(token: impl Into<String>, base: &str) -> Result<Self, String> {
        let refuse = || format!("refusing a non-local Telegram API address: {base}");
        let u = url::Url::parse(base).map_err(|_| refuse())?;
        let local_host = matches!(
            u.host(),
            Some(url::Host::Domain("localhost"))
                | Some(url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST))
                | Some(url::Host::Ipv6(std::net::Ipv6Addr::LOCALHOST))
        );
        let plain = u.scheme() == "http"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_some()
            && matches!(u.path(), "" | "/")
            && u.query().is_none()
            && u.fragment().is_none();
        if !(local_host && plain) {
            return Err(refuse());
        }
        // Rebuilt from the parsed parts, never from the raw text.
        let host = match u.host() {
            Some(url::Host::Ipv6(_)) => "[::1]".to_string(),
            Some(h) => h.to_string(),
            None => return Err(refuse()),
        };
        Ok(Self::build(
            token.into(),
            format!("http://{}:{}", host, u.port().unwrap_or(0)),
        ))
    }

    fn build(token: String, base: String) -> Self {
        Self {
            token,
            base,
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(45))
                .build(),
        }
    }

    /// Error text with the token removed: ureq puts the URL in its errors.
    pub fn scrub(&self, text: &str) -> String {
        text.replace(&self.token, "***")
    }

    fn url(&self, method: &str) -> String {
        format!("{}/bot{}/{}", self.base, self.token, method)
    }

    /// Long-poll for updates (`poll_secs` is the server-side wait).
    pub fn get_updates(&self, offset: Option<i64>, poll_secs: u32) -> Result<Value, String> {
        let mut req = self
            .agent
            .get(&self.url("getUpdates"))
            .query("timeout", &poll_secs.to_string());
        if let Some(o) = offset {
            req = req.query("offset", &o.to_string());
        }
        let text = req
            .call()
            .map_err(|e| self.scrub(&e.to_string()))?
            .into_string()
            .map_err(|e| self.scrub(&e.to_string()))?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    /// The bot's username: proves the token works (never echoes the token).
    pub fn get_me(&self) -> Result<String, String> {
        let text = self
            .agent
            .get(&self.url("getMe"))
            .call()
            .map_err(|e| self.scrub(&e.to_string()))?
            .into_string()
            .map_err(|e| self.scrub(&e.to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        v["result"]["username"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "getMe answered without a username".to_string())
    }

    pub fn send(&self, chat_id: i64, text: &str) -> Result<(), String> {
        for piece in split_message(text, MAX_MESSAGE_CHARS) {
            self.agent
                .post(&self.url("sendMessage"))
                .set("Content-Type", "application/json")
                .send_string(&json!({ "chat_id": chat_id, "text": piece }).to_string())
                .map_err(|e| self.scrub(&e.to_string()))?;
        }
        Ok(())
    }
}
