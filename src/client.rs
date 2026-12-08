use std::collections::HashMap;
use std::fmt;
use std::hash::BuildHasher;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::browsers::Browsers;
use crate::error::Error;

/// How long to wait for the server, per attempt, by default.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// How many times to retry a failed request by default.
pub const DEFAULT_MAX_RETRIES: u32 = 2;
/// The wait before the first retry, when the server sends no `Retry-After`. It doubles with each retry.
pub const INITIAL_RETRY_DELAY: Duration = Duration::from_millis(500);
/// The longest wait between retries, when the server sends no `Retry-After`.
pub const MAX_BACKOFF_DELAY: Duration = Duration::from_secs(8);
/// Each backoff wait is made shorter by a random part of it, up to this fraction.
pub const MAX_JITTER: f64 = 0.25;
const MAX_HONORED_RETRY_AFTER: Duration = Duration::from_secs(60);

/// Client for the Remote Browser REST API.
///
/// Cloning it is cheap, and the clones share their connections.
#[derive(Clone)]
pub struct RemoteBrowser {
    api_key: String,
    base_url: Url,
    timeout: Duration,
    max_retries: u32,
    headers: HeaderMap,
    http: reqwest::Client,
}

impl RemoteBrowser {
    /// A client that reads the API key from `REMOTEBROWSER_API_KEY` and the base URL
    /// from `REMOTEBROWSER_URL`, with the default timeout and retries.
    pub fn new() -> Result<Self, Error> {
        Self::builder().build()
    }

    /// A builder to set the API key, base URL, timeout, retries and headers.
    pub fn builder() -> RemoteBrowserBuilder {
        RemoteBrowserBuilder::default()
    }

    /// A copy of the client that uses other request options, for one call or more:
    ///
    /// ```no_run
    /// # async fn run(client: remotebrowser::RemoteBrowser) -> Result<(), remotebrowser::Error> {
    /// use std::time::Duration;
    /// use remotebrowser::RequestOptions;
    ///
    /// let options = RequestOptions::new().timeout(Duration::from_secs(5)).max_retries(0);
    /// let ids = client.with_options(options).browsers().list().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_options(&self, options: RequestOptions) -> RemoteBrowser {
        let mut client = self.clone();
        if let Some(timeout) = options.timeout {
            client.timeout = timeout;
        }
        if let Some(max_retries) = options.max_retries {
            client.max_retries = max_retries;
        }
        client.headers.extend(options.headers);
        client
    }

    /// The browsers of the API key's workspace.
    pub fn browsers(&self) -> Browsers<'_> {
        Browsers::new(self)
    }

    /// Headers for connections the SDK does not make itself, such as CDP over WebSocket.
    pub fn auth_headers(&self) -> HashMap<String, String> {
        HashMap::from([("Authorization".to_string(), format!("Bearer {}", self.api_key))])
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub(crate) fn endpoint(&self, path: &str) -> Url {
        let mut url = self.base_url.clone();
        let full_path = format!("{}{path}", url.path().trim_end_matches('/'));
        url.set_path(&full_path);
        url
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn max_retries(&self) -> u32 {
        self.max_retries
    }

    /// Send a request and parse the JSON response. A `body` of `None` sends no body.
    ///
    /// Use it for API calls that the SDK does not have a method for yet.
    pub async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, Error> {
        self.request_with_body(method, path, body).await
    }

    pub(crate) async fn request_with_body<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&impl Serialize>,
    ) -> Result<T, Error> {
        let body = body
            .map(serde_json::to_string)
            .transpose()
            .map_err(|err| Error::InvalidArgument(format!("Cannot serialize the request body: {err}")))?;
        let mut attempt = 0;
        let value = loop {
            match self.send(method.clone(), path, body.clone()).await {
                Ok(value) => break value,
                Err(err) if attempt < self.max_retries && err.should_retry() => {
                    tokio::time::sleep(retry_delay(&err, attempt)).await;
                    attempt += 1;
                }
                Err(err) => return Err(err),
            }
        };
        serde_json::from_value(value.clone()).map_err(|source| Error::InvalidResponse { source, body: value })
    }

    async fn send(&self, method: Method, path: &str, body: Option<String>) -> Result<Value, Error> {
        let mut request = self
            .http
            .request(method, self.endpoint(path))
            .headers(self.headers.clone())
            .timeout(self.timeout);
        if let Some(body) = body {
            request = request.header(CONTENT_TYPE, "application/json").body(body);
        }
        let response = request.send().await.map_err(transport_error)?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let text = response.text().await.map_err(transport_error)?;

        let value = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        if status >= 400 {
            return Err(Error::from_status(status, value, headers));
        }
        Ok(value)
    }
}

impl fmt::Debug for RemoteBrowser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteBrowser")
            .field("base_url", &self.base_url.as_str())
            .field("timeout", &self.timeout)
            .field("max_retries", &self.max_retries)
            .finish_non_exhaustive()
    }
}

fn transport_error(err: reqwest::Error) -> Error {
    if err.is_timeout() {
        Error::Timeout(err.into())
    } else {
        Error::Connection(err.into())
    }
}

fn insert_header(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), Error> {
    let header_name =
        HeaderName::try_from(name).map_err(|_| Error::InvalidArgument(format!("Invalid header name: {name:?}")))?;
    let header_value = HeaderValue::try_from(value)
        .map_err(|_| Error::InvalidArgument(format!("Invalid value for the header {name:?}")))?;
    headers.insert(header_name, header_value);
    Ok(())
}

fn retry_delay(err: &Error, attempt: u32) -> Duration {
    let retry_after = err
        .headers()
        .and_then(|headers| headers.get("retry-after"))
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.trim().parse::<f64>().ok())
        .filter(|seconds| (0.0..=MAX_HONORED_RETRY_AFTER.as_secs_f64()).contains(seconds));
    if let Some(seconds) = retry_after {
        return Duration::from_secs_f64(seconds);
    }
    let backoff = INITIAL_RETRY_DELAY
        .saturating_mul(2u32.saturating_pow(attempt))
        .min(MAX_BACKOFF_DELAY);
    with_jitter(backoff)
}

fn with_jitter(base: Duration) -> Duration {
    let random = std::collections::hash_map::RandomState::new().hash_one(());
    let fraction_of_max = random as f64 / u64::MAX as f64;
    base.mul_f64(1.0 - MAX_JITTER * fraction_of_max)
}

/// Options for one call or more, used with [`RemoteBrowser::with_options`].
#[derive(Debug, Clone, Default)]
pub struct RequestOptions {
    timeout: Option<Duration>,
    max_retries: Option<u32>,
    headers: HeaderMap,
}

impl RequestOptions {
    pub fn new() -> Self {
        Self::default()
    }

    /// How long to wait for the server, per attempt.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// How many times to retry a failed request.
    pub fn max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = Some(max_retries);
        self
    }

    /// A header to send. It replaces a header of the same name.
    ///
    /// Fails with [`Error::InvalidArgument`] if the name or the value is not valid in a header.
    pub fn header(mut self, name: &str, value: &str) -> Result<Self, Error> {
        insert_header(&mut self.headers, name, value)?;
        Ok(self)
    }
}

/// Builds a [`RemoteBrowser`]. Get one with [`RemoteBrowser::builder`].
#[derive(Default)]
pub struct RemoteBrowserBuilder {
    api_key: Option<String>,
    base_url: Option<String>,
    timeout: Option<Duration>,
    max_retries: Option<u32>,
    headers: HeaderMap,
}

impl fmt::Debug for RemoteBrowserBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteBrowserBuilder")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("max_retries", &self.max_retries)
            .finish_non_exhaustive()
    }
}

impl RemoteBrowserBuilder {
    /// Default: the `REMOTEBROWSER_API_KEY` environment variable.
    pub fn api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    /// Default: the `REMOTEBROWSER_URL` environment variable.
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    /// How long to wait for the server, per attempt. Default 60 seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// How many times to retry a failed request. Default 2.
    pub fn max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = Some(max_retries);
        self
    }

    /// A header to send with every request.
    ///
    /// Fails with [`Error::InvalidArgument`] if the name or the value is not valid in a header.
    pub fn default_header(mut self, name: &str, value: &str) -> Result<Self, Error> {
        insert_header(&mut self.headers, name, value)?;
        Ok(self)
    }

    pub fn build(self) -> Result<RemoteBrowser, Error> {
        let api_key = self
            .api_key
            .or_else(|| std::env::var("REMOTEBROWSER_API_KEY").ok())
            .filter(|key| !key.is_empty())
            .ok_or_else(|| {
                Error::MissingConfig(
                    "The REMOTEBROWSER_API_KEY environment variable is missing or empty; either provide it, \
                     or set the API key with RemoteBrowser::builder().api_key(...)."
                        .into(),
                )
            })?;
        let base_url = self
            .base_url
            .or_else(|| std::env::var("REMOTEBROWSER_URL").ok())
            .filter(|url| !url.is_empty())
            .ok_or_else(|| {
                Error::MissingConfig(
                    "The REMOTEBROWSER_URL environment variable is missing or empty; either provide it, \
                     or set the base URL with RemoteBrowser::builder().base_url(...)."
                        .into(),
                )
            })?;
        let base_url = match Url::parse(&base_url) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => url,
            _ => {
                return Err(Error::InvalidArgument(format!(
                    "The base URL is not a valid http:// or https:// URL: {base_url:?}"
                )))
            }
        };

        let mut auth = HeaderValue::try_from(format!("Bearer {api_key}")).map_err(|_| {
            Error::InvalidArgument("The API key has characters that are not allowed in a header".into())
        })?;
        auth.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static(concat!("remotebrowser-rust/", env!("CARGO_PKG_VERSION"))),
        );
        headers.insert(AUTHORIZATION, auth);
        headers.extend(self.headers);

        let http = reqwest::Client::builder()
            .build()
            .map_err(|err| Error::InvalidArgument(format!("Cannot create the HTTP client: {err}")))?;
        Ok(RemoteBrowser {
            api_key,
            base_url,
            timeout: self.timeout.unwrap_or(DEFAULT_TIMEOUT),
            max_retries: self.max_retries.unwrap_or(DEFAULT_MAX_RETRIES),
            headers,
            http,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_with_retry_after(value: &str) -> Error {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", HeaderValue::from_str(value).unwrap());
        Error::from_status(429, Value::Null, headers)
    }

    #[test]
    fn backoff_doubles_up_to_8_seconds_with_jitter() {
        let err = Error::from_status(503, Value::Null, HeaderMap::new());
        for (attempt, base) in [
            (0, 0.5),
            (1, 1.0),
            (2, 2.0),
            (3, 4.0),
            (4, 8.0),
            (10, 8.0),
            (u32::MAX, 8.0),
        ] {
            let delay = retry_delay(&err, attempt).as_secs_f64();
            assert!(
                delay >= base * (1.0 - MAX_JITTER) && delay <= base,
                "attempt {attempt}: {delay}"
            );
        }
    }

    #[test]
    fn uses_retry_after_up_to_60_seconds_and_ignores_longer() {
        assert_eq!(retry_delay(&error_with_retry_after("3"), 0), Duration::from_secs(3));
        assert_eq!(
            retry_delay(&error_with_retry_after("0.5"), 2),
            Duration::from_millis(500)
        );
        assert_eq!(retry_delay(&error_with_retry_after("60"), 0), Duration::from_secs(60));
        for ignored in ["61", "-1", "soon", "Wed, 21 Oct 2026 07:28:00 GMT"] {
            let delay = retry_delay(&error_with_retry_after(ignored), 0);
            assert!(delay <= Duration::from_millis(500), "{ignored}: {delay:?}");
        }
    }

    #[test]
    fn retries_only_what_can_succeed_later() {
        let status = |code| Error::from_status(code, Value::Null, HeaderMap::new()).should_retry();
        assert!(status(408) && status(429) && status(500) && status(503));
        assert!(!status(400) && !status(404) && !status(409) && !status(422));
        assert!(Error::Connection("down".into()).should_retry());
        assert!(Error::Timeout("slow".into()).should_retry());
        assert!(!Error::MissingConfig(String::new()).should_retry());
    }
}
