use std::time::{Duration, Instant};

use remotebrowser::{Browser, BrowserStatus, CreateParams, Error, RemoteBrowser};

async fn wait_for(client: &RemoteBrowser, id: &str, status: BrowserStatus) -> Browser {
    let started = Instant::now();
    loop {
        let browser = client.browsers().retrieve(id).await.unwrap();
        if browser.status == status {
            return browser;
        }
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "still {:?}",
            browser.status
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[tokio::test]
#[ignore = "launches a real browser; needs REMOTEBROWSER_API_KEY and REMOTEBROWSER_URL"]
async fn browser_lifecycle() {
    let client = RemoteBrowser::new().unwrap();
    let browsers = client.browsers();
    let params = CreateParams {
        name: Some("rust-e2e".into()),
        description: Some("Rust SDK test".into()),
        os: Some("DEBIAN13".into()),
        browser: Some("chromium".into()),
        screen_resolution: Some("wuxga".into()),
        screen_scale: Some(100),
        webgl: Some(false),
        fonts: Some("-FreeMono,-Hack".into()),
        ..Default::default()
    };
    let id = browsers.create(&params).await.unwrap().browser_id;
    assert!(browsers.list().await.unwrap().contains(&id));

    let browser = wait_for(&client, &id, BrowserStatus::Running).await;
    assert_eq!(browser.description, "Rust SDK test");
    assert_eq!(browser.os, "debian-13");
    assert!(browser.creation_timestamp.is_some());

    let config = browsers.config().update(&id, None).await.unwrap();
    assert_eq!(config.proxy, None);
    assert_eq!(browsers.config().retrieve(&id).await.unwrap().proxy, None);

    let err = browsers.resume(&id).await.unwrap_err();
    let Error::Conflict(conflict) = &err else {
        panic!("{err:?}")
    };
    assert_eq!(conflict.body["status"], "running");

    let bad = CreateParams {
        os: Some("beos".into()),
        ..Default::default()
    };
    let err = browsers.create(&bad).await.unwrap_err();
    assert!(matches!(err, Error::BadRequest(_)), "{err:?}");

    let bad_fonts = CreateParams {
        fonts: Some("-Free\tMono".into()),
        ..Default::default()
    };
    let err = browsers.create(&bad_fonts).await.unwrap_err();
    assert!(matches!(err, Error::BadRequest(_)), "{err:?}");

    assert_eq!(browsers.suspend(&id).await.unwrap().status, BrowserStatus::Suspended);
    browsers.resume(&id).await.unwrap();
    wait_for(&client, &id, BrowserStatus::Running).await;

    assert_eq!(browsers.delete(&id).await.unwrap().status, BrowserStatus::Terminated);
    assert!(!browsers.list().await.unwrap().contains(&id));
    let err = browsers.delete("Bnotthere").await.unwrap_err();
    assert!(matches!(err, Error::NotFound(_)), "{err:?}");
}

#[tokio::test]
#[ignore = "launches a real browser; needs REMOTEBROWSER_API_KEY and REMOTEBROWSER_URL"]
async fn rejects_a_wrong_api_key() {
    let client = RemoteBrowser::builder().api_key("sk-rb-v1-wrong").build().unwrap();
    let err = client.browsers().list().await.unwrap_err();
    assert!(matches!(err, Error::Authentication(_)), "{err:?}");
}
