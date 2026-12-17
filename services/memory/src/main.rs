//! kallisto-memory: journal, self, lessons, proposals as Markdown files.
use kallisto_api::config::{env_or, home_dir};
use kallisto_api::handlers::memory_handler;
use kallisto_api::server::serve;
use kallisto_memory::Memory;

fn main() {
    let bind = env_or("KALLISTO_MEMORY_BIND", "127.0.0.1:7102");
    let mem = Memory::open(home_dir()).expect("memory: cannot open the memory directory");
    let h = serve(&bind, memory_handler(mem)).expect("memory: cannot bind");
    eprintln!("kallisto-memory listening on {}", h.url());
    loop {
        std::thread::park();
    }
}
