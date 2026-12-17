use kallisto_channels::hub::{origin_allowed, Hub};
use kallisto_channels::telegram::*;
use serde_json::json;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;

#[test]
fn parses_updates_and_computes_the_next_offset() {
    let v = json!({"ok":true,"result":[
        {"update_id":10,"message":{"chat":{"id":42},"text":"salut"}},
        {"update_id":11,"edited_message":{"chat":{"id":42},"text":"x"}},
        {"update_id":12,"message":{"chat":{"id":43},"text":"/stop"}}
    ]});
    let (msgs, next) = parse_updates(&v);
    assert_eq!(
        msgs,
        vec![
            Incoming {
                chat_id: 42,
                text: "salut".into()
            },
            Incoming {
                chat_id: 43,
                text: "/stop".into()
            }
        ]
    );
    assert_eq!(next, Some(13));
    assert_eq!(
        parse_updates(&json!({"ok":true,"result":[]})),
        (vec![], None)
    );
}

#[test]
fn classifies_commands_and_checks_the_chat() {
    assert_eq!(classify("/stop"), Command::Stop);
    assert_eq!(classify(" /resume "), Command::Resume);
    assert_eq!(classify("/status"), Command::Status);
    assert_eq!(classify("bonjour"), Command::Say("bonjour".into()));
    assert!(is_authorized(42, 42));
    assert!(
        !is_authorized(43, 42),
        "strangers cannot stop or talk to her"
    );
}

#[test]
fn errors_never_contain_the_bot_token() {
    let t = Telegram::new("123:SECRET");
    let scrubbed = t.scrub("failed GET https://api.telegram.org/bot123:SECRET/getUpdates");
    assert!(!scrubbed.contains("SECRET"));
    assert!(scrubbed.contains("bot***"));
}

#[test]
fn hub_broadcasts_to_a_connected_body() {
    let hub = Hub::start("127.0.0.1:0").unwrap();
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{}", hub.port())).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while hub.client_count() == 0 {
        assert!(Instant::now() < deadline, "client never registered");
        std::thread::sleep(Duration::from_millis(10));
    }
    hub.broadcast(r#"{"kind":"bubble","text":"coucou"}"#);
    let msg = ws.read().unwrap();
    assert_eq!(
        msg.into_text().unwrap(),
        r#"{"kind":"bubble","text":"coucou"}"#
    );
}

#[test]
fn hub_forgets_disconnected_bodies() {
    let hub = Hub::start("127.0.0.1:0").unwrap();
    {
        let (_ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{}", hub.port())).unwrap();
        while hub.client_count() == 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    // The socket is closed; a few broadcasts later the client is dropped.
    let deadline = Instant::now() + Duration::from_secs(3);
    while hub.client_count() > 0 {
        assert!(Instant::now() < deadline, "dead client never dropped");
        hub.broadcast("{}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn connect_with_origin(port: u16, origin: &str) -> Result<(), tungstenite::Error> {
    let mut req = format!("ws://127.0.0.1:{port}")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert("Origin", origin.parse().unwrap());
    tungstenite::connect(req).map(|_| ())
}

#[test]
fn only_the_tauri_origin_or_no_origin_may_listen() {
    assert!(origin_allowed(None, &[]));
    assert!(origin_allowed(Some("tauri://localhost"), &[]));
    assert!(origin_allowed(Some("http://tauri.localhost"), &[]));
    assert!(!origin_allowed(Some("https://evil.example"), &[]));
    assert!(!origin_allowed(Some("null"), &[]));
    assert!(origin_allowed(
        Some("http://dev.local:1420"),
        &["http://dev.local:1420".to_string()]
    ));
}

#[test]
fn a_web_page_cannot_open_the_websocket_but_the_body_can() {
    let hub = Hub::start("127.0.0.1:0").unwrap();
    assert!(connect_with_origin(hub.port(), "https://evil.example").is_err());
    assert!(connect_with_origin(hub.port(), "http://tauri.localhost").is_ok());
}
