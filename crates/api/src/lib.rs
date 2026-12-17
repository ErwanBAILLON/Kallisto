//! The HTTP/JSON contract between Kallisto's services, in both directions:
//! servers (handlers over the in-process logic) and clients (ports backed
//! by HTTP). Everything listens on 127.0.0.1 and speaks JSON, v1.

pub mod clients;
pub mod config;
pub mod handlers;
pub mod http;
pub mod server;
