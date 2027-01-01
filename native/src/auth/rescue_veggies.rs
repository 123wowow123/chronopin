// Anonymous submission. All review and photo access requires an administrator.
mod review;
use super::*;
use axum::{body::Bytes, extract::DefaultBodyLimit};
use image::{ImageFormat, ImageReader, codecs::jpeg::JpegEncoder};
use std::io::Cursor;
const MAX: usize = 800_000;
const INVALID: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const PESTS: [&str; 16] = [
    "hornworm",
    "aphids",
    "whiteflies",
    "stinkBug",
    "mites",
    "cutworm",
    "fruitworm",
    "fleaBeetle",
    "thrips",
    "slugs",
    "potatoBeetle",
    "ladybug",
    "mantis",
    "lacewing",
    "bee",
    "butterfly",
];
static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub(super) fn routes() -> Router<App> {
    review::routes().route(
        "/api/rescue-veggies/matches",
        post(receive).layer(DefaultBodyLimit::max(MAX)),
    )
}

fn fields(h: &HeaderMap) -> Result<(&str, &str, &str)> {
    let value = |key: &'static str| h.get(key).and_then(|v| v.to_str().ok()).ok_or(INVALID);
    if value("content-type")? != "image/jpeg" {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let (id, pest, feedback) = (
        value("x-match-id")?,
        // The inbox uses an empty suggestion for photos submitted without a label.
        // Only a reviewed identification may become a training label.
        h.get("x-match-pest")
            .map(|v| v.to_str().map_err(|_| INVALID))
            .transpose()?
            .unwrap_or_default(),
        value("x-match-feedback")?,
    );
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
        || (!pest.is_empty() && !PESTS.contains(&pest))
        || !matches!(feedback, "yes" | "no" | "unsure")
    {
        return Err(INVALID);
    }
    Ok((id, pest, feedback))
}

fn photo_box(h: &HeaderMap) -> Result<Option<Vec<i32>>> {
    let mut values = h.get_all("x-match-box").iter();
    let Some(raw) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() || raw.as_bytes().len() > 25 {
        return Err(INVALID);
    }
    let coords = raw
        .to_str()
        .map_err(|_| INVALID)?
        .split(',')
        .map(|s| s.parse::<i32>().map_err(|_| INVALID))
        .collect::<Result<Vec<_>>>()?;
    match coords.as_slice() {
        &[l, t, r, b] if 0 <= l && l < r && r <= 10000 && 0 <= t && t < b && b <= 10000 => {
            Ok(Some(coords))
        }
        _ => Err(INVALID),
    }
}

fn sanitize(body: &[u8]) -> Result<Vec<u8>> {
    if body.len() > MAX {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let (w, h) = ImageReader::with_format(Cursor::new(body), ImageFormat::Jpeg)
        .into_dimensions()
        .map_err(|_| INVALID)?;
    if w == 0 || h == 0 || w.max(h) > 1600 {
        return Err(INVALID);
    }
    let pixels = image::load_from_memory_with_format(body, ImageFormat::Jpeg)
        .map_err(|_| INVALID)?
        .to_rgb8();
    // Strip all application metadata and trailing bytes even for non-app clients.
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&pixels)
        .map_err(|_| INVALID)?;
    if jpeg.len() > MAX {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(jpeg)
}

async fn receive(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    body: Bytes,
) -> Result<impl IntoResponse> {
    if !same_origin(&app, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let (id, pest, feedback) = fields(&h)?;
    let mark = photo_box(&h)?;
    let ip = crate::client_ip::canonical(peer.ip(), &h);
    throttle::claim(&app, "rv-photo", &ip.to_string(), 15, 3600).await?;
    let permit = DECODERS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let jpg = tokio::task::spawn_blocking(move || {
        let _guard = permit;
        sanitize(&body)
    })
    .await
    .map_err(|_| OFF)??;
    throttle::claim(&app, "rv-photo-total", "all", 500, 86400).await?;
    let db = app.db().await?;
    let result = db.query_opt(r#"
        INSERT INTO "RescueVeggiesMatch" AS saved (receipt,pest,feedback,jpeg,box)
        VALUES ($1::text::uuid,$2,$3,$4,$5)
        ON CONFLICT (receipt) DO UPDATE SET receipt=excluded.receipt
          WHERE saved.pest=excluded.pest AND saved.feedback=excluded.feedback AND saved.jpeg=excluded.jpeg AND saved.box IS NOT DISTINCT FROM excluded.box
        RETURNING receipt::text"#, &[&id,&pest,&feedback,&jpg,&mark]).await.map_err(db_error)?;
    let receipt: String = result.ok_or(StatusCode::CONFLICT)?.get(0);
    Ok((
        StatusCode::CREATED,
        [PRIVATE],
        Json(json!({"receipt": receipt})),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_headers() {
        let mut h = HeaderMap::new();
        h.insert("content-type", "image/jpeg".parse().unwrap());
        h.insert("x-match-pest", "hornworm".parse().unwrap());
        h.insert("x-match-feedback", "unsure".parse().unwrap());
        assert!(fields(&h).is_err());
        h.insert(
            "x-match-id",
            "a6293e86-7e42-4aa4-8459-455ae4ea89ed".parse().unwrap(),
        );
        assert!(fields(&h).is_ok());
        h.remove("x-match-pest");
        assert_eq!(fields(&h).unwrap().1, "");
        h.insert("x-match-pest", "unknown".parse().unwrap());
        assert!(fields(&h).is_err());
    }

    #[test]
    fn optional_box() {
        let mut h = HeaderMap::new();
        assert_eq!(photo_box(&h).unwrap(), None);
        for bad in [
            "",
            "-1,0,1,1",
            "1,0,1,1",
            "1,2,3,1",
            "0,0,1,10001",
            "0,0,1",
            "0,0,1,1,1",
            "x,0,2,2",
        ] {
            h.insert("x-match-box", bad.parse().unwrap());
            assert!(photo_box(&h).is_err());
        }
        h.insert("x-match-box", "0,0,10000,10000".parse().unwrap());
        assert_eq!(photo_box(&h).unwrap(), Some(vec![0, 0, 10000, 10000]));
        h.append("x-match-box", "0,0,1,1".parse().unwrap());
        assert!(photo_box(&h).is_err());
    }

    #[test]
    fn match_jpeg() {
        assert!(sanitize(b"not a photo").is_err());
        assert!(sanitize(&vec![0; MAX + 1]).is_err());
        for width in [32, 1601] {
            let mut data = Vec::new();
            JpegEncoder::new(&mut data)
                .encode_image(&image::RgbImage::new(width, 32))
                .unwrap();
            data.extend_from_slice(b"private metadata");
            let result = sanitize(&data);
            if width > 1600 {
                assert!(result.is_err());
                continue;
            }
            let clean = result.unwrap();
            assert!(clean.ends_with(&[255, 217]));
            assert_eq!(image::load_from_memory(&clean).unwrap().width(), width);
        }
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "requires an empty disposable localhost database named rv_inbox_test"]
async fn match_inbox_round_trip() {
    let url = std::env::var("RV_TEST_DATABASE").unwrap();
    let parsed = url::Url::parse(&url).unwrap();
    assert_eq!(parsed.host_str(), Some("127.0.0.1"));
    assert_eq!(parsed.path(), "/rv_inbox_test");
    let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
        url.parse().unwrap(),
        tokio_postgres::NoTls,
    ))
    .build()
    .unwrap();
    let app = App {
        pool: pool.into(),
        redis: None,
        origin: "http://localhost".into(),
        secret: Some("temporary-inbox-test".into()),
    };
    let db = app.db().await.unwrap();
    let schema = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/db/schema");
    for name in [
        "0288_shared_auth_windows.sql",
        "0289_rescue_veggies.sql",
        "0290_match_review.sql",
        "0291_match_box.sql",
    ] {
        let sql = std::fs::read_to_string(schema.join(name)).unwrap();
        db.batch_execute(&sql).await.unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = format!(
        "http://{}/api/rescue-veggies/matches",
        listener.local_addr().unwrap()
    );
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            routes()
                .with_state(app)
                .into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = reqwest::Client::new();
    let mut data = Vec::new();
    JpegEncoder::new(&mut data)
        .encode_image(&image::RgbImage::new(32, 32))
        .unwrap();
    data.extend_from_slice(b"private metadata");
    let send = |body: Vec<u8>, feedback: &str| {
        client
            .post(&target)
            .header("content-type", "image/jpeg")
            .header("x-match-id", "a6293e86-7e42-4aa4-8459-455ae4ea89ed")
            .header("x-match-pest", "hornworm")
            .header("x-match-box", "100,200,7500,9800")
            .header("x-match-feedback", feedback)
            .body(body)
            .send()
    };
    for _ in 0..2 {
        let res = send(data.clone(), "no").await.unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        assert_eq!(
            res.json::<Value>().await.unwrap()["receipt"],
            "a6293e86-7e42-4aa4-8459-455ae4ea89ed"
        );
    }
    assert_eq!(
        send(data.clone(), "yes").await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(vec![0; MAX + 1], "yes").await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        client.get(&target).send().await.unwrap().status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    let row = db
        .query_one(r#"SELECT feedback, jpeg FROM "RescueVeggiesMatch""#, &[])
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "no");
    assert!(row.get::<_, Vec<u8>>(1).ends_with(&[255, 217]));
    review::exercise(&client, &target, &db).await;
    let unlabelled = "b6293e86-7e42-4aa4-8459-455ae4ea89ed";
    for _ in 0..2 {
        let response = client
            .post(&target)
            .header("content-type", "image/jpeg")
            .header("x-match-id", unlabelled)
            .header("x-match-feedback", "unsure")
            .body(data.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let row = db
        .query_one(
            r#"SELECT pest, decision, identification FROM "RescueVeggiesMatch" WHERE receipt::text=$1"#,
            &[&unlabelled],
        )
        .await
        .unwrap();
    assert_eq!(row.get::<_, String>(0), "");
    assert_eq!(row.get::<_, String>(1), "pending");
    assert_eq!(row.get::<_, Option<String>>(2), None);
    server.abort();
}
