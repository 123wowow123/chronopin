// Private sidecar. Each invalidation advances the namespace so a slow fill
// cannot overwrite a newer page. Redis entries age out without a key scan.
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post, put},
};
use redis::{AsyncCommands, aio::ConnectionManager};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone)]
struct Cache {
    db: ConnectionManager,
    epoch: Arc<AtomicU64>,
}

fn key(digest: &str, epoch: u64) -> Result<String, StatusCode> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(format!("timeline:{epoch}:{digest}"))
}

const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

async fn read(
    State(cache): State<Cache>,
    Path(id): Path<String>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    let epoch = cache.epoch.load(Ordering::Acquire);
    let mut db = cache.db;
    let value: Option<Vec<u8>> = db.get(key(&id, epoch)?).await.map_err(|_| UNAVAILABLE)?;
    let (status, bytes) = match value {
        Some(data) => (
            StatusCode::OK,
            lz4_flex::decompress_size_prepended(&data).map_err(|_| UNAVAILABLE)?,
        ),
        None => (StatusCode::NOT_FOUND, Vec::new()),
    };
    Ok((status, [("x-generation", epoch.to_string())], bytes))
}

async fn write(
    State(cache): State<Cache>,
    Path((epoch, id)): Path<(u64, String)>,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    if epoch != cache.epoch.load(Ordering::Acquire) {
        return Err(StatusCode::CONFLICT);
    }
    let mut db = cache.db;
    let data = lz4_flex::compress_prepend_size(&body);
    let _: () = db
        .set_ex(key(&id, epoch)?, data, 15)
        .await
        .map_err(|_| UNAVAILABLE)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn invalidate(State(cache): State<Cache>) -> StatusCode {
    cache.epoch.fetch_add(1, Ordering::AcqRel);
    StatusCode::NO_CONTENT
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = redis::Client::open(std::env::var("REDIS_URL")?)?;
    let config =
        redis::aio::ConnectionManagerConfig::new().set_response_timeout(Duration::from_millis(60));
    let db = ConnectionManager::new_with_config(client, config).await?;
    let start = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros() as u64;
    let app = Router::new()
        .route("/page/{id}", get(read))
        .route("/page/{epoch}/{id}", put(write))
        .route("/invalidate", post(invalidate))
        .with_state(Cache {
            db,
            epoch: Arc::new(AtomicU64::new(start)),
        });
    let listener = tokio::net::TcpListener::bind("0.0.0.0:7080").await?;
    axum::serve(listener, app).await?;
    Ok(())
}
