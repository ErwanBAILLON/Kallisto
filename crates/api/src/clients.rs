use crate::http::{ApiError, Http};
use kallisto_core::{MemoryPort, PolicyPort};
use kallisto_cortex::{Cortex, CortexError, Intention, Thought};
use kallisto_policy::{Context, DenyReason, Request, Verdict};
use serde_json::{json, Value};
use std::io;
use std::time::Duration;

fn io_err(e: ApiError) -> io::Error {
    io::Error::other(e.to_string())
}

// ---------- cortex ----------

pub struct HttpCortex(Http);

impl HttpCortex {
    /// Thinking can take a while: callers should pass a generous timeout.
    pub fn new(base: &str, timeout: Duration) -> Self {
        Self(Http::new(base, timeout))
    }
}

impl Cortex for HttpCortex {
    fn think(&self, card: &str) -> Result<Thought, CortexError> {
        let v = self
            .0
            .post("/v1/think", &json!({ "card": card }))
            .map_err(|e| match e {
                ApiError::Status(_, body) => CortexError::Api(body),
                ApiError::Transport(m) => CortexError::Exit(m),
            })?;
        let intentions: Vec<Intention> = serde_json::from_value(v["intentions"].clone())
            .map_err(|e| CortexError::Parse(e.to_string()))?;
        Ok(Thought {
            intentions,
            tokens_used: v["tokens_used"].as_u64().unwrap_or(0),
        })
    }
}

// ---------- memory ----------

pub struct HttpMemory(Http);

impl HttpMemory {
    pub fn new(base: &str) -> Self {
        Self(Http::new(base, Duration::from_secs(10)))
    }
    fn text(&self, path: &str) -> io::Result<String> {
        let v = self.0.get(path).map_err(io_err)?;
        Ok(v["text"].as_str().unwrap_or_default().to_owned())
    }
    fn send(&self, path: &str, body: Value) -> io::Result<Value> {
        self.0.post(path, &body).map_err(io_err)
    }
}

impl MemoryPort for HttpMemory {
    fn append_journal(&self, day: &str, time: &str, line: &str) -> io::Result<()> {
        self.send(
            "/v1/journal",
            json!({ "day": day, "time": time, "line": line }),
        )
        .map(|_| ())
    }
    fn journal_tail(&self, day: &str, max_lines: usize) -> io::Result<Vec<String>> {
        let v = self
            .0
            .get(&format!("/v1/journal/tail?day={day}&n={max_lines}"))
            .map_err(io_err)?;
        Ok(v["lines"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| l.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }
    fn read_self(&self) -> io::Result<String> {
        self.text("/v1/self")
    }
    fn read_user(&self) -> io::Result<String> {
        self.text("/v1/user")
    }
    fn append_lesson(&self, day: &str, text: &str) -> io::Result<()> {
        self.send("/v1/lesson", json!({ "day": day, "text": text }))
            .map(|_| ())
    }
    fn write_summary(&self, day: &str, text: &str) -> io::Result<()> {
        self.send("/v1/summary", json!({ "day": day, "text": text }))
            .map(|_| ())
    }
    fn write_proposal(&self, day: &str, diff: &str) -> io::Result<()> {
        self.send("/v1/proposal", json!({ "day": day, "diff": diff }))
            .map(|_| ())
    }
    fn bump_restarts(&self) -> io::Result<u64> {
        Ok(self.send("/v1/restarts", json!({}))?["restarts"]
            .as_u64()
            .unwrap_or(0))
    }
    fn size_bytes(&self) -> io::Result<u64> {
        Ok(self.0.get("/v1/size").map_err(io_err)?["bytes"]
            .as_u64()
            .unwrap_or(0))
    }
    fn compact(&self, today: &str, keep_days: i64) -> io::Result<usize> {
        let v = self.send(
            "/v1/compact",
            json!({ "today": today, "keep_days": keep_days }),
        )?;
        Ok(v["compacted"].as_u64().unwrap_or(0) as usize)
    }
}

// ---------- policy ----------

pub struct HttpPolicy(Http);

impl HttpPolicy {
    pub fn new(base: &str) -> Self {
        Self(Http::new(base, Duration::from_secs(5)))
    }
}

pub fn request_to_json(req: &Request) -> Value {
    match req {
        Request::Say { spontaneous } => json!({ "kind": "say", "spontaneous": spontaneous }),
        Request::Note => json!({ "kind": "note" }),
    }
}

pub fn context_to_json(ctx: &Context) -> Value {
    json!({ "day": ctx.day, "hour_local": ctx.hour_local, "user_busy": ctx.user_busy })
}

pub fn verdict_to_json(v: &Verdict) -> Value {
    match v {
        Verdict::Allow => json!({ "verdict": "allow" }),
        Verdict::Deny(r) => json!({ "verdict": "deny", "reason": reason_name(*r) }),
    }
}

fn reason_name(r: DenyReason) -> &'static str {
    match r {
        DenyReason::QuietHours => "quiet_hours",
        DenyReason::UserBusy => "user_busy",
        DenyReason::DailyLimit => "daily_limit",
        DenyReason::Unavailable => "unavailable",
    }
}

pub fn verdict_from_json(v: &Value) -> Verdict {
    match v["verdict"].as_str() {
        Some("allow") => Verdict::Allow,
        Some("deny") => Verdict::Deny(match v["reason"].as_str() {
            Some("quiet_hours") => DenyReason::QuietHours,
            Some("user_busy") => DenyReason::UserBusy,
            Some("daily_limit") => DenyReason::DailyLimit,
            _ => DenyReason::Unavailable,
        }),
        // An answer we cannot read is a denial.
        _ => Verdict::Deny(DenyReason::Unavailable),
    }
}

impl PolicyPort for HttpPolicy {
    /// Fails closed: any transport or decoding problem denies the request.
    fn check(&self, req: &Request, ctx: &Context) -> Verdict {
        let body = json!({ "request": request_to_json(req), "context": context_to_json(ctx) });
        match self.0.post("/v1/check", &body) {
            Ok(v) => verdict_from_json(&v),
            Err(_) => Verdict::Deny(DenyReason::Unavailable),
        }
    }
}

// ---------- gateway ----------

pub struct HttpGateway(Http);

impl HttpGateway {
    pub fn new(base: &str) -> Self {
        Self(Http::new(base, Duration::from_secs(10)))
    }
    /// `channel` is "bubble" or "telegram".
    pub fn deliver(&self, channel: &str, text: &str) -> Result<(), ApiError> {
        self.0
            .post("/v1/deliver", &json!({ "channel": channel, "text": text }))
            .map(|_| ())
    }
}

// ---------- brain (used by senses and gateway) ----------

pub struct HttpBrain(Http);

impl HttpBrain {
    pub fn new(base: &str) -> Self {
        Self(Http::new(base, Duration::from_secs(300)))
    }
    pub fn event(&self, kind: &str, text: &str) -> Result<(), ApiError> {
        self.0
            .post("/v1/events", &json!({ "kind": kind, "text": text }))
            .map(|_| ())
    }
    pub fn presence(&self, present: bool, busy: bool) -> Result<(), ApiError> {
        self.0
            .post("/v1/presence", &json!({ "present": present, "busy": busy }))
            .map(|_| ())
    }
    pub fn set_paused(&self, paused: bool) -> Result<(), ApiError> {
        self.0
            .post("/v1/control", &json!({ "paused": paused }))
            .map(|_| ())
    }
    pub fn status(&self) -> Result<Value, ApiError> {
        self.0.get("/v1/status")
    }
}
