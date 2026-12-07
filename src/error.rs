use std::fmt;

use reqwest::header::HeaderMap;
use reqwest::StatusCode;
use serde_json::Value;

const RETRYABLE_STATUSES: [StatusCode; 2] = [StatusCode::REQUEST_TIMEOUT, StatusCode::TOO_MANY_REQUESTS];

/// The error type of every call of the SDK.
///
/// A response with an error status gives one of the variants that hold an [`ApiError`],
/// so you can match on the case you want to handle:
///
/// ```no_run
/// # async fn run(client: remotebrowser::RemoteBrowser) -> Result<(), remotebrowser::Error> {
/// use remotebrowser::Error;
///
/// match client.browsers().resume("B5xqk2m").await {
///     Ok(browser) => println!("Browser is {:?}", browser.status),
///     Err(Error::Conflict(err)) => println!("Browser is {}", err.body["status"]),
///     Err(err) => return Err(err),
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// HTTP 400: the request is not valid, for example an unknown setting.
    #[error("{0}")]
    BadRequest(ApiError),
    /// HTTP 401: the API key is missing, wrong or expired.
    #[error("{0}")]
    Authentication(ApiError),
    /// HTTP 403: the key may not do this, for example terminate another person's browser.
    #[error("{0}")]
    PermissionDenied(ApiError),
    /// HTTP 404: the browser does not exist.
    #[error("{0}")]
    NotFound(ApiError),
    /// HTTP 409: the browser is in the wrong state for the action. The body has its `status`.
    #[error("{0}")]
    Conflict(ApiError),
    /// HTTP 422.
    #[error("{0}")]
    UnprocessableEntity(ApiError),
    /// HTTP 429: too many requests. The `Retry-After` header says how many seconds to wait.
    #[error("{0}")]
    RateLimit(ApiError),
    /// HTTP 500 or higher.
    #[error("{0}")]
    InternalServer(ApiError),
    /// Any other error status.
    #[error("{0}")]
    Status(ApiError),
    /// The request got no response, for example because the server is down.
    #[error("Connection error.")]
    Connection(#[source] BoxError),
    /// The request got no response in time.
    #[error("Request timed out.")]
    Timeout(#[source] BoxError),
    /// The API key or the base URL is not set.
    #[error("{0}")]
    MissingConfig(String),
    /// An argument is not valid, for example an empty browser id or a header name with spaces.
    #[error("{0}")]
    InvalidArgument(String),
    /// The server answered with success, but the body is not what the API documents.
    #[error("The response body is not valid: {source}")]
    InvalidResponse {
        /// Why the body could not be read.
        #[source]
        source: serde_json::Error,
        /// The body as it came.
        body: Value,
    },
}

/// The source of an [`Error::Connection`] or an [`Error::Timeout`].
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

impl Error {
    /// The HTTP status code, or `None` when no error response arrived.
    pub fn status(&self) -> Option<u16> {
        self.api_error().map(|err| err.status)
    }

    /// The parsed body of the error response: JSON, a string for a body that is not JSON,
    /// or `Null` for an empty body. `None` when no error response arrived.
    pub fn body(&self) -> Option<&Value> {
        self.api_error().map(|err| &err.body)
    }

    /// The headers of the error response, or `None` when no error response arrived.
    pub fn headers(&self) -> Option<&HeaderMap> {
        self.api_error().map(|err| &err.headers)
    }

    /// The error response, for any error status.
    pub fn api_error(&self) -> Option<&ApiError> {
        match self {
            Error::BadRequest(err)
            | Error::Authentication(err)
            | Error::PermissionDenied(err)
            | Error::NotFound(err)
            | Error::Conflict(err)
            | Error::UnprocessableEntity(err)
            | Error::RateLimit(err)
            | Error::InternalServer(err)
            | Error::Status(err) => Some(err),
            _ => None,
        }
    }

    pub(crate) fn from_status(status: u16, body: Value, headers: HeaderMap) -> Error {
        let err = ApiError { status, body, headers };
        match status {
            400 => Error::BadRequest(err),
            401 => Error::Authentication(err),
            403 => Error::PermissionDenied(err),
            404 => Error::NotFound(err),
            409 => Error::Conflict(err),
            422 => Error::UnprocessableEntity(err),
            429 => Error::RateLimit(err),
            500.. => Error::InternalServer(err),
            _ => Error::Status(err),
        }
    }

    pub(crate) fn should_retry(&self) -> bool {
        match self {
            Error::Connection(_) | Error::Timeout(_) => true,
            _ => self
                .status()
                .and_then(|code| StatusCode::from_u16(code).ok())
                .is_some_and(|status| RETRYABLE_STATUSES.contains(&status) || status.is_server_error()),
        }
    }
}

/// An error response from the API.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ApiError {
    /// The HTTP status code.
    pub status: u16,
    /// The parsed body: JSON, a string for a body that is not JSON, or `Null` for an empty body.
    pub body: Value,
    /// The response headers.
    pub headers: HeaderMap,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let detail = match &self.body {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            Value::Object(fields) => ["error", "message"]
                .iter()
                .find_map(|key| fields.get(*key).and_then(Value::as_str).filter(|text| !text.is_empty()))
                .map_or_else(|| self.body.to_string(), str::to_string),
            other => other.to_string(),
        };
        if detail.is_empty() {
            write!(f, "{} status code (no body)", self.status)
        } else {
            write!(f, "{} {}", self.status, detail)
        }
    }
}

impl std::error::Error for ApiError {}
