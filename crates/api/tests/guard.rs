//! The local services must not be drivable by a web page, a rebinding
//! attack or another user's process that lacks the install's secret.

use kallisto_api::handlers::memory_handler;
use kallisto_api::http::{ApiError, Http};
use kallisto_api::server::{serve_guarded, TOKEN_HEADER};
use kallisto_memory::Memory;
use std::time::Duration;

fn server(token: Option<&str>) -> (tempfile::TempDir, kallisto_api::server::ServerHandle) {
    let dir = tempfile::tempdir().unwrap();
    let srv = serve_guarded(
        "127.0.0.1:0",
        memory_handler(Memory::open(dir.path()).unwrap()),
        token.map(str::to_owned),
    )
    .unwrap();
    (dir, srv)
}

fn status(res: Result<ureq::Response, ureq::Error>) -> u16 {
    match res {
        Ok(r) => r.status(),
        Err(ureq::Error::Status(code, _)) => code,
        Err(e) => panic!("transport error: {e}"),
    }
}

#[test]
fn a_missing_or_wrong_token_is_refused_and_the_right_one_works() {
    let (_d, srv) = server(Some("s3cret"));
    let url = format!("{}/healthz", srv.url());
    assert_eq!(status(ureq::get(&url).call()), 401);
    assert_eq!(
        status(ureq::get(&url).set(TOKEN_HEADER, "wrong").call()),
        401
    );
    assert_eq!(
        status(ureq::get(&url).set(TOKEN_HEADER, "s3cret!").call()),
        401
    );
    assert_eq!(
        status(ureq::get(&url).set(TOKEN_HEADER, "s3cret").call()),
        200
    );

    let good = Http::with_token(srv.url(), Duration::from_secs(5), Some("s3cret".into()));
    assert!(good.get("/healthz").is_ok());
    let bad = Http::with_token(srv.url(), Duration::from_secs(5), None);
    assert!(matches!(bad.get("/healthz"), Err(ApiError::Status(401, _))));
}

#[test]
fn requests_carrying_an_origin_are_refused_even_with_the_token() {
    let (_d, srv) = server(Some("s3cret"));
    let res = ureq::get(&format!("{}/healthz", srv.url()))
        .set(TOKEN_HEADER, "s3cret")
        .set("Origin", "https://evil.example")
        .call();
    assert_eq!(status(res), 403);
}

#[test]
fn a_rebound_host_header_is_refused() {
    let (_d, srv) = server(None);
    let res = ureq::get(&format!("{}/healthz", srv.url()))
        .set("Host", &format!("attacker.example:{}", srv.port()))
        .call();
    assert_eq!(status(res), 403);
    // The real host names are fine.
    assert_eq!(
        status(ureq::get(&format!("http://localhost:{}/healthz", srv.port())).call()),
        200
    );
}

#[test]
fn posts_must_be_json() {
    let (_d, srv) = server(None);
    let url = format!("{}/v1/journal", srv.url());
    let plain = ureq::post(&url)
        .set("Content-Type", "text/plain")
        .send_string(r#"{"day":"2026-12-15","time":"10:00","line":"x"}"#);
    assert_eq!(status(plain), 415);
    let form = ureq::post(&url).send_form(&[("day", "2026-12-15")]);
    assert_eq!(status(form), 415);
    let json = ureq::post(&url)
        .set("Content-Type", "application/json")
        .send_string(r#"{"day":"2026-12-15","time":"10:00","line":"x"}"#);
    assert_eq!(status(json), 204);
}

#[test]
fn path_traversal_through_the_memory_api_is_a_400() {
    let (dir, srv) = server(None);
    let post = |path: &str, body: &str| {
        status(
            ureq::post(&format!("{}{}", srv.url(), path))
                .set("Content-Type", "application/json")
                .send_string(body),
        )
    };
    assert_eq!(
        post("/v1/summary", r#"{"day":"../../escape","text":"x"}"#),
        400
    );
    assert_eq!(
        post("/v1/proposal", r#"{"day":"../escape","diff":"x"}"#),
        400
    );
    assert_eq!(
        post(
            "/v1/journal",
            r#"{"day":"../escape","time":"10:00","line":"x"}"#
        ),
        400
    );
    assert_eq!(
        status(
            ureq::get(&format!(
                "{}/v1/journal/tail?day=..%2F..%2Fetc%2Fpasswd&n=5",
                srv.url()
            ))
            .call()
        ),
        400
    );
    let parent = dir.path().parent().unwrap();
    assert!(!parent.join("escape.md").exists());
}
