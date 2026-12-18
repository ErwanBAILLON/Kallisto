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
