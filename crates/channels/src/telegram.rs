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

pub struct Telegram {
    token: String,
    agent: ureq::Agent,
}

impl Telegram {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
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
        format!("https://api.telegram.org/bot{}/{}", self.token, method)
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

    pub fn send(&self, chat_id: i64, text: &str) -> Result<(), String> {
        self.agent
            .post(&self.url("sendMessage"))
            .set("Content-Type", "application/json")
            .send_string(&json!({ "chat_id": chat_id, "text": text }).to_string())
            .map(|_| ())
            .map_err(|e| self.scrub(&e.to_string()))
    }
}
