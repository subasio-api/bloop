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
        201
    );
    // A different file with the same name is numbered; the first one is untouched.
    assert_eq!(std::fs::read(root.path().join("new.mov"))?, data);
    assert!(root.path().join("new (2).mov").exists());
    let mut uploads = bridge.take_uploads().unwrap();
    assert_eq!(uploads.recv().await.unwrap().1, data.len() as u64);
    assert!(uploads.recv().await.unwrap().0.ends_with("new (2).mov"));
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

#[tokio::test]
async fn batch_zip_and_retry() -> anyhow::Result<()> {
    use std::{
        fs,
        io::{Cursor, Read},
    };
    let _ = iroh_relay::tls::default_provider()
        .as_ref()
        .clone()
        .install_default();
    let root = tempfile::tempdir()?;
    let mut paths = Vec::new();
    for (dir, data) in [("a", "one"), ("b", "two")] {
        let parent = root.path().join(dir);
        fs::create_dir(&parent)?;
        let file = parent.join("photo.jpg");
        fs::write(&file, data)?;
        paths.push(file);
    }
    let bridge =
        web_bridge::Bridge::start([127, 0, 0, 1].into(), root.path().into(), paths).await?;
    let base = &bridge.url;
    let client = reqwest::Client::new();
    let prepare = |ids: &'static str| {
        client
            .post(format!("{base}batch"))
            .header("content-type", "application/json")
            .body(ids)
            .send()
    };
    for invalid in ["[]", "[0,0]", "[2]"] {
        assert_eq!(prepare(invalid).await?.status(), 400);
    }
    let id = prepare("[0,1]").await?.error_for_status()?.text().await?;
    let progress = || client.get(format!("{base}progress/{id}")).send();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let response = progress().await?.text().await?;
            if response.contains("ready") {
                break;
            }
            assert!(response.contains("preparing"));
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    let get = || client.get(format!("{base}get/{id}"));
    let first = get().header("range", "bytes=0-9").send().await?;
    assert_eq!(first.status(), 206);
    assert_eq!(
        first.headers()["content-disposition"],
        "attachment; filename=\"Bloop.zip\""
    );
    let mut bytes = first.bytes().await?.to_vec();
    assert!(progress().await?.text().await?.contains("sending"));
    bytes.extend(
        get()
            .header("range", "bytes=10-")
            .send()
            .await?
            .bytes()
            .await?,
    );
    assert!(progress().await?.text().await?.contains("sent"));
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    assert_eq!(zip.len(), 2);
    for (index, expected) in ["one", "two"].iter().enumerate() {
        let mut result = String::new();
        zip.by_index(index)?.read_to_string(&mut result)?;
        assert_eq!(&result, expected);
    }
    let upload = |data: &'static str| {
        client
            .put(format!("{base}upload/picture.jpg"))
            .body(data)
            .send()
    };
    assert_eq!(upload("safe").await?.status(), 201);
    assert_eq!(upload("safe").await?.status(), 204);
    assert_eq!(upload("different").await?.status(), 201);
    assert_eq!(upload("different").await?.status(), 204);
    assert_eq!(fs::read(root.path().join("picture (2).jpg"))?, b"different");
    assert!(!root.path().join("picture (3).jpg").exists());
    assert_eq!(fs::read(root.path().join("picture.jpg"))?, b"safe");
    Ok(())
}

#[tokio::test]
async fn folders_arrive_as_zips() -> anyhow::Result<()> {
    use std::io::{Cursor, Read};
    let _ = iroh_relay::tls::default_provider()
        .as_ref()
        .clone()
        .install_default();
    let root = tempfile::tempdir()?;
    let trip = root.path().join("Trip");
    std::fs::create_dir_all(trip.join("day 1"))?;
    std::fs::write(trip.join("day 1/a.txt"), "hello")?;
    let bridge =
        web_bridge::Bridge::start([127, 0, 0, 1].into(), root.path().into(), vec![trip]).await?;
    let client = reqwest::Client::new();
    let page = client.get(&bridge.url).send().await?.text().await?;
    assert!(page.contains("Trip.zip"));
    let bytes = client
        .get(format!("{}file/0", bridge.url))
        .send()
        .await?
        .bytes()
        .await?;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut text = String::new();
    zip.by_name("Trip/day 1/a.txt")?.read_to_string(&mut text)?;
    assert_eq!(text, "hello");
    Ok(())
}
