//! kallisto-senses: samples the world and posts events to the brain.
use kallisto_api::clients::HttpBrain;
use kallisto_api::config::env_or;
use kallisto_senses::{idle_secs, parse_latest_run, parse_unhealthy_pods, CiWatch, PodWatch};
use std::collections::HashMap;
use std::process::Command;
use std::thread;
use std::time::Duration;

fn every(secs: u64, mut f: impl FnMut() + Send + 'static) {
    thread::spawn(move || loop {
        f();
        thread::sleep(Duration::from_secs(secs));
    });
}

/// The window that has the focus (Windows only; unknown elsewhere).
#[cfg(windows)]
fn foreground() -> Option<kallisto_policy::Focus> {
    use kallisto_hands::Desktop;
    kallisto_hands::windows::WindowsDesktop.focus()
}

#[cfg(not(windows))]
fn foreground() -> Option<kallisto_policy::Focus> {
    None
}

fn main() {
    let brain_url = env_or("KALLISTO_BRAIN_URL", "http://127.0.0.1:7100");

    let url = brain_url.clone();
    every(60, move || {
        if let Err(e) = HttpBrain::new(&url).event("tick", "") {
            eprintln!("kallisto-senses: tick not delivered: {e}");
        }
    });

    let url = brain_url.clone();
    every(15, move || {
        if let Some(idle) = idle_secs() {
            let focus = foreground();
            let _ = HttpBrain::new(&url).presence_with_focus(idle < 300, idle < 10, focus.as_ref());
        }
    });

    let (gitea, gitea_token, repos) = (
        env_or("KALLISTO_GITEA_URL", ""),
        env_or("KALLISTO_GITEA_TOKEN", ""),
        env_or("KALLISTO_GITEA_REPOS", ""),
    );
    if !gitea.is_empty() && !repos.is_empty() {
        let url = brain_url.clone();
        let mut watches: HashMap<String, CiWatch> = HashMap::new();
        every(120, move || {
            for repo in repos.split(',').map(str::trim).filter(|r| !r.is_empty()) {
                let endpoint = format!(
                    "{}/api/v1/repos/{repo}/actions/runs?limit=1",
                    gitea.trim_end_matches('/')
                );
                let answer = ureq::get(&endpoint)
                    .set("Authorization", &format!("token {gitea_token}"))
                    .timeout(Duration::from_secs(10))
                    .call()
                    .ok()
                    .and_then(|r| r.into_string().ok())
                    .and_then(|t| serde_json::from_str(&t).ok());
                if let Some(run) = answer.as_ref().and_then(parse_latest_run) {
                    if let Some(msg) = watches
                        .entry(repo.to_owned())
                        .or_default()
                        .observe(repo, &run)
                    {
                        let _ = HttpBrain::new(&url).event("ci_failed", &msg);
                    }
                }
            }
        });
    }

    if env_or("KALLISTO_KUBECTL", "kubectl") != "off" {
        let (url, kubectl) = (brain_url.clone(), env_or("KALLISTO_KUBECTL", "kubectl"));
        let mut watch = PodWatch::default();
        every(300, move || {
            let out = Command::new(&kubectl)
                .args(["get", "pods", "-A", "-o", "json"])
                .output();
            if let Ok(o) = &out {
                if let Ok(v) = serde_json::from_slice(&o.stdout) {
                    if let Some(msg) = watch.observe(parse_unhealthy_pods(&v)) {
                        let _ = HttpBrain::new(&url).event("alert", &msg);
                    }
                }
            }
        });
    }

    eprintln!("kallisto-senses running");
    loop {
        thread::park();
    }
}
