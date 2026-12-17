use std::io;
use std::net::TcpListener;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::Message;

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

/// A one-way WebSocket broadcaster: the body connects and listens.
pub struct Hub {
    clients: Arc<Mutex<Vec<mpsc::Sender<String>>>>,
    port: u16,
}

impl Hub {
    pub fn start(bind: &str) -> io::Result<Self> {
        let listener = TcpListener::bind(bind)?;
        let port = listener.local_addr()?.port();
        let clients: Arc<Mutex<Vec<mpsc::Sender<String>>>> = Arc::new(Mutex::new(vec![]));
        let registry = clients.clone();
        let extra = extra_origins();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let registry = registry.clone();
                let extra = extra.clone();
                thread::spawn(move || {
                    let check = |req: &Request,
                                 resp: Response|
                     -> Result<Response, ErrorResponse> {
                        let origin = req.headers().get("Origin").and_then(|v| v.to_str().ok());
                        if origin_allowed(origin, &extra) {
                            Ok(resp)
                        } else {
                            eprintln!("kallisto-gateway: websocket refused for origin {origin:?}");
                            Err(tungstenite::http::Response::builder()
                                .status(403)
                                .body(Some("origin not allowed".to_owned()))
                                .unwrap())
                        }
                    };
                    let Ok(mut ws) = tungstenite::accept_hdr(stream, check) else {
                        return;
                    };
                    let (tx, rx) = mpsc::channel::<String>();
                    registry.lock().unwrap().push(tx);
                    for msg in rx {
                        if ws.send(Message::Text(msg)).is_err() {
                            break;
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
