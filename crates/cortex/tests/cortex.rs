use kallisto_cortex::{
    parse_cli_output, parse_intentions, Cortex, CortexError, FakeCortex, Intention, Thought,
};

#[test]
fn parses_plain_json() {
    let got =
        parse_intentions(r#"{"intentions":[{"type":"say","text":"Bonjour"},{"type":"sleep"}]}"#)
            .unwrap();
    assert_eq!(
        got,
        vec![
            Intention::Say {
                text: "Bonjour".into()
            },
            Intention::Sleep
        ]
    );
}

#[test]
fn tolerates_prose_and_code_fences() {
    let text =
        "Voici:\n```json\n{\"intentions\":[{\"type\":\"note\",\"text\":\"ok\"}]}\n```\nVoila.";
    assert_eq!(
        parse_intentions(text).unwrap(),
        vec![Intention::Note { text: "ok".into() }]
    );
}

#[test]
fn rejects_text_without_json_and_unknown_types() {
    assert!(matches!(
        parse_intentions("rien"),
        Err(CortexError::Parse(_))
    ));
    assert!(matches!(
        parse_intentions(r#"{"intentions":[{"type":"click","x":1}]}"#),
        Err(CortexError::Parse(_))
    ));
}

#[test]
fn cli_envelope_gives_intentions_and_weighted_tokens() {
    let out = r#"{"is_error":false,"result":"{\"intentions\":[{\"type\":\"sleep\"}]}",
        "usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":200,"cache_read_input_tokens":1000}}"#;
    let t = parse_cli_output(out).unwrap();
    assert_eq!(t.intentions, vec![Intention::Sleep]);
    assert_eq!(t.tokens_used, 100 + 50 + 200 + 100);
}

#[test]
fn cli_error_envelope_becomes_an_api_error() {
    let out = r#"{"is_error":true,"result":"Failed to authenticate","usage":{}}"#;
    match parse_cli_output(out) {
        Err(CortexError::Api(m)) => assert!(m.contains("authenticate")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn fake_cortex_counts_calls_and_follows_its_script() {
    let t = Thought {
        intentions: vec![Intention::Sleep],
        tokens_used: 10,
    };
    let f = FakeCortex::scripted(vec![Ok(t.clone()), Err("boom".into())]);
    assert_eq!(f.think("a").unwrap(), t);
    assert!(f.think("b").is_err());
    assert!(f.think("c").is_err());
    assert_eq!(f.calls(), 3);
}

#[test]
fn the_model_can_ask_to_act_and_unknown_actions_are_refused() {
    use kallisto_cortex::{parse_intentions, ActSpec, Intention};
    let ok = parse_intentions(r#"{"intentions":[{"type":"act","action":{"kind":"key","combo":"ctrl+s"}},{"type":"act","action":{"kind":"click","x":4,"y":9}}]}"#).unwrap();
    assert_eq!(
        ok[0],
        Intention::Act {
            action: ActSpec::Key {
                combo: "ctrl+s".into()
            }
        }
    );
    assert_eq!(
        ok[1],
        Intention::Act {
            action: ActSpec::Click { x: 4, y: 9 }
        }
    );
    for bad in [
        r#"{"intentions":[{"type":"act","action":{"kind":"format_disk"}}]}"#,
        r#"{"intentions":[{"type":"act"}]}"#,
        r#"{"intentions":[{"type":"act","action":{"kind":"click","x":"a","y":1}}]}"#,
    ] {
        assert!(parse_intentions(bad).is_err(), "{bad}");
    }
}

mod openai {
    use kallisto_cortex::{parse_openai_output, Cortex, CortexError, Intention, OpenAiCompat};
    use std::sync::{Arc, Mutex};

    fn answer(content: &str) -> String {
        serde_json::json!({
            "choices": [{ "message": { "role": "assistant", "content": content } }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 10, "total_tokens": 50 }
        })
        .to_string()
    }

    #[test]
    fn it_reads_intentions_and_the_servers_token_count() {
        let t = parse_openai_output(&answer(
            "```json\n{\"intentions\":[{\"type\":\"say\",\"text\":\"salut\"}]}\n```",
        ))
        .unwrap();
        assert_eq!(
            t.intentions,
            vec![Intention::Say {
                text: "salut".into()
            }]
        );
        assert_eq!(t.tokens_used, 50);
        // Without total_tokens, prompt + completion.
        let b = serde_json::json!({"choices":[{"message":{"content":"{\"intentions\":[]}"}}],"usage":{"prompt_tokens":7,"completion_tokens":3}});
        assert_eq!(parse_openai_output(&b.to_string()).unwrap().tokens_used, 10);
    }

    #[test]
    fn errors_and_garbage_are_errors_not_empty_thoughts() {
        assert!(
            matches!(parse_openai_output(r#"{"error":{"message":"model not found"}}"#), Err(CortexError::Api(m)) if m == "model not found")
        );
        assert!(matches!(
            parse_openai_output("<html>"),
            Err(CortexError::Parse(_))
        ));
        assert!(matches!(
            parse_openai_output(r#"{"choices":[]}"#),
            Err(CortexError::Parse(_))
        ));
        assert!(matches!(
            parse_openai_output(&answer("je ne sais pas")),
            Err(CortexError::Parse(_))
        ));
    }

    /// A one-shot local server that records what it was sent.
    fn serve_once(status: u16, body: String) -> (String, Arc<Mutex<(String, String)>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!(
            "http://{}/v1/chat/completions",
            server.server_addr().to_ip().unwrap()
        );
        let seen = Arc::new(Mutex::new((String::new(), String::new())));
        let s2 = seen.clone();
        std::thread::spawn(move || {
            if let Ok(mut req) = server.recv() {
                let auth = req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .map(|h| h.value.to_string())
                    .unwrap_or_default();
                let mut text = String::new();
                std::io::Read::read_to_string(req.as_reader(), &mut text).unwrap();
                *s2.lock().unwrap() = (auth, text);
                let _ =
                    req.respond(tiny_http::Response::from_string(body).with_status_code(status));
            }
        });
        (url, seen)
    }

    #[test]
    fn it_sends_the_persona_and_the_card_and_the_key_in_a_header_only() {
        let (url, seen) = serve_once(
            200,
            answer(r#"{"intentions":[{"type":"note","text":"ok"}]}"#),
        );
        let c = OpenAiCompat::new(&url, "qwen3:32b", Some("sk-local-123".into()), "PERSONA");
        let t = c.think("LA CARTE").unwrap();
        assert_eq!(t.intentions, vec![Intention::Note { text: "ok".into() }]);
        let (auth, body) = seen.lock().unwrap().clone();
        assert_eq!(auth, "Bearer sk-local-123");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["model"], "qwen3:32b");
        assert_eq!(v["stream"], false);
        assert_eq!(v["messages"][0]["content"], "PERSONA");
        assert_eq!(v["messages"][1]["content"], "LA CARTE");
        assert!(
            !body.contains("sk-local-123"),
            "the key must not travel in the body"
        );
    }

    #[test]
    fn http_errors_do_not_leak_the_key_and_a_dead_server_is_an_error() {
        let (url, _) = serve_once(401, r#"{"error":"bad key"}"#.into());
        let err = OpenAiCompat::new(&url, "m", Some("sk-secret-999".into()), "p")
            .think("c")
            .unwrap_err();
        assert!(
            err.to_string().contains("401") && !err.to_string().contains("sk-secret-999"),
            "{err}"
        );
        let dead = OpenAiCompat::new(
            "http://127.0.0.1:1/v1/chat/completions",
            "m",
            Some("sk-secret-999".into()),
            "p",
        );
        let err = dead.think("c").unwrap_err();
        assert!(!err.to_string().contains("sk-secret-999"), "{err}");
    }
}

#[test]
fn the_cli_call_loads_nothing_but_the_persona_and_runs_in_its_own_directory() {
    use kallisto_cortex::ClaudeCli;
    let c = ClaudeCli::new("claude", "PERSONA").with_workdir("/some/empty/dir");
    let a = c.args();
    for flag in [
        "--tools=",
        "--no-session-persistence",
        "--disable-slash-commands",
        "--strict-mcp-config",
        "--exclude-dynamic-system-prompt-sections",
    ] {
        assert!(a.iter().any(|x| x == flag), "missing {flag}: {a:?}");
    }
    assert!(
        a.iter().all(|x| !x.is_empty()),
        "an empty argument breaks launchers such as wsl.exe: {a:?}"
    );
    assert_eq!(a.last().unwrap(), "PERSONA");
    assert_eq!(c.workdir(), Some(std::path::Path::new("/some/empty/dir")));
}

#[cfg(unix)]
#[test]
fn the_cli_really_runs_in_the_directory_it_was_given() {
    // A stand-in command that prints where it was started, in the CLI's envelope.
    use kallisto_cortex::{ClaudeCli, Cortex};
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("pwd-claude.sh");
    std::fs::write(&script, "#!/bin/sh\ncat >/dev/null\nd=$(pwd)\nprintf '{\"is_error\":false,\"result\":\"{\\\\\"intentions\\\\\":[{\\\\\"type\\\\\":\\\\\"note\\\\\",\\\\\"text\\\\\":\\\\\"%s\\\\\"}]}\",\"usage\":{}}' \"$d\"\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let wd = tempfile::tempdir().unwrap();
    let c = ClaudeCli::new(script.to_str().unwrap(), "P").with_workdir(wd.path());
    let t = c.think("card").unwrap();
    let want = std::fs::canonicalize(wd.path()).unwrap();
    match &t.intentions[0] {
        kallisto_cortex::Intention::Note { text } => {
            assert_eq!(std::fs::canonicalize(text).unwrap(), want)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_launcher_prefix_goes_first_and_leaves_the_rest_intact() {
    use kallisto_cortex::ClaudeCli;
    let plain = ClaudeCli::new("wsl.exe", "P");
    let c = ClaudeCli::new("wsl.exe", "P")
        .with_prefix(vec!["-e".into(), "/home/u/.local/bin/claude".into()]);
    assert_eq!(&c.args()[..2], ["-e", "/home/u/.local/bin/claude"]);
    assert_eq!(&c.args()[2..], plain.args());
    assert_eq!(
        ClaudeCli::new("claude", "P").with_prefix(vec![]).args(),
        ClaudeCli::new("claude", "P").args()
    );
}

#[test]
fn an_unreadable_reply_shows_how_it_began() {
    let e = kallisto_cortex::parse_cli_output("Parametre incorrect.\nCode d'erreur : E_INVALIDARG")
        .unwrap_err();
    let text = e.to_string();
    assert!(
        text.contains("E_INVALIDARG") && !text.contains('\n'),
        "{text}"
    );
}
