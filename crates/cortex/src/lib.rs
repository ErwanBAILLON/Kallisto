//! The cortex: the expensive, rarely-woken part of Kallisto's mind.
//! `Cortex::think` takes a text card and returns structured intentions.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum CortexError {
    #[error("cannot run the model command: {0}")]
    Spawn(String),
    #[error("model command failed: {0}")]
    Exit(String),
    #[error("model reported an error: {0}")]
    Api(String),
    #[error("unreadable model reply: {0}")]
    Parse(String),
}

/// A desktop action as the model writes it. The policy and the executor
/// decide whether it is ever carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActSpec {
    Click { x: i32, y: i32 },
    Type { text: String },
    Key { combo: String },
    Scroll { dy: i32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Intention {
    /// Use the keyboard or the mouse. Always checked by the policy first.
    Act {
        action: ActSpec,
    },
    Say {
        text: String,
    },
    Note {
        text: String,
    },
    SetGoal {
        text: String,
    },
    Ask {
        question: String,
    },
    Sleep,
    /// Only produced while sleeping (nightly consolidation).
    Summary {
        text: String,
    },
    Lesson {
        text: String,
    },
    ProposeSelf {
        diff: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thought {
    pub intentions: Vec<Intention>,
    /// Billable tokens spent on this thought (see `parse_cli_output`).
    pub tokens_used: u64,
}

pub trait Cortex {
    fn think(&self, card: &str) -> Result<Thought, CortexError>;
}

#[derive(Deserialize)]
struct Reply {
    intentions: Vec<Intention>,
}

/// Extract the intentions from the model's text: the JSON object between the
/// first `{` and the last `}`, so surrounding prose or code fences are fine.
pub fn parse_intentions(text: &str) -> Result<Vec<Intention>, CortexError> {
    let start = text
        .find('{')
        .ok_or_else(|| CortexError::Parse("no JSON object".into()))?;
    let end = text
        .rfind('}')
        .ok_or_else(|| CortexError::Parse("no JSON object".into()))?;
    if end < start {
        return Err(CortexError::Parse("no JSON object".into()));
    }
    serde_json::from_str::<Reply>(&text[start..=end])
        .map(|r| r.intentions)
        .map_err(|e| CortexError::Parse(e.to_string()))
}

/// Parse the envelope printed by `claude -p --output-format json`.
/// Tokens = input + output + cache creation + one tenth of cache reads
/// (cache reads are cheap, they must not look free either).
pub fn parse_cli_output(stdout: &str) -> Result<Thought, CortexError> {
    let v: serde_json::Value =
        serde_json::from_str(stdout).map_err(|e| CortexError::Parse(e.to_string()))?;
    let result = v["result"].as_str().unwrap_or_default();
    if v["is_error"].as_bool().unwrap_or(false) {
        return Err(CortexError::Api(result.to_owned()));
    }
    let u = &v["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let tokens_used = n("input_tokens")
        + n("output_tokens")
        + n("cache_creation_input_tokens")
        + n("cache_read_input_tokens") / 10;
    Ok(Thought {
        intentions: parse_intentions(result)?,
        tokens_used,
    })
}

/// Runs the `claude` CLI headless: the card goes in on stdin.
pub struct ClaudeCli {
    command: String,
    args: Vec<String>,
}

impl ClaudeCli {
    /// `system_prompt` is the persona; tools are disabled and nothing is
    /// persisted, so a wake is a pure text-in, text-out call.
    pub fn new(command: impl Into<String>, system_prompt: &str) -> Self {
        let args = [
            "-p",
            "--output-format",
            "json",
            "--tools",
            "",
            "--no-session-persistence",
            "--system-prompt",
            system_prompt,
        ]
        .map(String::from)
        .to_vec();
        Self {
            command: command.into(),
            args,
        }
    }
}

impl Cortex for ClaudeCli {
    fn think(&self, card: &str) -> Result<Thought, CortexError> {
        let mut child = Command::new(&self.command)
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| CortexError::Spawn(e.to_string()))?;
        child
            .stdin
            .take()
            .ok_or_else(|| CortexError::Spawn("no stdin".into()))?
            .write_all(card.as_bytes())
            .map_err(|e| CortexError::Spawn(e.to_string()))?;
        let out = child
            .wait_with_output()
            .map_err(|e| CortexError::Spawn(e.to_string()))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() && stdout.trim().is_empty() {
            return Err(CortexError::Exit(
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ));
        }
        parse_cli_output(&stdout)
    }
}

/// Scripted cortex for tests and simulations.
pub struct FakeCortex {
    queue: Mutex<VecDeque<Result<Thought, String>>>,
    fallback: Option<Thought>,
    calls: Mutex<u32>,
    last_card: Mutex<Option<String>>,
}

impl FakeCortex {
    /// Replies from the queue in order, then fails with an error.
    pub fn scripted(replies: Vec<Result<Thought, String>>) -> Self {
        Self {
            queue: Mutex::new(replies.into()),
            fallback: None,
            calls: Mutex::new(0),
            last_card: Mutex::new(None),
        }
    }

    /// Always returns the same thought.
    pub fn repeating(thought: Thought) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            fallback: Some(thought),
            calls: Mutex::new(0),
            last_card: Mutex::new(None),
        }
    }

    pub fn calls(&self) -> u32 {
        *self.calls.lock().unwrap()
    }

    /// The last card the cortex was given (what the model would have seen).
    pub fn last_card(&self) -> Option<String> {
        self.last_card.lock().unwrap().clone()
    }
}

impl Cortex for FakeCortex {
    fn think(&self, card: &str) -> Result<Thought, CortexError> {
        *self.calls.lock().unwrap() += 1;
        *self.last_card.lock().unwrap() = Some(card.to_owned());
        match self.queue.lock().unwrap().pop_front() {
            Some(Ok(t)) => Ok(t),
            Some(Err(e)) => Err(CortexError::Api(e)),
            None => self
                .fallback
                .clone()
                .ok_or_else(|| CortexError::Api("script exhausted".into())),
        }
    }
}
