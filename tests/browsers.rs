mod common;

use remotebrowser::{BrowserStatus, CreateParams, Error, HandleParams, RemoteBrowser};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use common::{calls, client};

fn status_body() -> serde_json::Value {
    json!({"browser_id": "B1", "status": "running"})
}

async fn bodies(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap();
    requests
        .iter()
        .map(|r| String::from_utf8(r.body.clone()).unwrap())
        .collect()
}

#[tokio::test]
async fn maps_each_method_to_its_endpoint() {
    let server = MockServer::start().await;
    let base = "/api/v1/browsers";
    let browser = json!({
        "browser_id": "B1", "status": "running", "description": "", "os": "debian-13",
        "creation_timestamp": 1793750400000_i64
    });
    let config = json!({"browser_id": "B1", "proxy": null});
    let handle = json!({
        "handle_id": "h1", "expires_timestamp": 1793836800000_i64, "usage_count": 1,
        "cdp_url": "ws://h/cdp/handle/Hsecret"
    });
    let routes = [
        (
            "POST",
            base.to_string(),
            json!({"browser_id": "B1", "status": "starting"}),
        ),
        ("GET", base.to_string(), json!(["B1"])),
        ("GET", format!("{base}/B1"), browser),
        (
            "DELETE",
            format!("{base}/B1"),
            json!({"browser_id": "B1", "status": "terminated"}),
        ),
        ("POST", format!("{base}/B1/suspend"), status_body()),
        ("POST", format!("{base}/B1/resume"), status_body()),
        ("GET", format!("{base}/B1/config"), config.clone()),
        ("PATCH", format!("{base}/B1/config"), config),
        ("POST", format!("{base}/B1/handles"), handle),
    ];
    for (verb, route, body) in routes {
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }

    let client = client(&server);
    let browsers = client.browsers();
    assert_eq!(
        browsers.create(&CreateParams::default()).await.unwrap().status,
        BrowserStatus::Starting
    );
    assert_eq!(browsers.list().await.unwrap(), vec!["B1".to_string()]);
    let browser = browsers.retrieve("B1").await.unwrap();
    assert_eq!(browser.os, "debian-13");
    assert_eq!(browser.creation_timestamp, Some(1793750400000));
    assert_eq!(browsers.delete("B1").await.unwrap().status, BrowserStatus::Terminated);
    assert_eq!(browsers.suspend("B1").await.unwrap().browser_id, "B1");
    assert_eq!(browsers.resume("B1").await.unwrap().browser_id, "B1");
    assert_eq!(browsers.config().retrieve("B1").await.unwrap().proxy, None);
    assert_eq!(browsers.config().update("B1", None).await.unwrap().browser_id, "B1");
    let handle = browsers.create_handle("B1", &HandleParams::default()).await.unwrap();
    assert_eq!(handle.handle_id, "h1");
    assert_eq!(handle.expires_timestamp, 1793836800000);
    assert_eq!(handle.usage_count, 1);
    assert_eq!(handle.cdp_url, "ws://h/cdp/handle/Hsecret");

    assert_eq!(
        calls(&server).await,
        [
            format!("POST {base}"),
            format!("GET {base}"),
            format!("GET {base}/B1"),
            format!("DELETE {base}/B1"),
            format!("POST {base}/B1/suspend"),
            format!("POST {base}/B1/resume"),
            format!("GET {base}/B1/config"),
            format!("PATCH {base}/B1/config"),
            format!("POST {base}/B1/handles"),
        ]
    );
    let bodies = bodies(&server).await;
    assert_eq!(bodies[0], "{}");
    assert_eq!(bodies[1], "");
    assert_eq!(bodies[4], "");
    assert_eq!(bodies[7], r#"{"proxy":null}"#);
    assert_eq!(bodies[8], "{}");
}

async fn list_calls_with_base_url(server: &MockServer, base_url: &str) -> Vec<String> {
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url(base_url)
        .build()
        .unwrap();
    client.browsers().list().await.unwrap();
    calls(server).await
}

#[tokio::test]
async fn a_trailing_slash_on_the_base_url_does_not_double_the_slash() {
    let server = MockServer::start().await;
    let calls = list_calls_with_base_url(&server, &format!("{}/", server.uri())).await;
    assert_eq!(calls, ["GET /api/v1/browsers"]);
}

#[tokio::test]
async fn sends_requests_under_a_path_in_the_base_url() {
    let server = MockServer::start().await;
    let calls = list_calls_with_base_url(&server, &format!("{}/proxy/", server.uri())).await;
    assert_eq!(calls, ["GET /proxy/api/v1/browsers"]);
}

#[tokio::test]
async fn create_sends_only_the_given_settings() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"browser_id": "B1", "status": "starting"})))
        .mount(&server)
        .await;
    let params = CreateParams {
        name: Some("qa".into()),
        screen_scale: Some(125),
        proxy: Some("http://p:8080".into()),
        ..Default::default()
    };
    client(&server).browsers().create(&params).await.unwrap();
    assert_eq!(
        bodies(&server).await[0],
        r#"{"name":"qa","screen_scale":125,"proxy":"http://p:8080"}"#
    );
}

#[tokio::test]
async fn create_sends_every_launch_setting() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"browser_id": "B1", "status": "starting"})))
        .mount(&server)
        .await;
    let params = CreateParams {
        name: Some("qa-run".into()),
        description: Some("For QA testing".into()),
        os: Some("ubuntu-26.04".into()),
        browser: Some("chrome".into()),
        screen_resolution: Some("qhd".into()),
        screen_scale: Some(100),
        webgl: Some(false),
        fonts: Some("-FreeMono,-Hack".into()),
        proxy: Some("socks5://p:1080".into()),
    };
    client(&server).browsers().create(&params).await.unwrap();
    let sent: serde_json::Value = serde_json::from_str(&bodies(&server).await[0]).unwrap();
    assert_eq!(
        sent,
        json!({
            "name": "qa-run", "description": "For QA testing", "os": "ubuntu-26.04", "browser": "chrome",
            "screen_resolution": "qhd", "screen_scale": 100, "webgl": false, "fonts": "-FreeMono,-Hack",
            "proxy": "socks5://p:1080"
        })
    );
}

#[tokio::test]
async fn config_update_sets_a_proxy() {
    let server = MockServer::start().await;
    Mock::given(method("PATCH"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"browser_id": "B1", "proxy": "http://user:****@proxy.example.com:8080"})),
        )
        .mount(&server)
        .await;
    let config = client(&server)
        .browsers()
        .config()
        .update("B1", Some("http://user:pw@proxy.example.com:8080"))
        .await
        .unwrap();
    assert_eq!(config.proxy.as_deref(), Some("http://user:****@proxy.example.com:8080"));
    assert_eq!(
        bodies(&server).await[0],
        r#"{"proxy":"http://user:pw@proxy.example.com:8080"}"#
    );
}

#[tokio::test]
async fn create_handle_sends_the_limits() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "handle_id": "h1", "expires_timestamp": 1, "usage_count": 3, "cdp_url": "ws://h/cdp/handle/Hsecret"
        })))
        .mount(&server)
        .await;
    let params = HandleParams {
        ttl_seconds: Some(60),
        usage_count: Some(3),
    };
    let handle = client(&server).browsers().create_handle("B1", &params).await.unwrap();
    assert_eq!(handle.usage_count, 3);
    assert_eq!(bodies(&server).await[0], r#"{"ttl_seconds":60,"usage_count":3}"#);
    assert!(!format!("{handle:?}").contains("Hsecret"));
}

#[tokio::test]
async fn reads_unknown_statuses_and_null_timestamps() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "browser_id": "B1", "status": "hibernating", "description": "", "os": "debian-13",
            "creation_timestamp": null
        })))
        .mount(&server)
        .await;
    let browser = client(&server).browsers().retrieve("B1").await.unwrap();
    assert_eq!(browser.status, BrowserStatus::Unknown);
    assert_eq!(browser.creation_timestamp, None);
}

#[tokio::test]
async fn escapes_browser_ids() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "browser_id": "a/b", "status": "running", "description": "", "os": "debian-13",
            "creation_timestamp": null
        })))
        .mount(&server)
        .await;
    client(&server).browsers().retrieve("a/b c").await.unwrap();
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests[0].url.path(), "/api/v1/browsers/a%2Fb%20c");
}

#[tokio::test]
async fn rejects_a_missing_browser_id() {
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url("http://h")
        .build()
        .unwrap();
    let err = client.browsers().retrieve("").await.unwrap_err();
    let Error::InvalidArgument(message) = &err else {
        panic!("{err:?}")
    };
    assert!(message.contains("browser id"), "{message}");
    assert!(client.browsers().connect_url("").is_err());
}

#[test]
fn builds_the_cdp_websocket_url() {
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url("https://rb.example/")
        .build()
        .unwrap();
    assert_eq!(
        client.browsers().connect_url("B1").unwrap(),
        "wss://rb.example/api/v1/browsers/B1/cdp"
    );
    let local = RemoteBrowser::builder()
        .api_key("sk")
        .base_url("http://localhost:3000")
        .build()
        .unwrap();
    assert_eq!(
        local.browsers().connect_url("B1").unwrap(),
        "ws://localhost:3000/api/v1/browsers/B1/cdp"
    );
    let headers = local.auth_headers();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers["authorization"], "Bearer sk");
    assert!(headers["authorization"].is_sensitive());
}

#[test]
fn keeps_a_path_in_the_base_url() {
    let client = RemoteBrowser::builder()
        .api_key("sk")
        .base_url("https://rb.example/proxy/")
        .build()
        .unwrap();
    assert_eq!(
        client.browsers().connect_url("B1").unwrap(),
        "wss://rb.example/proxy/api/v1/browsers/B1/cdp"
    );
}
