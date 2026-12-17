use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;
use tiny_http::{Header, Response, Server};

pub struct Req {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub body: String,
}

impl Req {
    pub fn json(&self) -> Result<serde_json::Value, Reply> {
        serde_json::from_str(&self.body).map_err(|e| Reply::error(400, format!("bad json: {e}")))
    }
}

pub struct Reply {
    pub status: u16,
    pub body: String,
}

impl Reply {
    pub fn json(v: serde_json::Value) -> Self {
        Self { status: 200, body: v.to_string() }
    }
    pub fn empty() -> Self {
        Self { status: 204, body: String::new() }
    }
    pub fn error(status: u16, msg: impl std::fmt::Display) -> Self {
        Self { status, body: serde_json::json!({ "error": msg.to_string() }).to_string() }
    }
    pub fn not_found() -> Self {
        Self::error(404, "not found")
    }
}

pub struct ServerHandle {
    server: Arc<Server>,
    addr: SocketAddr,
}

impl ServerHandle {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }
    pub fn shutdown(&self) {
        self.server.unblock();
    }
}

/// Serve `handler` on `bind` (use "127.0.0.1:0" for a free port). One thread
/// accepts; every request is handled on its own thread.
pub fn serve<F>(bind: &str, handler: F) -> io::Result<ServerHandle>
where
    F: Fn(Req) -> Reply + Send + Sync + 'static,
{
    let server = Server::http(bind).map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    let addr = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "not an IP socket"))?;
    let server = Arc::new(server);
    let handler = Arc::new(handler);
    let accept = server.clone();
    thread::spawn(move || {
        for request in accept.incoming_requests() {
            let h = handler.clone();
            thread::spawn(move || respond(request, h.as_ref()));
        }
    });
    Ok(ServerHandle { server, addr })
}

fn respond(mut request: tiny_http::Request, handler: &dyn Fn(Req) -> Reply) {
    let mut body = String::new();
    let _ = request.as_reader().read_to_string(&mut body);
    let url = request.url().to_owned();
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p.to_owned(), parse_query(q)),
        None => (url, HashMap::new()),
    };
    let reply = handler(Req { method: request.method().to_string(), path, query, body });
    let mut response = Response::from_string(reply.body).with_status_code(reply.status);
    if let Ok(h) = Header::from_bytes("Content-Type", "application/json") {
        response = response.with_header(h);
    }
    let _ = request.respond(response);
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
