//! Disposable browser stack. The only database accepted here is a loopback
//! PostGIS instance created by image.sh. Never inherit the developer's .env.
use super::*;
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::OnceCell;

#[path = "seed.rs"]
mod seed;

pub struct Fixture {
    pub port: u16,
    pub blob: u16,
    server: Option<Child>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(child) = &mut self.server {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub async fn layout() -> Result<Fixture> {
    start(false).await
}

pub async fn media() -> Result<Fixture> {
    start(true).await
}

async fn start(media: bool) -> Result<Fixture> {
    if env::var_os("CHRONOPIN_BROWSER_DB_PORT").is_none() {
        // Allow a developer to select a pre-seeded local stack for one test.
        let key = if media {
            "CHRONOPIN_MEDIA_TEST_PORT"
        } else {
            "CHRONOPIN_LAYOUT_PORT"
        };
        return Ok(Fixture {
            port: env::var(key)
                .map_err(|_| format!("Missing {key}. Run make browser for disposable fixtures."))?
                .parse()?,
            blob: if media {
                env::var("CHRONOPIN_BLOB_TEST_PORT")?.parse()?
            } else {
                0
            },
            server: None,
        });
    }

    static SEEDED: OnceCell<()> = OnceCell::const_new();
    let port: u16 = env::var("CHRONOPIN_BROWSER_DB_PORT")?.parse()?;
    let password = env::var("CHRONOPIN_BROWSER_DB_PASSWORD")?;
    if password.len() != 48 || !password.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Expected a disposable PostGIS password".into());
    }
    let dsn = format!("postgres://postgres:{password}@127.0.0.1:{port}/chronopin_browser");
    let seed = SEEDED.get_or_try_init(|| async {
        let (db, connection) = tokio_postgres::connect(&dsn, tokio_postgres::NoTls).await?;
        tokio::spawn(connection);
        seed::pages(&db, &env::var("CHRONOPIN_FIXTURE_PASSWORD")?).await;
        db.batch_execute(r#"INSERT INTO "Favorite"("userId","pinId") VALUES(994002,994029),(994002,994001) ON CONFLICT DO NOTHING;
        INSERT INTO "ThreadWatch"("userId","pinId") VALUES(994002,994029) ON CONFLICT DO NOTHING;
        INSERT INTO "PersonTradeWatch"("userId","personId") VALUES(994002,994001) ON CONFLICT DO NOTHING;"#).await?;
        // Several complete filing days give dated trade links room to scroll,
        // including on a tall desktop. The second line has no stock symbol.
        db.batch_execute(r#"
            INSERT INTO "PersonTrade"(id,"personId",chamber,"filingId",asset,ticker,"txType","txDate","filedDate","sourceUrl")
            SELECT 994720+2*d+i,994001,'house','notice-'||d,asset,ticker,kind,current_date-d,current_date-d,'https://example.invalid/filing'
            FROM generate_series(1,12) d CROSS JOIN (VALUES
                (0,'Page Works','TEST','purchase'),(1,'City Bond',NULL,'sale')
            ) AS lines(i,asset,ticker,kind) ON CONFLICT DO NOTHING;
            INSERT INTO "Notification"(id,"userId","actorId",type,"personId","tradeFiling","utcCreatedDateTime","utcReadDateTime")
            SELECT 994720+d,994002,994001,'trade',994001,'notice-'||d,now()-d*interval '1 day',now()
            FROM generate_series(1,3) d ON CONFLICT DO NOTHING;
            INSERT INTO "Notification"(id,"userId","actorId",type,"pinId","utcCreatedDateTime")
            VALUES (994725,994002,994001,'thread',994029,now()-interval '3 hours'),
                   (994726,994002,994001,'update',994001,now()-interval '1 hour')
            ON CONFLICT DO NOTHING;
        "#).await?;
        db.batch_execute(include_str!("venue.sql")).await?;
        db.batch_execute(include_str!("related.sql")).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    tokio::time::timeout(Duration::from_secs(120), seed)
        .await
        .map_err(|_| "PostGIS did not finish seeding browser fixtures")??;

    let bind = std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?;
    let origin = format!("http://{bind}");
    let mut web = Command::new(env!("CARGO_BIN_EXE_chronopin"));
    web.env_clear()
        .env(
            "CHRONOPIN_ROOT",
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."),
        )
        .env("DATABASE_URL", dsn)
        .env("SESSION_SECRET", hex::encode(rand::random::<[u8; 32]>()))
        .env("BIND", bind.to_string())
        .env("SITE_URL", &origin);
    let blob = if media {
        // The production Azure client must perform actual HTTP writes, but
        // only to the ephemeral in-memory store below.
        let port = storage(&origin).await?;
        let key = STANDARD.encode(rand::random::<[u8; 32]>());
        let endpoint = format!("http://127.0.0.1:{port}");
        web.env(
            "AZURE_STORAGE_CONNECTION_STRING",
            format!("AccountName=fixture;AccountKey={key};BlobEndpoint={endpoint}"),
        )
        .env("NEXT_PUBLIC_THUMB_URL_PREFIX", format!("{endpoint}/thumb/"))
        .env("NO_PROXY", "127.0.0.1")
        .env("ALL_PROXY", "http://127.0.0.1:1");
        port
    } else {
        web.env("CHRONOPIN_OFFLINE", "1");
        0
    };
    let mut fixture = Fixture {
        port: bind.port(),
        blob,
        server: Some(web.spawn()?),
    };
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(1))
        .build()?;
    // Cold application launch from removable media on macOS can spend
    // a minute in the dynamic loader before main() begins.
    let deadline = Instant::now() + Duration::from_secs(120);
    while Instant::now() < deadline {
        if let Some(status) = fixture.server.as_mut().unwrap().try_wait()? {
            return Err(format!("Fixture server exited with {status}").into());
        }
        if client
            .get(format!("{origin}/health"))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
        {
            return Ok(fixture);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("Fixture server did not become healthy".into())
}

// Each media test owns a fresh in-memory container. Requests are scoped to
// thumb/ and require the Azure client to supply an authorization header.
type Blobs = Arc<Mutex<HashMap<String, (HeaderValue, Bytes)>>>;

async fn storage(origin: &str) -> Result<u16> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let app = Router::new()
        .route("/thumb/{*name}", get(object).put(object).delete(object))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .with_state((HeaderValue::from_str(origin)?, Blobs::default()));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Ok(port)
}

async fn object(
    State((origin, blobs)): State<(HeaderValue, Blobs)>,
    Path(name): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut blobs = blobs.lock().unwrap();
    let mut response = match method {
        Method::GET | Method::HEAD => match blobs.get(&name) {
            Some((mime, bytes)) => (
                [
                    ("content-type", mime.clone()),
                    ("access-control-allow-origin", origin),
                ],
                bytes.clone(),
            )
                .into_response(),
            None => return StatusCode::NOT_FOUND.into_response(),
        },
        _ if !headers.contains_key("authorization") => {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        Method::PUT if !body.is_empty() => {
            let mime = headers
                .get("x-ms-blob-content-type")
                .or_else(|| headers.get("content-type"))
                .cloned()
                .unwrap_or(HeaderValue::from_static("application/octet-stream"));
            blobs.insert(name, (mime, body));
            StatusCode::CREATED.into_response()
        }
        Method::DELETE => {
            blobs.remove(&name);
            StatusCode::ACCEPTED.into_response()
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    response
        .headers_mut()
        .insert("etag", HeaderValue::from_static("\"fixture\""));
    response.headers_mut().insert(
        "last-modified",
        HeaderValue::from_static("Wed, 01 Jan 2025 00:00:00 GMT"),
    );
    response
}
