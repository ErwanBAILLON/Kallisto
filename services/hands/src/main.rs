//! kallisto-hands: presses the keys. Dry run unless `KALLISTO_HANDS=live`
//! (Windows only); disabled by the policy unless `KALLISTO_ACT=on`.
//!
//! Dry run on Windows reads the REAL foreground window and sends nothing
//! (`KALLISTO_FAKE_FOCUS` replaces it with a pretend window, for smoke tests).
use kallisto_api::config::{act_policy_from_env, env_or, home_dir};
use kallisto_api::handlers::{hands_handler, system_clock};
use kallisto_api::server::serve;
use kallisto_hands::{DryRun, Hands};
use kallisto_policy::Focus;

/// `KALLISTO_FAKE_FOCUS="app|title"` pretends that window has the focus, so
/// the whole stack can be smoke-tested without a desktop.
fn fake_focus() -> Option<Focus> {
    let v = env_or("KALLISTO_FAKE_FOCUS", "");
    let (app, title) = v.split_once('|')?;
    Some(Focus {
        app: app.into(),
        title: title.into(),
    })
}

fn main() {
    let bind = env_or("KALLISTO_HANDS_BIND", "127.0.0.1:7104");
    let kill_file = home_dir().join("KILL");
    let cfg = act_policy_from_env();
    let live = env_or("KALLISTO_HANDS", "dry") == "live";
    let fake = fake_focus();
    let mode = if live && cfg!(windows) {
        "LIVE"
    } else if fake.is_none() && cfg!(windows) {
        "observe-only (real windows, nothing sent)"
    } else {
        "dry-run"
    };
    eprintln!(
        "kallisto-hands: acting {}, {mode} desktop, kill file {}",
        if cfg.enabled { "ON" } else { "off" },
        kill_file.display()
    );
    #[cfg(windows)]
    let served = if live {
        let hands = Hands::new(kallisto_hands::windows::WindowsDesktop, cfg, kill_file);
        serve(&bind, hands_handler(hands, system_clock()))
    } else if fake.is_none() {
        let hands = Hands::new(
            kallisto_hands::Observe::new(kallisto_hands::windows::WindowsDesktop),
            cfg,
            kill_file,
        );
        serve(&bind, hands_handler(hands, system_clock()))
    } else {
        let hands = Hands::new(DryRun::new(fake), cfg, kill_file);
        serve(&bind, hands_handler(hands, system_clock()))
    };
    #[cfg(not(windows))]
    let served = {
        if live {
            eprintln!("kallisto-hands: live hands only exist on Windows, staying in dry run");
        }
        let hands = Hands::new(DryRun::new(fake), cfg, kill_file);
        serve(&bind, hands_handler(hands, system_clock()))
    };
    let handle = served.expect("hands: cannot bind");
    eprintln!("kallisto-hands listening on {}", handle.url());
    loop {
        std::thread::park();
    }
}
