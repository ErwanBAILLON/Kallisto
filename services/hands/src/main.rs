//! kallisto-hands: presses the keys. Dry run unless `KALLISTO_HANDS=live`
//! (Windows only); disabled by the policy unless `KALLISTO_ACT=on`.
use kallisto_api::config::{act_policy_from_env, env_or, home_dir};
use kallisto_api::handlers::{hands_handler, system_clock};
use kallisto_api::server::serve;
#[cfg(not(windows))]
use kallisto_hands::DryRun;
use kallisto_hands::Hands;
#[cfg(windows)]
use kallisto_hands::Observe;
#[cfg(not(windows))]
use kallisto_policy::Focus;

/// Dry-run only (not on Windows, where the dry run observes the real desktop): `KALLISTO_FAKE_FOCUS="app|title"` pretends that window has the
/// focus, so the whole stack can be smoke-tested without a desktop.
#[cfg(not(windows))]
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
    eprintln!(
        "kallisto-hands: acting {}, {} desktop, kill file {}",
        if cfg.enabled { "ON" } else { "off" },
        if live {
            "LIVE"
        } else if cfg!(windows) {
            "observe-only (real windows, nothing sent)"
        } else {
            "dry-run"
        },
        kill_file.display()
    );
    let handle = if live {
        #[cfg(windows)]
        {
            let hands = Hands::new(kallisto_hands::windows::WindowsDesktop, cfg, kill_file);
            serve(&bind, hands_handler(hands, system_clock()))
        }
        #[cfg(not(windows))]
        {
            eprintln!("kallisto-hands: live hands only exist on Windows, staying in dry run");
            serve(
                &bind,
                hands_handler(
                    Hands::new(DryRun::new(fake_focus()), cfg, kill_file),
                    system_clock(),
                ),
            )
        }
    } else {
        // Dry run on Windows still looks at the real windows (and sends nothing).
        #[cfg(windows)]
        {
            serve(
                &bind,
                hands_handler(
                    Hands::new(
                        Observe::new(kallisto_hands::windows::WindowsDesktop),
                        cfg,
                        kill_file,
                    ),
                    system_clock(),
                ),
            )
        }
        #[cfg(not(windows))]
        {
            serve(
                &bind,
                hands_handler(
                    Hands::new(DryRun::new(fake_focus()), cfg, kill_file),
                    system_clock(),
                ),
            )
        }
    }
    .expect("hands: cannot bind");
    eprintln!("kallisto-hands listening on {}", handle.url());
    loop {
        std::thread::park();
    }
}
