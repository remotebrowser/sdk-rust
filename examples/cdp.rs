use std::time::{Duration, Instant};

use playwright_rs::{ConnectOverCdpOptions, Playwright};
use remotebrowser::{BrowserStatus, CreateParams, RemoteBrowser};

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

    let playwright = Playwright::launch().await?;
    let options = ConnectOverCdpOptions::new().headers(client.auth_headers());
    let browser = playwright
        .chromium()
        .connect_over_cdp(&client.browsers().connect_url(browser_id)?, options)
        .await?;
    let page = browser.contexts()[0].new_page().await?;
    page.goto("https://example.com", None).await?;
    println!("{}", page.title().await?);
    browser.close().await?;
    Ok(())
}
