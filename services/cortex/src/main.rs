//! kallisto-cortex: the model behind `POST /v1/think`. Swap the command
//! (or this whole service) to move to a local GPU model.
use kallisto_api::config::{env_or, home_dir};
use kallisto_api::handlers::cortex_handler;
use kallisto_api::server::serve;
use kallisto_core::card::PERSONA;
use kallisto_cortex::{ClaudeCli, OpenAiCompat};

fn main() {
    let bind = env_or("KALLISTO_CORTEX_BIND", "127.0.0.1:7103");
    // `claude` (default): the Claude CLI. `openai`: any OpenAI-compatible server,
    // e.g. a local model: KALLISTO_OPENAI_URL=http://127.0.0.1:11434/v1/chat/completions
    let backend = env_or("KALLISTO_CORTEX_BACKEND", "claude");
    let h = match backend.as_str() {
        "openai" => {
            let url = env_or(
                "KALLISTO_OPENAI_URL",
                "http://127.0.0.1:11434/v1/chat/completions",
            );
            let model = env_or("KALLISTO_OPENAI_MODEL", "");
            if model.is_empty() {
                eprintln!(
                    "kallisto-cortex: KALLISTO_OPENAI_MODEL is required with the openai backend"
                );
                std::process::exit(2);
            }
            let key = std::env::var("KALLISTO_OPENAI_KEY").ok();
            eprintln!("kallisto-cortex: openai-compatible backend, model {model}");
            serve(
                &bind,
                cortex_handler(OpenAiCompat::new(&url, &model, key, PERSONA)),
            )
        }
        "claude" => {
            let cmd = env_or("KALLISTO_CLAUDE_CMD", "claude");
            // An empty directory of her own: the CLI would otherwise load the
            // CLAUDE.md files of whatever directory it was started from.
            let cwd = home_dir().join("cortex-cwd");
            std::fs::create_dir_all(&cwd).expect("cortex: cannot create its working directory");
            serve(
                &bind,
                cortex_handler(
                    ClaudeCli::new(cmd, PERSONA).with_workdir(cwd).with_prefix(
                        env_or("KALLISTO_CLAUDE_PREFIX", "")
                            .split_whitespace()
                            .map(str::to_owned)
                            .collect(),
                    ),
                ),
            )
        }
        other => {
            eprintln!("kallisto-cortex: unknown backend '{other}' (claude or openai)");
            std::process::exit(2);
        }
    }
    .expect("cortex: cannot bind");
    eprintln!("kallisto-cortex listening on {}", h.url());
    loop {
        std::thread::park();
    }
}
