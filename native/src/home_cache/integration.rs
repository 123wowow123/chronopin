//! Local-only tests. The ignored case runs the actual routes using a single
//! disposable database connection with temporary tables and a test Redis.
use super::*;

fn query() -> HashMap<String, String> {
    HashMap::from([
        ("from_date_time".into(), "2035-01-01T00:00:00.000Z".into()),
        ("last_pin_id".into(), "1".into()),
    ])
}

#[test]
fn scopes() {
    let h = HeaderMap::new();
    let base = |q: &HashMap<String, String>| fragment_scope("site", &h, 0, "UTC", None, q);
    let params = query();
    let key = base(&params).unwrap();
    assert_eq!(base(&query()).unwrap(), key);
    for (origin, tz, lang) in [
        ("other", "UTC", None),
        ("site", "Asia/Tokyo", None),
        ("site", "UTC", Some("es")),
    ] {
        assert_ne!(
            fragment_scope(origin, &h, 0, tz, lang, &params).unwrap(),
            key
        );
    }
    assert!(fragment_scope("site", &h, 1, "UTC", None, &params).is_none());
    for field in [
        "near",
        "within",
        "hasFavorite",
        "pin",
        "around",
        "created_within",
        "unknown",
    ] {
        let mut q = params.clone();
        q.insert(field.into(), "1".into());
        assert_eq!(base(&q), None);
    }
    for (field, value) in [
        ("lang", "es"),
        ("last_pin_id", "2"),
        ("from_date_time", "-2035-01-01T00:00:00.000Z"),
        ("created_since", "2030-01-01"),
    ] {
        let mut q = params.clone();
        q.insert(field.into(), value.into());
        assert_ne!(base(&q).unwrap(), key);
    }
    assert_eq!(base(&HashMap::new()), None);
}

#[tokio::test]
async fn concurrent_waiters_share_a_single_render() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let count = AtomicUsize::new(0);
    let render = || async {
        let flight = Flight::acquire("same-key".into());
        flight
            .result
            .get_or_init(|| async {
                count.fetch_add(1, Ordering::Relaxed);
                tokio::task::yield_now().await;
                Ok(Bytes::from_static(b"page"))
            })
            .await
            .clone()
            .unwrap()
    };
    let results = futures_util::future::join_all((0..32).map(|_| render())).await;
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert!(results.iter().all(|bytes| bytes.as_ref() == b"page"));
    assert!(!ACTIVE.lock().unwrap().contains_key("same-key"));
}

#[tokio::test]
#[ignore = "requires disposable PostGIS and Redis"]
async fn fragment_cache_cycle() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::var("DATABASE_URL")?;
    let parsed = url::Url::parse(&url)?;
    let redis = std::env::var("REDIS_URL")?;
    let r = url::Url::parse(&redis)?;
    assert!(parsed.query().is_none() && r.query().is_none());
    assert!(matches!(
        (parsed.host_str(), parsed.path(), r.host_str(), r.path()),
        (
            Some("cp-rust-test-db"),
            "/chronopin",
            Some("cp-rust-test-redis"),
            "/0"
        ) | (
            Some("127.0.0.1"),
            "/fragment_test",
            Some("127.0.0.1"),
            "/15"
        )
    ));
    let mut cfg: tokio_postgres::Config = url.parse()?;
    cfg.options("-c timezone=UTC -c jit=off");
    let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
        cfg,
        tokio_postgres::NoTls,
    ))
    .max_size(1)
    .build()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let app = App {
        origin: base.clone().into(),
        pool: pool.into(),
        secret: None,
        redis: Some(redis::aio::ConnectionManager::new(redis::Client::open(redis)?).await?),
    };
    // Copy the layout used by the benchmark, adding a parent and a child
    // with distinct confidence values so the JSON assertion is meaningful.
    app.pool.get().await?.batch_execute(r#"
      CREATE TEMP TABLE "Pin" (LIKE public."Pin" INCLUDING ALL);
      CREATE TEMP TABLE "PinBaseCache" (LIKE public."PinBaseCache");
      CREATE TEMP TABLE "PinConfidence" (LIKE public."PinConfidence");
      INSERT INTO "Pin"(id,title,"utcStartDateTime","userId","parentId","dateConfidence")
      VALUES(976101,'Root','2035-01-01T01:00Z',1,NULL,'confirmed'),
            (976102,'Followup','2035-01-01T02:00Z',1,976101,'confirmed');
      INSERT INTO "PinBaseCache"(id,title,"utcStartDateTime","utcCreatedDateTime","allDay","userId","dateConfidence")
      SELECT id,title,"utcStartDateTime","utcCreatedDateTime",false,1,'confirmed' FROM "Pin";
      UPDATE "PinBaseCache" SET "Media.id"=id,"Media.thumbName"='test.jpg',
        "Media.type"=CASE WHEN id=976101 THEN 'image' ELSE '999999999999999' END;
      INSERT INTO "PinConfidence"("pinId",score) VALUES(976101,85),(976102,91);
    "#).await?;
    let routes = crate::router()
        .layer(axum::middleware::from_fn_with_state(app.clone(), render))
        .with_state(app.clone());
    let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let q = "from_date_time=2035-01-01T00:00:00.000Z&last_pin_id=1";
    let path = format!("{base}/timeline-fragment?{q}");
    let check = "x-fragment-cache";
    let requests = futures_util::future::join_all((0..16).map(|_| http.get(&path).send())).await;
    let mut misses = 0;
    let mut html = None;
    for request in requests {
        let res = request?.error_for_status()?;
        assert_eq!(res.headers()["cache-control"], "private, no-store");
        match res.headers()[check].to_str()? {
            "MISS" => misses += 1,
            "COALESCED" | "HIT" => {}
            other => panic!("unexpected status {other}"),
        }
        let data = res.text().await?;
        assert!(data.contains("Followup") && data.contains("last_pin_id=976102"));
        assert_eq!(&data, html.get_or_insert_with(|| data.clone()));
    }
    assert_eq!(misses, 1);
    assert_eq!(http.get(&path).send().await?.headers()[check], "HIT");
    for (name, value) in [
        ("cookie", "token=invalid"),
        ("authorization", "Bearer invalid"),
        ("cookie", "locale=es"),
    ] {
        let res = http.get(&path).header(name, value).send().await?;
        assert_eq!(res.headers()[check], "BYPASS");
    }
    let local = http
        .get(format!("{base}/es/timeline-fragment?{q}"))
        .send()
        .await?;
    assert_eq!(local.headers()[check], "MISS");
    assert_eq!(local.headers()["content-language"], "es");
    assert_eq!(
        http.get(&path)
            .header("cookie", "tz=Asia%2FTokyo")
            .send()
            .await?
            .headers()[check],
        "MISS"
    );
    let prepared = "SELECT count(*) FROM pg_prepared_statements WHERE statement=$1";
    let recursive = include_str!("../../sql/thread.sql");
    assert_eq!(
        app.pool
            .get()
            .await?
            .query_one(prepared, &[&recursive])
            .await?
            .get::<_, i64>(0),
        0
    );
    for endpoint in ["main", "pins"] {
        let result: serde_json::Value = http
            .get(format!("{base}/api/{endpoint}?{q}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        assert_eq!(result["pins"][0]["media"][0]["type"], 1);
        assert!(result["pins"][1]["media"][0]["type"].is_null());
        assert_eq!(result["pins"][0]["threadConfidence"], 91);
        assert_eq!(result["pins"][1]["threadConfidence"], 85);
    }
    assert_eq!(
        app.pool
            .get()
            .await?
            .query_one(prepared, &[&recursive])
            .await?
            .get::<_, i64>(0),
        1
    );
    app.pool
        .get()
        .await?
        .execute(
            r#"UPDATE "PinBaseCache" SET title='Revised' WHERE id=976102"#,
            &[],
        )
        .await?;
    assert!(
        !http
            .get(&path)
            .send()
            .await?
            .text()
            .await?
            .contains("Revised")
    );
    timeline::invalidate(&app).await;
    let fresh = http.get(&path).send().await?;
    assert_eq!(fresh.headers()[check], "MISS");
    assert!(fresh.text().await?.contains("Revised"));
    server.abort();

    let mut direct = app.clone();
    direct.redis = None;
    let scope = Some(format!("chronopin:timeline-fragment:test:{base}"));
    let uncached = fragment(&direct, scope.clone(), async {
        Ok(Html("uncached".into()))
    })
    .await
    .unwrap();
    assert_eq!(uncached.headers()[check], "BYPASS");
    // Neither failed renders nor pages larger than the size limit are stored.
    assert_eq!(
        fragment(&app, scope.clone(), async { Err(StatusCode::BAD_REQUEST) })
            .await
            .unwrap_err(),
        StatusCode::BAD_REQUEST
    );
    let huge = fragment(&app, scope.clone(), async {
        Ok(Html("x".repeat(1_048_577)))
    })
    .await
    .unwrap();
    assert_eq!(huge.headers()[check], "BYPASS");
    // A write racing an outstanding render changes the generation. The
    // next request must not attach to or inherit that earlier render.
    let old = fragment(&app, scope.clone(), async {
        timeline::invalidate(&app).await;
        let new = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            fragment(&app, scope.clone(), async { Ok(Html("new".into())) }),
        )
        .await
        .expect("new generation must not wait for the previous render")?;
        assert_eq!(new.headers()[check], "MISS");
        Ok(Html("old".into()))
    })
    .await
    .unwrap();
    assert_eq!(old.headers()[check], "MISS");
    let current = fragment(&app, scope, async {
        Err(StatusCode::INTERNAL_SERVER_ERROR)
    })
    .await
    .unwrap();
    assert_eq!(current.headers()[check], "HIT");
    assert_eq!(
        axum::body::to_bytes(current.into_body(), 10)
            .await?
            .as_ref(),
        b"new"
    );
    Ok(())
}
