#[tokio::test]
async fn browser() -> anyhow::Result<()> {
    let _ = iroh_relay::tls::default_provider()
        .as_ref()
        .clone()
        .install_default();
    let root = tempfile::tempdir()?;
    let source = root.path().join("one.mov");
    let data = vec![21; 5_000_010];
    std::fs::write(&source, &data)?;
    let bridge =
        web_bridge::Bridge::start([127, 0, 0, 1].into(), root.path().into(), vec![source]).await?;
    let client = reqwest::Client::new();
    let base = &bridge.url;
    let file = format!("{base}file/0");
    let partial = client
        .get(&file)
        .header("range", "bytes=1000-1999")
        .send()
        .await?;
    assert_eq!(partial.status(), 206);
    assert_eq!(
        partial.headers()["content-range"],
        "bytes 1000-1999/5000010"
    );
    let tag = partial.headers()["etag"].clone();
    assert_eq!(partial.bytes().await?, &data[1000..2000]);
    let tail = client
        .get(&file)
        .header("range", "bytes=-10")
        .header("if-range", tag)
        .send()
        .await?;
    assert_eq!(tail.bytes().await?, &data[data.len() - 10..]);
    assert_eq!(
        client
            .get(&file)
            .header("range", "bytes=9000000-")
            .send()
            .await?
            .status(),
        416
    );
    assert_eq!(
        client
            .get(&file)
            .header("range", "bytes=1-")
            .header("if-range", "old")
            .send()
            .await?
            .status(),
        200
    );
    let origin = base.trim_end_matches('/').rsplit_once('/').unwrap().0;
    for path in ["", "wrong/"] {
        assert_eq!(
            client
                .get(format!("{origin}/{path}file/0"))
                .send()
                .await?
                .status(),
            404
        );
        assert_eq!(
            client
                .put(format!("{origin}/{path}upload/test"))
                .send()
                .await?
                .status(),
            404
        );
    }
    assert_eq!(client.get(base).send().await?.status(), 200);
    assert_eq!(
        client
            .put(format!("{base}upload/new.mov"))
            .body(data.clone())
            .send()
            .await?
            .status(),
        201
    );
    assert_eq!(
        std::fs::read(root.path().join("new.mov"))?,
        client
            .get(format!("{base}file/0"))
            .send()
            .await?
            .bytes()
            .await?
    );
    assert_eq!(
        client
            .put(format!("{base}upload/new.mov"))
            .send()
            .await?
            .status(),
        409
    );
    Ok(())
}

#[tokio::test]
async fn closing_bridge_revokes_session() -> anyhow::Result<()> {
    let _ = iroh_relay::tls::default_provider()
        .as_ref()
        .clone()
        .install_default();
    let d = tempfile::tempdir()?;
    let bridge = web_bridge::Bridge::start([127, 0, 0, 1].into(), d.path().into(), vec![]).await?;
    let url = bridge.url.clone();
    let client = reqwest::Client::new();
    assert!(client.get(&url).send().await?.status().is_success());
    drop(bridge);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(client.get(url).send().await.is_err());
    Ok(())
}
