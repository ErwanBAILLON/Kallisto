//! kallisto-gateway: Telegram in and out, and the WebSocket hub the body
//! listens to. It is the only service that talks to the outside world.
use kallisto_api::clients::HttpBrain;
use kallisto_api::config::env_or;
use kallisto_api::handlers::{gateway_handler, Send2};
use kallisto_api::server::serve;
use kallisto_channels::hub::Hub;
use kallisto_channels::telegram::{classify, is_authorized, parse_updates, Command, Telegram};
use serde_json::json;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

fn main() {
    let bind = env_or("KALLISTO_GATEWAY_BIND", "127.0.0.1:7105");
    let ws_bind = env_or("KALLISTO_WS_BIND", "127.0.0.1:7777");
    let brain_url = env_or("KALLISTO_BRAIN_URL", "http://127.0.0.1:7100");
    let token = env_or("KALLISTO_TELEGRAM_TOKEN", "");
    let chat: Option<i64> = env_or("KALLISTO_TELEGRAM_CHAT", "").parse().ok();

    // What the user types in the body reaches her exactly like a Telegram message.
    let inbound: kallisto_channels::hub::Inbound = {
        let brain_url = brain_url.clone();
        Arc::new(move |text: &str| {
            if let Err(e) = HttpBrain::new(&brain_url).event("user_message", text) {
                eprintln!("kallisto-gateway: brain error: {e}");
            }
        })
    };
    let hub = Arc::new(
        Hub::start_with(&ws_bind, Some(inbound)).expect("gateway: cannot bind the WebSocket hub"),
    );
    let telegram = (!token.is_empty() && chat.is_some()).then(|| Arc::new(Telegram::new(token)));
    if telegram.is_none() {
        eprintln!("kallisto-gateway: Telegram disabled (set KALLISTO_TELEGRAM_TOKEN and KALLISTO_TELEGRAM_CHAT)");
    }

    // Delivery: bubbles go to the body; with no body connected, fall back to Telegram.
    let send: Send2 = {
        let (hub, tg) = (hub.clone(), telegram.clone());
        Arc::new(move |channel: &str, text: &str| {
            if channel == "bubble" && hub.client_count() > 0 {
                hub.broadcast(&json!({ "kind": "bubble", "text": text }).to_string());
                return Ok(());
            }
            match (&tg, chat) {
                (Some(t), Some(c)) => t.send(c, text),
                _ => Err("no channel available".into()),
            }
        })
    };
    let h = serve(&bind, gateway_handler(send)).expect("gateway: cannot bind");
    eprintln!(
        "kallisto-gateway listening on {} (ws on port {})",
        h.url(),
        hub.port()
    );

    // State pump: the body shows energy and sleepiness.
    {
        let (hub, brain_url) = (hub.clone(), brain_url.clone());
        thread::spawn(move || loop {
            if let Ok(s) = HttpBrain::new(&brain_url).status() {
                hub.broadcast(
                    &json!({ "kind": "state", "vitality": s["vitality"], "energy": s["energy"], "paused": s["paused"] })
                        .to_string(),
                );
            }
            thread::sleep(Duration::from_secs(30));
        });
    }

    // Telegram long polling.
    if let (Some(tg), Some(allowed)) = (telegram, chat) {
        let mut offset = None;
        loop {
            let brain = HttpBrain::new(&brain_url);
            match tg.get_updates(offset, 25) {
                Ok(v) => {
                    let (msgs, next) = parse_updates(&v);
                    offset = next.or(offset);
                    for m in msgs
                        .into_iter()
                        .filter(|m| is_authorized(m.chat_id, allowed))
                    {
                        let reply = match classify(&m.text) {
                            Command::Stop => brain
                                .set_paused(true)
                                .map(|_| "Je me mets en pause.".to_string()),
                            Command::Resume => {
                                brain.set_paused(false).map(|_| "Je reprends.".to_string())
                            }
                            Command::Status => brain.status().map(|s| {
                                format!(
                                    "energie {:.0}, {}, pause: {}",
                                    s["energy"].as_f64().unwrap_or(0.0),
                                    s["vitality"],
                                    s["paused"]
                                )
                            }),
                            Command::Say(text) => {
                                brain.event("user_message", &text).map(|_| String::new())
                            }
                        };
                        match reply {
                            Ok(t) if !t.is_empty() => {
                                let _ = tg.send(allowed, &t);
                            }
                            Ok(_) => {}
                            Err(e) => eprintln!("kallisto-gateway: brain error: {e}"),
                        }
                    }
                }
                Err(e) => {
                    eprintln!("kallisto-gateway: telegram error: {e}");
                    thread::sleep(Duration::from_secs(5));
                }
            }
        }
    }
    loop {
        thread::park();
    }
}
