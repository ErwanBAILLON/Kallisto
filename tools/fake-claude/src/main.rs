//! Stand-in for `claude -p --output-format json`, so the whole stack can be
//! smoke-tested on any OS without spending tokens: it reads the card, then
//! answers with one `say` and one `note`, or with one `act` when the card
//! contains the word `ecris` (a user asking it to write something).
use std::io::Read;

fn main() {
    let mut card = String::new();
    let _ = std::io::stdin().read_to_string(&mut card);
    let intentions = if card.contains("ecris") {
        r#"[{"type":"act","action":{"kind":"type","text":"smoke"}}]"#
    } else {
        r#"[{"type":"say","text":"Je suis la."},{"type":"note","text":"smoke test"}]"#
    };
    let result = format!("{{\"intentions\":{intentions}}}");
    let envelope = serde_json::json!({
        "is_error": false,
        "result": result,
        "usage": {
            "input_tokens": 120, "output_tokens": 30,
            "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0
        }
    });
    print!("{envelope}");
}
