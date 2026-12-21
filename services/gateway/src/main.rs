//! kallisto-gateway: Telegram in and out, and the WebSocket hub the body
//! listens to. It is the only service that talks to the outside world.
use kallisto_api::clients::HttpBrain;
use kallisto_api::config::env_or;
use kallisto_api::handlers::{gateway_handler, Send2};
use kallisto_api::server::serve;
use kallisto_channels::hub::Hub;
use kallisto_channels::telegram::{handle_updates, Brain, Telegram};
use serde_json::json;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

struct BrainBridge(HttpBrain);

impl Brain for BrainBridge {
    fn say(&self, text: &str) -> Result<(), String> {
        self.0
            .event("user_message", text)
            .map_err(|e| e.to_string())
    }
    fn set_paused(&self, paused: bool) -> Result<(), String> {
        self.0.set_paused(paused).map_err(|e| e.to_string())
    }
    fn status_line(&self) -> Result<String, String> {
        let s = self.0.status().map_err(|e| e.to_string())?;
        Ok(format!(
            "energie {:.0}, {}, pause: {}",
            s["energy"].as_f64().unwrap_or(0.0),
            s["vitality"],
            s["paused"]
        ))
    }
}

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
    let telegram = (!token.is_empty() && chat.is_some()).then(|| {
        let api = env_or("KALLISTO_TELEGRAM_API", "");
        let tg = if api.is_empty() {
            Telegram::new(token)
        } else {
            Telegram::with_api(token, &api).expect("gateway: KALLISTO_TELEGRAM_API")
        };
        Arc::new(tg)
    });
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
        match tg.get_me() {
            Ok(name) => eprintln!("kallisto-gateway: Telegram connected as @{name}"),
            Err(e) => eprintln!(
                "kallisto-gateway: Telegram token refused ({e}); check KALLISTO_TELEGRAM_TOKEN"
            ),
        }
        let bridge = BrainBridge(HttpBrain::new(&brain_url));
        let mut offset = None;
        loop {
            match tg.get_updates(offset, 25) {
                Ok(v) => offset = handle_updates(&tg, allowed, &bridge, &v).or(offset),
                Err(e) => {
                    if e.contains("409") {
                        eprintln!("kallisto-gateway: Telegram 409: another program is polling this bot; use a dedicated bot");
                    } else {
                        eprintln!("kallisto-gateway: telegram error: {e}");
                    }
                    thread::sleep(Duration::from_secs(5));
                }
            }
        }
    }
    loop {
        thread::park();
    }
}
