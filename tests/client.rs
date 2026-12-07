mod common;

use std::time::{Duration, Instant};

use remotebrowser::{Error, RemoteBrowser, RequestOptions, INITIAL_RETRY_DELAY, MAX_JITTER};
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use common::{calls, client};

const TIMING_SLACK: Duration = Duration::from_millis(500);

fn backoff_range(attempt: u32) -> (Duration, Duration) {
    let full = INITIAL_RETRY_DELAY * 2u32.pow(attempt);
    (full.mul_f64(1.0 - MAX_JITTER), full)
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn clear_env() {
    std::env::remove_var("REMOTEBROWSER_API_KEY");
    std::env::remove_var("REMOTEBROWSER_URL");
}

#[test]
fn reads_api_key_and_base_url_from_the_environment() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::set_var("REMOTEBROWSER_API_KEY", "sk-env");
    std::env::set_var("REMOTEBROWSER_URL", "http://env:3000/");
    let client = RemoteBrowser::new();
    clear_env();
    let client = client.unwrap();
    assert_eq!(client.api_key(), "sk-env");
    assert_eq!(client.base_url().as_str(), "http://env:3000/");
}

#[test]
fn builder_values_win_over_the_environment() {
    let _lock = ENV_LOCK.lock().unwrap();
    std::env::set_var("REMOTEBROWSER_API_KEY", "sk-env");
    let client = RemoteBrowser::builder().api_key("sk-arg").base_url("http://h").build();
    clear_env();
    assert_eq!(client.unwrap().api_key(), "sk-arg");
}

#[test]
fn requires_api_key_and_base_url() {
    let _lock = ENV_LOCK.lock().unwrap();
    clear_env();
    let missing = |result: Result<RemoteBrowser, Error>, name: &str| match result {
        Err(Error::MissingConfig(message)) => assert!(message.contains(name), "{message}"),
        other => panic!("expected MissingConfig, got {other:?}"),
    };
    missing(
        RemoteBrowser::builder().base_url("http://h").build(),
        "REMOTEBROWSER_API_KEY",
    );
    missing(RemoteBrowser::builder().api_key("sk").build(), "REMOTEBROWSER_URL");
    missing(
        RemoteBrowser::builder().api_key("").base_url("http://h").build(),
        "REMOTEBROWSER_API_KEY",
    );
    missing(RemoteBrowser::new(), "REMOTEBROWSER_API_KEY");
}

#[test]
fn rejects_an_invalid_base_url() {
    let result = RemoteBrowser::builder().api_key("sk").base_url("not a url").build();
    assert!(matches!(result, Err(Error::InvalidArgument(_))), "{result:?}");
}

#[test]
fn rejects_a_bad_header_where_it_is_set() {
    let bad_name = RemoteBrowser::builder().default_header("X Bad", "v");
    assert!(matches!(bad_name, Err(Error::InvalidArgument(_))), "{bad_name:?}");
    let bad_value = RemoteBrowser::builder().default_header("X-Ok", "line\nbreak");
    assert!(matches!(bad_value, Err(Error::InvalidArgument(_))), "{bad_value:?}");

    let bad_name = RequestOptions::new().header("X Bad", "v");
    assert!(matches!(bad_name, Err(Error::InvalidArgument(_))), "{bad_name:?}");
    let bad_value = RequestOptions::new().header("X-Ok", "line\nbreak");
    assert!(matches!(bad_value, Err(Error::InvalidArgument(_))), "{bad_value:?}");
}

#[tokio::test]
async fn request_options_replace_default_headers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("x-tag", "per-call"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .expect(1)
        .mount(&server)
        .await;
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url(server.uri())
        .default_header("X-Tag", "default")
        .unwrap()
        .build()
        .unwrap();
    let options = RequestOptions::new().header("X-Tag", "per-call").unwrap();
    client.with_options(options).browsers().list().await.unwrap();
    let request = &server.received_requests().await.unwrap()[0];
    assert_eq!(request.headers.get_all("x-tag").iter().count(), 1);
}

#[test]
fn has_defaults_for_timeout_and_retries() {
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url("http://h")
        .build()
        .unwrap();
    assert_eq!(client.timeout(), Duration::from_secs(60));
    assert_eq!(client.max_retries(), 2);
}

#[test]
fn debug_output_hides_the_api_key() {
    let client = RemoteBrowser::builder()
        .api_key("sk-secret")
        .base_url("http://h")
        .build()
        .unwrap();
    assert!(!format!("{client:?}").contains("sk-secret"));
}

#[tokio::test]
async fn sends_the_bearer_token_and_json_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/browsers"))
        .and(header("authorization", "Bearer sk-1"))
        .and(header("content-type", "application/json"))
        .and(header("accept", "application/json"))
        .and(header("x-default", "d"))
        .and(header("x-extra", "e"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"browser_id": "B1", "status": "starting"})))
        .expect(1)
        .mount(&server)
        .await;
    let client = RemoteBrowser::builder()
        .api_key("sk-1")
        .base_url(server.uri())
        .default_header("X-Default", "d")
        .unwrap()
        .build()
        .unwrap();
    let options = RequestOptions::new().header("X-Extra", "e").unwrap();
    let params = remotebrowser::CreateParams {
        os: Some("ubuntu-26.04".into()),
        ..Default::default()
    };
    let result = client.with_options(options).browsers().create(&params).await.unwrap();
    assert_eq!(result.browser_id, "B1");
    assert_eq!(result.status, remotebrowser::BrowserStatus::Starting);

    let request = &server.received_requests().await.unwrap()[0];
    assert_eq!(
        request.body_json::<serde_json::Value>().unwrap(),
        json!({"os": "ubuntu-26.04"})
    );
    let agent = request.headers.get("user-agent").unwrap().to_str().unwrap();
    assert!(agent.starts_with("remotebrowser-rust/"), "{agent}");
}

type ErrorCheck = fn(&Error) -> bool;

#[tokio::test]
async fn maps_status_codes_to_errors() {
    let cases: [(u16, ErrorCheck); 10] = [
        (400, |e| matches!(e, Error::BadRequest(_))),
        (401, |e| matches!(e, Error::Authentication(_))),
        (403, |e| matches!(e, Error::PermissionDenied(_))),
        (404, |e| matches!(e, Error::NotFound(_))),
        (409, |e| matches!(e, Error::Conflict(_))),
        (422, |e| matches!(e, Error::UnprocessableEntity(_))),
        (429, |e| matches!(e, Error::RateLimit(_))),
        (500, |e| matches!(e, Error::InternalServer(_))),
        (503, |e| matches!(e, Error::InternalServer(_))),
        (418, |e| matches!(e, Error::Status(_))),
    ];
    for (status, is_expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(status)
                    .set_body_json(json!({"error": "nope"}))
                    .insert_header("x-trace", "t1"),
            )
            .mount(&server)
            .await;
        let client = client(&server).with_options(RequestOptions::new().max_retries(0));
        let err = client.browsers().list().await.unwrap_err();
        assert!(is_expected(&err), "{status}: {err:?}");
        assert_eq!(err.status(), Some(status));
        assert_eq!(err.body(), Some(&json!({"error": "nope"})));
        assert_eq!(err.headers().unwrap()["x-trace"], "t1");
        assert_eq!(err.to_string(), format!("{status} nope"));
    }
}

#[tokio::test]
async fn keeps_a_plain_text_error_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Not Found"))
        .mount(&server)
        .await;
    let err = client(&server).browsers().retrieve("B1").await.unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
    assert_eq!(err.body(), Some(&json!("Not Found")));
    assert_eq!(err.to_string(), "404 Not Found");
}

#[tokio::test]
async fn describes_an_error_without_a_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let err = client(&server).browsers().list().await.unwrap_err();
    assert_eq!(err.body(), Some(&serde_json::Value::Null));
    assert_eq!(err.to_string(), "403 status code (no body)");
}

#[tokio::test]
async fn conflict_error_has_the_browser_status_and_is_not_retried() {
    let server = MockServer::start().await;
    let body = json!({"error": "Only a suspended browser can be resumed.", "browser_id": "B1", "status": "running"});
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(409).set_body_json(body))
        .mount(&server)
        .await;
    let err = client(&server).browsers().resume("B1").await.unwrap_err();
    let Error::Conflict(conflict) = &err else {
        panic!("{err:?}")
    };
    assert_eq!(conflict.body["status"], "running");
    assert_eq!(calls(&server).await.len(), 1);
}

#[tokio::test]
async fn retries_429_using_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!(["B1"])))
        .mount(&server)
        .await;
    let started = Instant::now();
    assert_eq!(client(&server).browsers().list().await.unwrap(), vec!["B1"]);
    let waited = started.elapsed();
    let retry_after = Duration::from_secs(1);
    assert!(
        waited >= retry_after && waited < retry_after + TIMING_SLACK,
        "{waited:?}"
    );
    assert_eq!(calls(&server).await.len(), 2);
}

#[tokio::test]
async fn retries_408_and_5xx_and_gives_up_after_max_retries() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(408).insert_header("retry-after", "0"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({"error": "busy"})))
        .mount(&server)
        .await;
    let started = Instant::now();
    let err = client(&server).browsers().list().await.unwrap_err();
    assert!(matches!(err, Error::InternalServer(_)), "{err:?}");
    assert_eq!(calls(&server).await.len(), 3);
    let waited = started.elapsed();
    let (shortest, longest) = backoff_range(1);
    assert!(waited >= shortest && waited < longest + TIMING_SLACK, "{waited:?}");
}

#[tokio::test]
async fn max_retries_per_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let options = RequestOptions::new().max_retries(0);
    let err = client(&server)
        .with_options(options)
        .browsers()
        .list()
        .await
        .unwrap_err();
    assert!(matches!(err, Error::InternalServer(_)));
    assert_eq!(calls(&server).await.len(), 1);
}

#[tokio::test]
async fn max_retries_on_the_builder() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url(server.uri())
        .max_retries(0)
        .build()
        .unwrap();
    client.browsers().list().await.unwrap_err();
    assert_eq!(calls(&server).await.len(), 1);
}

#[tokio::test]
async fn wraps_network_failures() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url(format!("http://127.0.0.1:{port}"))
        .max_retries(1)
        .build()
        .unwrap();
    let started = Instant::now();
    let err = client.browsers().list().await.unwrap_err();
    assert!(matches!(err, Error::Connection(_)), "{err:?}");
    assert_eq!(err.to_string(), "Connection error.");
    assert_eq!(err.status(), None);
    let (shortest, _) = backoff_range(0);
    assert!(started.elapsed() >= shortest);
}

#[tokio::test]
async fn times_out() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([]))
                .set_delay(Duration::from_secs(2)),
        )
        .mount(&server)
        .await;
    let options = RequestOptions::new().timeout(Duration::from_millis(100)).max_retries(0);
    let started = Instant::now();
    let err = client(&server)
        .with_options(options)
        .browsers()
        .list()
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout(_)), "{err:?}");
    assert_eq!(err.to_string(), "Request timed out.");
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn timeout_on_the_builder() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([]))
                .set_delay(Duration::from_secs(2)),
        )
        .mount(&server)
        .await;
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url(server.uri())
        .timeout(Duration::from_millis(100))
        .max_retries(0)
        .build()
        .unwrap();
    let err = client.browsers().list().await.unwrap_err();
    assert!(matches!(err, Error::Timeout(_)), "{err:?}");
}

#[tokio::test]
async fn with_options_does_not_change_the_client() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let client = client(&server);
    let _ = client.with_options(RequestOptions::new().max_retries(0));
    assert_eq!(client.max_retries(), 2);
}
