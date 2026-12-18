//! kallisto-brain: the engine (drives, energy, scheduling). It owns no
//! state of its own beyond RAM: memory, policy and cortex are services.
use kallisto_api::clients::{HttpCortex, HttpGateway, HttpHands, HttpMemory, HttpPolicy};
use kallisto_api::config::{blacklist_from_env, env_or, wait_healthy};
use kallisto_api::handlers::{brain_handler, system_clock, Deliver};
use kallisto_api::server::serve;
use kallisto_core::engine::local_now;
use kallisto_core::{Config, Engine, Outgoing};
use std::sync::Arc;
use std::time::Duration;

fn main() {
    let bind = env_or("KALLISTO_BRAIN_BIND", "127.0.0.1:7100");
    let memory = env_or("KALLISTO_MEMORY_URL", "http://127.0.0.1:7102");
    let policy = env_or("KALLISTO_POLICY_URL", "http://127.0.0.1:7101");
    let cortex = env_or("KALLISTO_CORTEX_URL", "http://127.0.0.1:7103");
    let gateway = env_or("KALLISTO_GATEWAY_URL", "http://127.0.0.1:7105");
    let hands = env_or("KALLISTO_HANDS_URL", "http://127.0.0.1:7104");

    // The cortex is only needed at wake time; the others are needed now.
    for (name, url) in [
        ("memory", &memory),
        ("policy", &policy),
        ("gateway", &gateway),
    ] {
        if !wait_healthy(url, 60) {
            eprintln!("kallisto-brain: {name} not reachable at {url}");
            std::process::exit(1);
        }
    }
    let mut engine = Engine::new(
        HttpCortex::new(&cortex, Duration::from_secs(180)),
        HttpMemory::new(&memory),
        HttpPolicy::new(&policy),
        Config::default(),
        local_now(),
    )
    .expect("brain: cannot start the engine");
    engine.set_blacklist(blacklist_from_env());
    // Hands are optional: without them she can look and talk, never act.
    if wait_healthy(&hands, 15) {
        engine.set_hands(Box::new(HttpHands::new(&hands)));
    } else {
        eprintln!("kallisto-brain: hands not reachable at {hands}, running without hands");
    }

    let gw = HttpGateway::new(&gateway);
    let deliver: Deliver = Arc::new(move |o: &Outgoing| {
        let (channel, text) = match o {
            Outgoing::Bubble(t) => ("bubble", t),
            Outgoing::Telegram(t) => ("telegram", t),
        };
        if let Err(e) = gw.deliver(channel, text) {
            eprintln!("kallisto-brain: delivery failed: {e}");
        }
    });
    let h =
        serve(&bind, brain_handler(engine, deliver, system_clock())).expect("brain: cannot bind");
    eprintln!("kallisto-brain listening on {}", h.url());
    loop {
        std::thread::park();
    }
}
