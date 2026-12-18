/// Services in start order. `brain` waits for the others by itself.
pub const SERVICES: [&str; 7] = [
    "policy", "memory", "cortex", "gateway", "hands", "brain", "senses",
];

pub fn exe_name(service: &str) -> String {
    if cfg!(windows) {
        format!("kallisto-{service}.exe")
    } else {
        format!("kallisto-{service}")
    }
}

/// Seconds to wait before restarting a service that exited. A service that
/// ran for a minute or more starts over at 1 s; a crash loop backs off to 30 s.
pub fn next_backoff(prev_secs: u64, ran_secs: u64) -> u64 {
    if ran_secs >= 60 {
        1
    } else {
        (prev_secs * 2).clamp(1, 30)
    }
}

/// A fresh 256-bit secret as 64 hex characters, from the operating system's
/// random source. The supervisor hands it to every service it starts.
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("kallisto: the OS has no random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
