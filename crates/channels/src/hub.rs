use std::io;
use std::net::TcpListener;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::Message;

/// Longest text the user may type to her through the body.
pub const MAX_SAY_CHARS: usize = 500;
/// Smallest gap between two typed messages from one connection.
const MIN_SAY_GAP: Duration = Duration::from_millis(800);

/// Called with the text the user typed into the body.
pub type Inbound = Arc<dyn Fn(&str) + Send + Sync>;

/// `{"kind":"say","text":"..."}` -> the trimmed text, capped. Anything else
/// (other kinds, empty text, not JSON) is ignored.
pub fn parse_say(raw: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    if v["kind"] != "say" {
        return None;
    }
    let text: String = v["text"]
        .as_str()?
        .trim()
        .chars()
        .take(MAX_SAY_CHARS)
        .collect();
    (!text.is_empty()).then_some(text)
}

/// Origins a browser may present when it is the Tauri body. A web page on
/// the open internet presents its own origin and is refused (cross-site
/// WebSocket hijacking). Clients with no Origin header are not browsers.
const TAURI_ORIGINS: [&str; 3] = [
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

pub fn origin_allowed(origin: Option<&str>, extra: &[String]) -> bool {
    match origin {
        None => true,
        Some(o) => TAURI_ORIGINS.contains(&o) || extra.iter().any(|e| e == o),
    }
}

fn extra_origins() -> Vec<String> {
    std::env::var("KALLISTO_WS_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The WebSocket hub: the body connects, listens, and (only when it presents
/// a real Tauri origin) may send what the user typed.
pub struct Hub {
    clients: Arc<Mutex<Vec<mpsc::Sender<String>>>>,
    port: u16,
}

impl Hub {
    pub fn start(bind: &str) -> io::Result<Self> {
        Self::start_with(bind, None)
    }

    /// Like `start`, with a handler for what the user types in the body.
    /// A client with no Origin header can listen but never speak: any local
    /// process could otherwise put words in the user's mouth without a token.
    pub fn start_with(bind: &str, inbound: Option<Inbound>) -> io::Result<Self> {
        let listener = TcpListener::bind(bind)?;
        let port = listener.local_addr()?.port();
        let clients: Arc<Mutex<Vec<mpsc::Sender<String>>>> = Arc::new(Mutex::new(vec![]));
        let registry = clients.clone();
        let extra = extra_origins();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let registry = registry.clone();
                let extra = extra.clone();
                let inbound = inbound.clone();
                thread::spawn(move || {
                    let mut can_speak = false;
                    let check = |req: &Request,
                                 resp: Response|
                     -> Result<Response, ErrorResponse> {
                        let origin = req.headers().get("Origin").and_then(|v| v.to_str().ok());
                        if origin_allowed(origin, &extra) {
                            can_speak = origin.is_some();
                            Ok(resp)
                        } else {
                            eprintln!("kallisto-gateway: websocket refused for origin {origin:?}");
                            Err(tungstenite::http::Response::builder()
                                .status(403)
                                .body(Some("origin not allowed".to_owned()))
                                .unwrap())
                        }
                    };
                    let config = WebSocketConfig {
                        max_message_size: Some(4096),
                        max_frame_size: Some(4096),
                        ..WebSocketConfig::default()
                    };
                    let Ok(mut ws) =
                        tungstenite::accept_hdr_with_config(stream, check, Some(config))
                    else {
                        return;
                    };
                    let _ = ws
                        .get_ref()
                        .set_read_timeout(Some(Duration::from_millis(100)));
                    let (tx, rx) = mpsc::channel::<String>();
                    registry.lock().unwrap().push(tx);
                    let mut last_say: Option<Instant> = None;
                    loop {
                        loop {
                            match rx.try_recv() {
                                Ok(msg) => {
                                    if let Err(e) = ws.send(Message::Text(msg)) {
                                        eprintln!("kallisto-gateway: body left (send: {e})");
                                        return;
                                    }
                                }
                                Err(mpsc::TryRecvError::Empty) => break,
                                Err(mpsc::TryRecvError::Disconnected) => return,
                            }
                        }
                        match ws.read() {
                            Ok(Message::Text(raw)) => {
                                let fast = last_say.is_some_and(|t| t.elapsed() < MIN_SAY_GAP);
                                if let (true, false, Some(handler), Some(text)) =
                                    (can_speak, fast, inbound.as_ref(), parse_say(&raw))
                                {
                                    last_say = Some(Instant::now());
                                    handler(&text);
                                }
                            }
                            Ok(Message::Close(_)) => {
                                eprintln!("kallisto-gateway: body left (closed)");
                                return;
                            }
                            Ok(_) => {}
                            Err(tungstenite::Error::Io(e))
                                if matches!(
                                    e.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                                ) => {}
                            Err(e) => {
                                eprintln!("kallisto-gateway: body left (read: {e})");
                                return;
                            }
                        }
                    }
                });
            }
        });
        Ok(Self { clients, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn client_count(&self) -> usize {
        self.clients.lock().unwrap().len()
    }

    /// Send `json` to every connected body; dead connections are dropped.
    pub fn broadcast(&self, json: &str) {
        self.clients
            .lock()
            .unwrap()
            .retain(|c| c.send(json.to_owned()).is_ok());
    }
}
