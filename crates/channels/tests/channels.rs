use kallisto_channels::hub::{origin_allowed, parse_say, Hub, MAX_SAY_CHARS};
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

fn open(
    port: u16,
    origin: Option<&str>,
) -> tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>> {
    let mut req = format!("ws://127.0.0.1:{port}")
        .into_client_request()
        .unwrap();
    if let Some(o) = origin {
        req.headers_mut().insert("Origin", o.parse().unwrap());
    }
    tungstenite::connect(req).unwrap().0
}

fn recorder() -> (
    kallisto_channels::hub::Inbound,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let g = got.clone();
    (
        std::sync::Arc::new(move |t: &str| g.lock().unwrap().push(t.to_owned())),
        got,
    )
}

fn wait_for(got: &std::sync::Arc<std::sync::Mutex<Vec<String>>>, n: usize) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while got.lock().unwrap().len() < n {
        assert!(
            Instant::now() < deadline,
            "expected {n} messages, got {:?}",
            got.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn say_messages_are_parsed_strictly() {
    assert_eq!(
        parse_say(r#"{"kind":"say","text":"  salut  "}"#),
        Some("salut".into())
    );
    assert_eq!(parse_say(r#"{"kind":"say","text":"   "}"#), None);
    assert_eq!(parse_say(r#"{"kind":"bubble","text":"x"}"#), None);
    assert_eq!(parse_say(r#"{"kind":"say"}"#), None);
    assert_eq!(parse_say("not json"), None);
    let long = format!(
        r#"{{"kind":"say","text":"{}"}}"#,
        "é".repeat(MAX_SAY_CHARS + 50)
    );
    assert_eq!(parse_say(&long).unwrap().chars().count(), MAX_SAY_CHARS);
}

#[test]
fn the_body_can_speak_to_her_through_the_hub() {
    let (handler, got) = recorder();
    let hub = Hub::start_with("127.0.0.1:0", Some(handler)).unwrap();
    let mut ws = open(hub.port(), Some("http://tauri.localhost"));
    ws.send(tungstenite::Message::Text(
        r#"{"kind":"say","text":"bonjour"}"#.into(),
    ))
    .unwrap();
    wait_for(&got, 1);
    assert_eq!(got.lock().unwrap()[0], "bonjour");
    // and it still hears her back
    while hub.client_count() == 0 {
        std::thread::sleep(Duration::from_millis(10));
    }
    hub.broadcast(r#"{"kind":"bubble","text":"coucou"}"#);
    assert_eq!(
        ws.read().unwrap().into_text().unwrap(),
        r#"{"kind":"bubble","text":"coucou"}"#
    );
}

#[test]
fn a_client_without_origin_can_listen_but_never_speak() {
    let (handler, got) = recorder();
    let hub = Hub::start_with("127.0.0.1:0", Some(handler)).unwrap();
    let mut ws = open(hub.port(), None);
    ws.send(tungstenite::Message::Text(
        r#"{"kind":"say","text":"injected"}"#.into(),
    ))
    .unwrap();
    // a speaking client afterwards proves the first message was really dropped, not just slow
    let mut body = open(hub.port(), Some("tauri://localhost"));
    body.send(tungstenite::Message::Text(
        r#"{"kind":"say","text":"real"}"#.into(),
    ))
    .unwrap();
    wait_for(&got, 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*got.lock().unwrap(), vec!["real".to_string()]);
}

#[test]
fn typing_is_rate_limited_and_oversized_frames_are_refused() {
    let (handler, got) = recorder();
    let hub = Hub::start_with("127.0.0.1:0", Some(handler)).unwrap();
    let mut ws = open(hub.port(), Some("tauri://localhost"));
    for i in 0..5 {
        ws.send(tungstenite::Message::Text(format!(
            r#"{{"kind":"say","text":"m{i}"}}"#
        )))
        .unwrap();
    }
    wait_for(&got, 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        got.lock().unwrap().len(),
        1,
        "a burst must be cut to one message"
    );
    // a 1 MB frame must not be accepted or buffered (wait out the rate limit so it cannot hide this)
    std::thread::sleep(Duration::from_millis(1000));
    let big = "x".repeat(1_000_000);
    let _ = ws.send(tungstenite::Message::Text(format!(
        r#"{{"kind":"say","text":"{big}"}}"#
    )));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(got.lock().unwrap().len(), 1);
}
