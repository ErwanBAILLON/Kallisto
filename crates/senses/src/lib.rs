//! Pure sensing logic: parse what the outside world says and decide whether
//! it is news. The senses service does the polling and posts to the brain.
//! The first observation of each watcher only primes it (no alert at boot).

use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub id: u64,
    pub conclusion: String,
    pub title: String,
}

/// Latest run from Gitea's `GET /repos/{owner}/{repo}/actions/runs?limit=1`.
pub fn parse_latest_run(v: &Value) -> Option<Run> {
    let r = v["workflow_runs"].as_array()?.first()?;
    Some(Run {
        id: r["id"].as_u64()?,
        conclusion: r["conclusion"].as_str().unwrap_or("").to_owned(),
        title: r["display_title"]
            .as_str()
            .or(r["name"].as_str())
            .unwrap_or("?")
            .to_owned(),
    })
}

#[derive(Default)]
pub struct CiWatch {
    primed: bool,
    last: u64,
}

impl CiWatch {
    /// A message the first time a run is seen failing, never for the first
    /// observation after start and never twice for the same run.
    pub fn observe(&mut self, repo: &str, run: &Run) -> Option<String> {
        let first = !self.primed;
        let fresh = run.id != self.last;
        self.primed = true;
        self.last = run.id;
        if first || !fresh || run.conclusion != "failure" {
            return None;
        }
        Some(format!("{repo}: {}", run.title))
    }
}

const BAD_WAITING: [&str; 4] = [
    "CrashLoopBackOff",
    "ImagePullBackOff",
    "ErrImagePull",
    "CreateContainerConfigError",
];

/// Unhealthy pods from `kubectl get pods -A -o json`, as "ns/name: reason".
pub fn parse_unhealthy_pods(v: &Value) -> Vec<String> {
    let mut out = vec![];
    for pod in v["items"].as_array().into_iter().flatten() {
        let name = format!(
            "{}/{}",
            pod["metadata"]["namespace"].as_str().unwrap_or("?"),
            pod["metadata"]["name"].as_str().unwrap_or("?")
        );
        let phase = pod["status"]["phase"].as_str().unwrap_or("");
        let waiting = pod["status"]["containerStatuses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["state"]["waiting"]["reason"].as_str())
            .find(|r| BAD_WAITING.contains(r));
        if let Some(reason) = waiting {
            out.push(format!("{name}: {reason}"));
        } else if phase != "Running" && phase != "Succeeded" {
            out.push(format!("{name}: {phase}"));
        }
    }
    out.sort();
    out
}

#[derive(Default)]
pub struct PodWatch {
    primed: bool,
    seen: HashSet<String>,
}

impl PodWatch {
    /// A message when pods that were not unhealthy before now are.
    pub fn observe(&mut self, unhealthy: Vec<String>) -> Option<String> {
        let now: HashSet<String> = unhealthy.into_iter().collect();
        let mut fresh: Vec<&String> = now.difference(&self.seen).collect();
        fresh.sort();
        let msg = (self.primed && !fresh.is_empty()).then(|| {
            let shown: Vec<&str> = fresh.iter().take(3).map(|s| s.as_str()).collect();
            format!("{} pod(s) en difficulte: {}", fresh.len(), shown.join(", "))
        });
        self.primed = true;
        self.seen = now;
        msg
    }
}

/// Seconds since the last keyboard or mouse input (Windows only).
#[cfg(windows)]
pub fn idle_secs() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a valid, correctly sized LASTINPUTINFO.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

#[cfg(not(windows))]
pub fn idle_secs() -> Option<u64> {
    None
}
