use crate::http::{ApiError, Http};
use kallisto_core::{HandsPort, MemoryPort, PolicyPort};
use kallisto_cortex::{Cortex, CortexError, Intention, Thought};
use kallisto_policy::{ActDeny, Action, Context, DenyReason, Focus, Request, Verdict};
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
    fn read_usage(&self) -> io::Result<Option<kallisto_memory::Usage>> {
        let v = self.0.get("/v1/usage").map_err(io_err)?;
        Ok(
            match (
                v["day"].as_str(),
                v["tokens"].as_u64(),
                v["energy"].as_f64(),
            ) {
                (Some(day), Some(tokens), Some(energy)) => Some(kallisto_memory::Usage {
                    day: day.to_owned(),
                    tokens,
                    energy,
                }),
                _ => None,
            },
        )
    }
    fn write_usage(&self, u: &kallisto_memory::Usage) -> io::Result<()> {
        self.send(
            "/v1/usage",
            json!({ "day": u.day, "tokens": u.tokens, "energy": u.energy }),
        )
        .map(|_| ())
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
        Request::Act { action, focus, at } => json!({
            "kind": "act",
            "action": action_to_json(action),
            "focus": focus.as_ref().map(focus_to_json),
            "at": at,
        }),
    }
}

pub fn action_to_json(a: &Action) -> Value {
    match a {
        Action::Click { x, y } => json!({ "kind": "click", "x": x, "y": y }),
        Action::Type { text } => json!({ "kind": "type", "text": text }),
        Action::Key { combo } => json!({ "kind": "key", "combo": combo }),
        Action::Scroll { dy } => json!({ "kind": "scroll", "dy": dy }),
    }
}

/// Strict: anything unreadable is an error, never a default action.
pub fn action_from_json(v: &Value) -> Option<Action> {
    let int = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
    match v["kind"].as_str()? {
        "click" => Some(Action::Click {
            x: int("x")?,
            y: int("y")?,
        }),
        "type" => Some(Action::Type {
            text: v["text"].as_str()?.to_owned(),
        }),
        "key" => Some(Action::Key {
            combo: v["combo"].as_str()?.to_owned(),
        }),
        "scroll" => Some(Action::Scroll { dy: int("dy")? }),
        _ => None,
    }
}

pub fn focus_to_json(f: &Focus) -> Value {
    json!({ "app": f.app, "title": f.title })
}

pub fn focus_from_json(v: &Value) -> Option<Focus> {
    Some(Focus {
        app: v["app"].as_str()?.to_owned(),
        title: v["title"].as_str()?.to_owned(),
    })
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

fn act_reason_name(d: ActDeny) -> &'static str {
    match d {
        ActDeny::AppNotAllowed => "act_app_not_allowed",
        ActDeny::ClickOutside => "act_click_outside",
        ActDeny::Disabled => "act_disabled",
        ActDeny::QuietHours => "act_quiet_hours",
        ActDeny::UserBusy => "act_user_busy",
        ActDeny::NoFocus => "act_no_focus",
        ActDeny::Blacklisted => "act_blacklisted",
        ActDeny::RateLimit => "act_rate_limit",
        ActDeny::DailyLimit => "act_daily_limit",
        ActDeny::UnsafeAction => "act_unsafe_action",
    }
}

fn act_reason_from(name: &str) -> Option<ActDeny> {
    Some(match name {
        "act_app_not_allowed" => ActDeny::AppNotAllowed,
        "act_click_outside" => ActDeny::ClickOutside,
        "act_disabled" => ActDeny::Disabled,
        "act_quiet_hours" => ActDeny::QuietHours,
        "act_user_busy" => ActDeny::UserBusy,
        "act_no_focus" => ActDeny::NoFocus,
        "act_blacklisted" => ActDeny::Blacklisted,
        "act_rate_limit" => ActDeny::RateLimit,
        "act_daily_limit" => ActDeny::DailyLimit,
        "act_unsafe_action" => ActDeny::UnsafeAction,
        _ => return None,
    })
}

fn reason_name(r: DenyReason) -> &'static str {
    match r {
        DenyReason::Act(d) => act_reason_name(d),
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
            Some(other) => act_reason_from(other).map_or(DenyReason::Unavailable, DenyReason::Act),
            None => DenyReason::Unavailable,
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

// ---------- hands ----------

pub struct HttpHands(Http);

impl HttpHands {
    pub fn new(base: &str) -> Self {
        Self(Http::new(base, Duration::from_secs(10)))
    }
}

impl HandsPort for HttpHands {
    fn perform(&self, action: &Action) -> Result<(), String> {
        self.0
            .post("/v1/act", &json!({ "action": action_to_json(action) }))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn kill(&self, killed: bool) {
        if let Err(e) = self.0.post("/v1/kill", &json!({ "killed": killed })) {
            eprintln!("kallisto: could not tell the hands (killed={killed}): {e}");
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
        self.presence_with_focus(present, busy, None)
    }
    /// Presence plus the window that has the focus (`None` = unknown).
    pub fn presence_with_focus(
        &self,
        present: bool,
        busy: bool,
        focus: Option<&Focus>,
    ) -> Result<(), ApiError> {
        self.0
            .post(
                "/v1/presence",
                &json!({
                    "present": present,
                    "busy": busy,
                    "focus": focus.map(focus_to_json),
                }),
            )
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
