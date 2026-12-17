use serde_json::Value;
use std::time::Duration;

#[derive(Debug)]
pub enum ApiError {
    /// Could not reach the service (down, refused, timed out).
    Transport(String),
    /// The service answered with a non-2xx status.
    Status(u16, String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Transport(m) => write!(f, "service unreachable: {m}"),
            ApiError::Status(c, m) => write!(f, "service answered {c}: {m}"),
        }
    }
}

impl std::error::Error for ApiError {}

/// A tiny JSON-over-HTTP client bound to one service.
#[derive(Clone)]
pub struct Http {
    base: String,
    agent: ureq::Agent,
    token: Option<String>,
}

impl Http {
    /// Uses the token from `KALLISTO_TOKEN`, if set.
    pub fn new(base: impl Into<String>, timeout: Duration) -> Self {
        Self::with_token(base, timeout, crate::server::token_from_env())
    }

    pub fn with_token(base: impl Into<String>, timeout: Duration, token: Option<String>) -> Self {
        let agent = ureq::AgentBuilder::new().timeout(timeout).build();
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            agent,
            token,
        }
    }

    fn auth(&self, req: ureq::Request) -> ureq::Request {
        match &self.token {
            Some(t) => req.set(crate::server::TOKEN_HEADER, t),
            None => req,
        }
    }

    pub fn get(&self, path: &str) -> Result<Value, ApiError> {
        finish(
            self.auth(self.agent.get(&format!("{}{}", self.base, path)))
                .call(),
        )
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        finish(
            self.auth(self.agent.post(&format!("{}{}", self.base, path)))
                .set("Content-Type", "application/json")
                .send_string(&body.to_string()),
        )
    }
}

fn finish(res: Result<ureq::Response, ureq::Error>) -> Result<Value, ApiError> {
    match res {
        Ok(resp) => {
            let text = resp
                .into_string()
                .map_err(|e| ApiError::Transport(e.to_string()))?;
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            serde_json::from_str(&text).map_err(|e| ApiError::Transport(format!("bad json: {e}")))
        }
        Err(ureq::Error::Status(code, resp)) => Err(ApiError::Status(
            code,
            resp.into_string().unwrap_or_default(),
        )),
        Err(e) => Err(ApiError::Transport(e.to_string())),
    }
}
