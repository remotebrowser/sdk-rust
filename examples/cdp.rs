use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use remotebrowser::{BrowserStatus, CreateParams, HandleParams, RemoteBrowser};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    let client = RemoteBrowser::new()?;
    let params = CreateParams {
        webgl: Some(false),
        ..Default::default()
    };
    let browser_id = client.browsers().create(&params).await?.browser_id;
    let result = drive(&client, &browser_id).await;
    client.browsers().delete(&browser_id).await?;
    result
}

async fn drive(client: &RemoteBrowser, browser_id: &str) -> Result<(), BoxError> {
    let started = Instant::now();
    while client.browsers().retrieve(browser_id).await?.status != BrowserStatus::Running {
        if started.elapsed() > Duration::from_secs(180) {
            return Err("the browser did not start".into());
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    let mut request = client.browsers().connect_url(browser_id)?.into_client_request()?;
    request.headers_mut().extend(client.auth_headers());
    println!("With the API key: {}", browser_version(request).await?);

    let params = HandleParams {
        ttl_seconds: Some(60),
        usage_count: Some(1),
    };
    let handle = client.browsers().create_handle(browser_id, &params).await?;
    println!(
        "With a handle: {}",
        browser_version(handle.cdp_url.into_client_request()?).await?
    );
    Ok(())
}

async fn browser_version(
    request: tokio_tungstenite::tungstenite::handshake::client::Request,
) -> Result<String, BoxError> {
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await?;
    let command = json!({"id": 1, "method": "Browser.getVersion"});
    socket.send(Message::text(command.to_string())).await?;
    while let Some(message) = socket.next().await {
        if let Message::Text(text) = message? {
            let reply: Value = serde_json::from_str(&text)?;
            if reply["id"] == 1 {
                socket.close(None).await?;
                return Ok(reply["result"]["product"].as_str().unwrap_or_default().to_string());
            }
        }
    }
    Err("the connection closed before the reply".into())
}
