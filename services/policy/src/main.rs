//! kallisto-policy: the red zones, in their own process.
use kallisto_api::config::{act_policy_from_env, env_or};
use kallisto_api::handlers::policy_handler;
use kallisto_api::server::serve;
use kallisto_policy::{Policy, SpeechPolicy};

fn main() {
    let bind = env_or("KALLISTO_POLICY_BIND", "127.0.0.1:7101");
    let h = serve(
        &bind,
        policy_handler(Policy::new(SpeechPolicy::default()).with_acts(act_policy_from_env())),
    )
    .expect("policy: cannot bind");
    eprintln!("kallisto-policy listening on {}", h.url());
    loop {
        std::thread::park();
    }
}
