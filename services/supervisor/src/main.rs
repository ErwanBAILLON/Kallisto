//! kallisto: starts the six services, restarts them when they die, and
//! stops them all on Ctrl-C. It is the only binary a user launches.
use kallisto_supervisor::{exe_name, new_token, next_backoff, SERVICES};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Slot = Arc<Mutex<Option<Child>>>;

fn supervise(
    service: &'static str,
    dir: std::path::PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
    slot: Slot,
) {
    let mut backoff = 1;
    while !stop.load(Ordering::SeqCst) {
        let started = Instant::now();
        match Command::new(dir.join(exe_name(service)))
            .env("KALLISTO_TOKEN", &token)
            .spawn()
        {
            Ok(child) => *slot.lock().unwrap() = Some(child),
            Err(e) => eprintln!("kallisto: cannot start {service}: {e}"),
        }
        loop {
            thread::sleep(Duration::from_millis(500));
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let mut guard = slot.lock().unwrap();
            match guard.as_mut().map(|c| c.try_wait()) {
                Some(Ok(Some(status))) => {
                    eprintln!("kallisto: {service} exited ({status}), restarting");
                    *guard = None;
                    break;
                }
                None => break,
                _ => {}
            }
        }
        backoff = next_backoff(backoff, started.elapsed().as_secs());
        thread::sleep(Duration::from_secs(backoff));
    }
}

fn main() {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .expect("kallisto: cannot locate the service binaries");
    // One secret per run, shared by the six services only (never written to disk).
    let token = new_token();
    let stop = Arc::new(AtomicBool::new(false));
    let slots: Vec<Slot> = SERVICES
        .iter()
        .map(|_| Arc::new(Mutex::new(None)))
        .collect();

    {
        let (stop, slots) = (stop.clone(), slots.clone());
        ctrlc::set_handler(move || {
            stop.store(true, Ordering::SeqCst);
            for s in &slots {
                if let Some(c) = s.lock().unwrap().as_mut() {
                    let _ = c.kill();
                }
            }
        })
        .expect("kallisto: cannot install the Ctrl-C handler");
    }

    let handles: Vec<_> = SERVICES
        .iter()
        .zip(slots)
        .map(|(&name, slot)| {
            let (dir, stop, token) = (dir.clone(), stop.clone(), token.clone());
            let h = thread::spawn(move || supervise(name, dir, token, stop, slot));
            thread::sleep(Duration::from_millis(700));
            h
        })
        .collect();
    eprintln!(
        "kallisto: {} services started (Ctrl-C to stop)",
        SERVICES.len()
    );
    for h in handles {
        let _ = h.join();
    }
}
