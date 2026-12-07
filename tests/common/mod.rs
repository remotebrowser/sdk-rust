#![allow(dead_code)]

use remotebrowser::RemoteBrowser;
use wiremock::MockServer;

pub fn client(server: &MockServer) -> RemoteBrowser {
    RemoteBrowser::builder()
        .api_key("sk-1")
        .base_url(server.uri())
        .build()
        .unwrap()
}

pub async fn calls(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| format!("{} {}", r.method, r.url.path()))
        .collect()
}
