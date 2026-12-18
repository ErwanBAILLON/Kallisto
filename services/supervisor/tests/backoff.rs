use kallisto_supervisor::{exe_name, new_token, next_backoff, SERVICES};

#[test]
fn backoff_doubles_up_to_thirty_seconds() {
    let mut b = 1;
    let mut seen = vec![];
    for _ in 0..7 {
        b = next_backoff(b, 1);
        seen.push(b);
    }
    assert_eq!(seen, vec![2, 4, 8, 16, 30, 30, 30]);
}

#[test]
fn a_service_that_ran_a_while_restarts_quickly() {
    assert_eq!(next_backoff(30, 120), 1);
}

#[test]
fn seven_services_with_the_expected_binary_names() {
    assert_eq!(SERVICES.len(), 7);
    assert!(SERVICES.contains(&"hands"));
    assert!(exe_name("brain").starts_with("kallisto-brain"));
}

#[test]
fn tokens_are_64_hex_characters_and_never_repeat() {
    let (a, b) = (new_token(), new_token());
    assert_eq!(a.len(), 64);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a, b);
}
