use std::time::{Duration, Instant};

use remotebrowser::{BrowserStatus, CreateParams, Error, HandleParams, RemoteBrowser};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let client = RemoteBrowser::new()?;
    let browsers = client.browsers();

    let params = CreateParams {
        name: Some("rust-quickstart".into()),
        webgl: Some(false),
        ..Default::default()
    };
    let browser_id = browsers.create(&params).await?.browser_id;
    println!("Launched {browser_id}");

    let result = use_browser(&client, &browser_id).await;
    let deleted = browsers.delete(&browser_id).await?;
    println!("{browser_id} is {:?}", deleted.status);
    result
}

async fn use_browser(client: &RemoteBrowser, browser_id: &str) -> Result<(), Error> {
    let browsers = client.browsers();
    let started = Instant::now();
    loop {
        let browser = browsers.retrieve(browser_id).await?;
        match browser.status {
            BrowserStatus::Running => break,
            BrowserStatus::Starting if started.elapsed() < Duration::from_secs(180) => {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            status => return Err(Error::InvalidArgument(format!("Browser did not start: {status:?}"))),
        }
    }
    println!("Running after {:.1} s", started.elapsed().as_secs_f64());

    println!("CDP URL: {}", browsers.connect_url(browser_id)?);

    let params = HandleParams {
        ttl_seconds: Some(60),
        usage_count: Some(1),
    };
    let handle = browsers.create_handle(browser_id, &params).await?;
    println!("Handle {} expires at {} ms", handle.handle_id, handle.expires_timestamp);
    Ok(())
}
