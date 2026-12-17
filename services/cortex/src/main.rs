//! kallisto-cortex: the model behind `POST /v1/think`. Swap the command
//! (or this whole service) to move to a local GPU model.
use kallisto_api::config::env_or;
use kallisto_api::handlers::cortex_handler;
use kallisto_api::server::serve;
use kallisto_core::card::PERSONA;
use kallisto_cortex::ClaudeCli;

fn main() {
    let bind = env_or("KALLISTO_CORTEX_BIND", "127.0.0.1:7103");
    let cmd = env_or("KALLISTO_CLAUDE_CMD", "claude");
    let h =
        serve(&bind, cortex_handler(ClaudeCli::new(cmd, PERSONA))).expect("cortex: cannot bind");
    eprintln!("kallisto-cortex listening on {}", h.url());
    loop {
        std::thread::park();
    }
}
