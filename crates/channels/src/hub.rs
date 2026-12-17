use std::io;
use std::net::TcpListener;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use tungstenite::Message;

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
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let registry = registry.clone();
                thread::spawn(move || {
                    let Ok(mut ws) = tungstenite::accept(stream) else { return };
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
        self.clients.lock().unwrap().retain(|c| c.send(json.to_owned()).is_ok());
    }
}
