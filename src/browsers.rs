use reqwest::Method;
use serde_json::{json, Value};

use crate::client::RemoteBrowser;
use crate::error::Error;
use crate::types::{Browser, BrowserConfig, BrowserStatusResponse, CreateParams, Handle, HandleParams};

const BROWSERS: &str = "/api/v1/browsers";

/// The browsers of the API key's workspace: `client.browsers()`.
#[derive(Debug, Clone, Copy)]
pub struct Browsers<'a> {
    client: &'a RemoteBrowser,
}

impl<'a> Browsers<'a> {
    pub(crate) fn new(client: &'a RemoteBrowser) -> Self {
        Browsers { client }
    }

    /// The settings of a browser that can change while it runs.
    pub fn config(&self) -> Config<'a> {
        Config { client: self.client }
    }

    /// Launch a browser. It is still starting when this returns.
    pub async fn create(&self, params: &CreateParams) -> Result<BrowserStatusResponse, Error> {
        self.client
            .request_with_body(Method::POST, BROWSERS, Some(params))
            .await
    }

    /// IDs of the starting and running browsers in the workspace.
    pub async fn list(&self) -> Result<Vec<String>, Error> {
        self.client.request(Method::GET, BROWSERS, None).await
    }

    /// The ID, status, description, OS and creation time of a browser.
    pub async fn retrieve(&self, browser_id: &str) -> Result<Browser, Error> {
        self.client
            .request(Method::GET, &browser_path(browser_id, "")?, None)
            .await
    }

    /// Terminate a browser. This cannot be undone.
    pub async fn delete(&self, browser_id: &str) -> Result<BrowserStatusResponse, Error> {
        self.client
            .request(Method::DELETE, &browser_path(browser_id, "")?, None)
            .await
    }

    /// Save the state of a running browser and stop it, so that it can be resumed later.
    pub async fn suspend(&self, browser_id: &str) -> Result<BrowserStatusResponse, Error> {
        self.client
            .request(Method::POST, &browser_path(browser_id, "/suspend")?, None)
            .await
    }

    /// Resume a suspended browser where it left off.
    pub async fn resume(&self, browser_id: &str) -> Result<BrowserStatusResponse, Error> {
        self.client
            .request(Method::POST, &browser_path(browser_id, "/resume")?, None)
            .await
    }

    /// WebSocket URL of the CDP endpoint.
    ///
    /// The connection needs the API key in the `Authorization` header, see
    /// [`RemoteBrowser::auth_headers`]. This is the secure way to connect, because the key
    /// never appears in the URL.
    pub fn connect_url(&self, browser_id: &str) -> Result<String, Error> {
        let mut url = self.client.endpoint(&browser_path(browser_id, "/cdp")?);
        let websocket_scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(websocket_scheme)
            .map_err(|()| Error::InvalidArgument(format!("Cannot make a WebSocket URL from {url}")))?;
        Ok(url.into())
    }

    /// Create a temporary CDP URL that needs no header, for tools that cannot send the
    /// `Authorization` header. Prefer [`connect_url`](Self::connect_url) when you can.
    ///
    /// The returned `cdp_url` is a secret: anyone who holds it can drive the browser, and a
    /// URL is easy to leak, for example in logs, shell history or error messages. Keep both
    /// limits in `params` as low as your tool allows.
    pub async fn create_handle(&self, browser_id: &str, params: &HandleParams) -> Result<Handle, Error> {
        let path = browser_path(browser_id, "/handles")?;
        self.client.request_with_body(Method::POST, &path, Some(params)).await
    }
}

/// The settings of a browser that can change while it runs: `client.browsers().config()`.
#[derive(Debug, Clone, Copy)]
pub struct Config<'a> {
    client: &'a RemoteBrowser,
}

impl Config<'_> {
    pub async fn retrieve(&self, browser_id: &str) -> Result<BrowserConfig, Error> {
        self.client
            .request(Method::GET, &browser_path(browser_id, "/config")?, None)
            .await
    }

    /// Set the proxy, or `None` to connect directly. Only a running browser can be configured.
    ///
    /// This ends all open connections of the browser, so requests in flight fail.
    pub async fn update(&self, browser_id: &str, proxy: Option<&str>) -> Result<BrowserConfig, Error> {
        let body: Value = json!({ "proxy": proxy });
        self.client
            .request(Method::PATCH, &browser_path(browser_id, "/config")?, Some(&body))
            .await
    }
}

fn browser_path(browser_id: &str, suffix: &str) -> Result<String, Error> {
    if browser_id.is_empty() {
        return Err(Error::InvalidArgument("A browser id is required".into()));
    }
    Ok(format!("{BROWSERS}/{}{suffix}", encode_path_segment(browser_id)))
}

fn encode_path_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
