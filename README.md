# Remote Browser Rust SDK

Rust client for the [Remote Browser REST API](https://remotebrowser.ai/api/).

It is async and runs on [Tokio](https://tokio.rs). It uses `reqwest` with rustls, so it does not need OpenSSL. Requires Rust 1.88 or later.

## Installation

```bash
cargo add remotebrowser
cargo add tokio --features macros,rt-multi-thread
```

## Usage

```rust
use remotebrowser::{CreateParams, RemoteBrowser};

#[tokio::main]
async fn main() -> Result<(), remotebrowser::Error> {
    let client = RemoteBrowser::builder()
        .api_key(std::env::var("REMOTEBROWSER_API_KEY").unwrap()) // default, can be omitted
        .base_url(std::env::var("REMOTEBROWSER_URL").unwrap()) // default, can be omitted
        .build()?;

    let params = CreateParams {
        os: Some("ubuntu-26.04".into()),
        browser: Some("chrome".into()),
        ..Default::default()
    };
    let browser_id = client.browsers().create(&params).await?.browser_id;
    let browser = client.browsers().retrieve(&browser_id).await?;
    println!("{:?}", browser.status); // Starting, Running, ...
    Ok(())
}
```

`RemoteBrowser::new()` is the short form: it reads both environment variables and uses the defaults for the rest.

Responses are typed structs, such as `Browser`, `BrowserStatusResponse`, `BrowserConfig` and `Handle`. See [`examples/quickstart.rs`](examples/quickstart.rs) for a full run: launch, wait until running, connect, terminate.

## Connect over CDP

### Authenticated CDP

Use this way whenever you can. `connect_url` gives the WebSocket URL of the [CDP](https://chromedevtools.github.io/devtools-protocol/) endpoint, and `auth_headers` gives the `Authorization` header that the connection needs. The API key never appears in the URL.

This example uses [`tokio-tungstenite`](https://crates.io/crates/tokio-tungstenite) to send one CDP command:

```rust
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

let mut request = client.browsers().connect_url(&browser_id)?.into_client_request()?;
request.headers_mut().extend(client.auth_headers());

let (mut socket, _) = tokio_tungstenite::connect_async(request).await?;
socket.send(Message::text(r#"{"id": 1, "method": "Browser.getVersion"}"#)).await?;
println!("{}", socket.next().await.unwrap()?); // {"id":1,"result":{"product":"Chrome/...", ...}}
```

The full program is in [`examples/cdp.rs`](examples/cdp.rs). Any CDP library that can send a header on the WebSocket upgrade works the same way.

### Temporary CDP

For tools that cannot send the `Authorization` header, `create_handle` makes a temporary CDP URL that needs no header:

```rust
use remotebrowser::HandleParams;

let params = HandleParams {
    ttl_seconds: Some(60), // default 7200 (2 hours), at most 86400
    usage_count: Some(1),  // default 1, a one-time URL; at most 100
};
let handle = client.browsers().create_handle(&browser_id, &params).await?;
connect_your_tool(&handle.cdp_url);
```

> [!WARNING]
> The handle URL is a secret: anyone who holds it can drive the browser, and a URL is easy to leak, for example in logs, shell history, or error messages. Keep both limits as low as your tool allows. The `Debug` output of `Handle` hides the URL for this reason.

## API

| Method                                           | Endpoint                                                                     |
| ------------------------------------------------ | ---------------------------------------------------------------------------- |
| `client.browsers().create(&params)`              | `POST /api/v1/browsers`                                                      |
| `client.browsers().list()`                       | `GET /api/v1/browsers`                                                       |
| `client.browsers().retrieve(id)`                 | `GET /api/v1/browsers/{id}`                                                  |
| `client.browsers().delete(id)`                   | `DELETE /api/v1/browsers/{id}`                                               |
| `client.browsers().suspend(id)`                  | `POST /api/v1/browsers/{id}/suspend`                                         |
| `client.browsers().resume(id)`                   | `POST /api/v1/browsers/{id}/resume`                                          |
| `client.browsers().config().retrieve(id)`        | `GET /api/v1/browsers/{id}/config`                                           |
| `client.browsers().config().update(id, proxy)`   | `PATCH /api/v1/browsers/{id}/config`                                         |
| `client.browsers().create_handle(id, &params)`   | `POST /api/v1/browsers/{id}/handles`                                         |
| `client.browsers().connect_url(id)`              | WebSocket URL for [CDP](https://chromedevtools.github.io/devtools-protocol/) |
| `client.auth_headers()`                          | The `Authorization` header for CDP                                           |

`CreateParams` has the fields `name`, `description`, `os`, `browser`, `screen_resolution`, `screen_scale`, `webgl`, `fonts`, and `proxy`. Each one left as `None` takes the server's default. `config().update(id, None)` removes the proxy, so the browser connects directly again.

To change the timeout, the retries, or the headers for some calls, use `with_options`. It returns a copy of the client and leaves the original as it is:

```rust
use std::time::Duration;
use remotebrowser::RequestOptions;

let options = RequestOptions::new()
    .timeout(Duration::from_secs(5))
    .max_retries(0)
    .header("X-Request-Id", "42")?;
let ids = client.with_options(options).browsers().list().await?;
```

## Handling errors

Every method returns `Result<_, remotebrowser::Error>`. An error status gives a variant that holds an `ApiError`, which has `status`, `body` (the parsed response body), and `headers`. `Error` also has the methods `status()`, `body()` and `headers()`, which return `None` when no response arrived.

```rust
use remotebrowser::Error;

match client.browsers().resume(&browser_id).await {
    Ok(_) => println!("Resumed"),
    Err(Error::Conflict(err)) => println!("Browser is {}", err.body["status"]),
    Err(err) => return Err(err),
}
```

| Status code | Error variant                |
| ----------- | ---------------------------- |
| 400         | `Error::BadRequest`          |
| 401         | `Error::Authentication`      |
| 403         | `Error::PermissionDenied`    |
| 404         | `Error::NotFound`            |
| 409         | `Error::Conflict`            |
| 422         | `Error::UnprocessableEntity` |
| 429         | `Error::RateLimit`           |
| >=500       | `Error::InternalServer`      |
| Other       | `Error::Status`              |
| N/A         | `Error::Connection`          |

A timeout gives `Error::Timeout`. A missing API key or base URL gives `Error::MissingConfig`. An empty browser id, or a header name or value that is not valid, gives `Error::InvalidArgument`. A success response with a body that does not match the API gives `Error::InvalidResponse`.

## Retries and timeouts

Connection errors, timeouts, 408, 429, and 5xx responses are retried 2 times by default, with exponential backoff. The `Retry-After` header is respected. 409 is not retried because it means the browser is in the wrong state.

Each request times out after 60 seconds without a response by default.

```rust
let client = RemoteBrowser::builder()
    .max_retries(0)
    .timeout(Duration::from_secs(20))
    .build()?;
```

## Development

The tests use a mock HTTP server, so they need no API key:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The end-to-end test launches real browsers. It runs only when asked, with `REMOTEBROWSER_API_KEY` and `REMOTEBROWSER_URL` set:

```bash
cargo test --test e2e -- --ignored
cargo run --example quickstart
cargo run --example cdp
```

## License

MIT
