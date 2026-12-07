use std::fmt;

use serde::{Deserialize, Serialize};

/// The state of a browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum BrowserStatus {
    Starting,
    Running,
    Suspended,
    Error,
    Terminated,
    /// A status that this version of the SDK does not know yet.
    #[serde(other)]
    Unknown,
}

/// The answer of `create`, `delete`, `suspend` and `resume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BrowserStatusResponse {
    pub browser_id: String,
    pub status: BrowserStatus,
}

/// A browser, as `retrieve` returns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Browser {
    pub browser_id: String,
    pub status: BrowserStatus,
    /// The description given at launch, or an empty string.
    #[serde(default)]
    pub description: String,
    /// The full name of the OS, such as `debian-13`, even when the launch used a short name.
    #[serde(default)]
    pub os: String,
    /// The launch time in milliseconds since the Unix epoch. `None` for a browser launched
    /// before the server kept it.
    pub creation_timestamp: Option<i64>,
}

/// The settings of a browser that can change while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BrowserConfig {
    pub browser_id: String,
    /// The proxy URL, with the password hidden, or `None` for a direct connection.
    pub proxy: Option<String>,
}

/// The launch settings for [`Browsers::create`](crate::Browsers::create).
///
/// Every setting is optional; one left as `None` takes the server's default.
///
/// ```
/// let params = remotebrowser::CreateParams {
///     os: Some("ubuntu-26.04".into()),
///     browser: Some("chrome".into()),
///     ..Default::default()
/// };
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateParams {
    /// 1 to 80 characters. Default: a random name, like `calm-otter`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Up to 140 characters. Default: empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `debian-13`, `ubuntu-26.04` or `fedora-44`. Default `debian-13`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// `chromium` or `chrome` (Google Chrome). Default `chromium`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    /// `full-hd` (1920×1080), `wuxga` (1920×1200), `qhd` (2560×1440) or `4k` (3840×2160).
    /// Default `full-hd`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_resolution: Option<String>,
    /// 100, 125, 150, 175 or 200 percent. Default 150.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_scale: Option<u16>,
    /// Default `true`. The browser draws WebGL on the CPU, which is slow, so set it to
    /// `false` if you do not need WebGL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webgl: Option<bool>,
    /// A comma-separated list of `-Name` items that hide fonts, such as `-FreeMono,-Hack`.
    /// Default: every font is visible.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fonts: Option<String>,
    /// An `http://`, `socks4://` or `socks5://` URL. Default: a direct connection.
    /// It is the only setting that can change later, with `config().update`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
}

/// The limits of a temporary CDP handle, for [`Browsers::create_handle`](crate::Browsers::create_handle).
///
/// Keep both as low as your tool allows, because anyone who holds the handle URL can drive the browser.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandleParams {
    /// Seconds until the handle expires, 1 to 86400. Default 7200 (2 hours).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u32>,
    /// How many connection attempts the handle allows, 1 to 100. Default 1, a one-time URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_count: Option<u32>,
}

/// A temporary CDP handle.
///
/// `cdp_url` is a secret: anyone who holds it can drive the browser, and a URL is easy to
/// leak, for example in logs, shell history or error messages. For this reason the `Debug`
/// output hides it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Handle {
    pub handle_id: String,
    /// When the handle expires, in milliseconds since the Unix epoch.
    pub expires_timestamp: i64,
    /// How many connection attempts the handle allows.
    pub usage_count: u32,
    /// The WebSocket URL to connect to, with no header. The server shows it only once.
    pub cdp_url: String,
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle")
            .field("handle_id", &self.handle_id)
            .field("expires_timestamp", &self.expires_timestamp)
            .field("usage_count", &self.usage_count)
            .field("cdp_url", &"<hidden>")
            .finish()
    }
}
