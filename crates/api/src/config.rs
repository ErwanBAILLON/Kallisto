use kallisto_policy::{ActPolicy, Blacklist};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

/// Where Kallisto keeps its memory: `KALLISTO_HOME`, else `~/.kallisto`.
pub fn home_dir() -> PathBuf {
    if let Ok(p) = std::env::var("KALLISTO_HOME") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join(".kallisto")
}

/// Block until `GET {base}/healthz` answers, or `secs` pass.
pub fn wait_healthy(base: &str, secs: u64) -> bool {
    let http = crate::http::Http::new(base, Duration::from_secs(2));
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if http.get("/healthz").is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// The user's blacklist entries from `KALLISTO_BLACKLIST` (comma separated).
pub fn blacklist_from_env() -> Blacklist {
    Blacklist::with_extra(
        env_or("KALLISTO_BLACKLIST", "")
            .split(',')
            .map(str::to_owned),
    )
}

/// Acting is off unless `KALLISTO_ACT=on`. The policy, the hands and the
/// brain (for the card) all read the same variables.
pub fn act_policy_from_env() -> ActPolicy {
    let mut cfg = ActPolicy::default();
    let apps = env_or("KALLISTO_ACT_APPS", "");
    if !apps.is_empty() {
        cfg.allowed_apps = apps
            .split(',')
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty())
            .collect();
    }
    ActPolicy {
        allowed_apps: cfg.allowed_apps,
        enabled: env_or("KALLISTO_ACT", "off") == "on",
        blacklist: blacklist_from_env(),
        ..ActPolicy::default()
    }
}
