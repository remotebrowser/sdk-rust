//! Rust client for the [Remote Browser REST API](https://remotebrowser.ai/api/).
//!
//! ```no_run
//! use remotebrowser::{CreateParams, RemoteBrowser};
//!
//! # async fn run() -> Result<(), remotebrowser::Error> {
//! let client = RemoteBrowser::new()?;
//!
//! let params = CreateParams {
//!     os: Some("ubuntu-26.04".into()),
//!     browser: Some("chrome".into()),
//!     ..Default::default()
//! };
//! let created = client.browsers().create(&params).await?;
//! let browser = client.browsers().retrieve(&created.browser_id).await?;
//! println!("{:?}", browser.status);
//! # Ok(())
//! # }
//! ```
//!
//! See the README for CDP, errors and retries.

mod browsers;
mod client;
mod error;
mod types;

pub use browsers::{Browsers, Config};
pub use client::{
    RemoteBrowser, RemoteBrowserBuilder, RequestOptions, DEFAULT_MAX_RETRIES, DEFAULT_TIMEOUT, INITIAL_RETRY_DELAY,
    MAX_BACKOFF_DELAY, MAX_JITTER,
};
pub use error::{ApiError, BoxError, Error};
pub use types::{Browser, BrowserConfig, BrowserStatus, BrowserStatusResponse, CreateParams, Handle, HandleParams};

/// The `reqwest` version this crate uses, for its `HeaderMap` and `Method` types.
pub use reqwest;
