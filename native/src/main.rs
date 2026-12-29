use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
};
#[cfg(test)]
use deadpool_postgres::{Manager, Pool};
use std::{env, sync::Arc, time::Duration};
use tower_http::compression::CompressionLayer;

mod admin;
mod admin_reads;
mod api;
mod assets;
mod auth;
mod author;
mod billing;
mod cards;
mod database;
mod extra;
mod home_cache;
mod listings;
mod media;
mod messages;
mod notifications;
mod pages;
mod preferences;
mod region_limit;
mod release;
mod search_alerts;
mod shutdown;
mod social;
mod timeline;

#[derive(Clone)]
pub struct App {
    pub pool: database::Database,
    pub redis: Option<redis::aio::ConnectionManager>,
    pub origin: Arc<str>,
    secret: Option<Arc<str>>,
}
pub fn db_error(e: impl std::fmt::Display) -> StatusCode {
    eprintln!("Database request failed: {e}");
    StatusCode::SERVICE_UNAVAILABLE
}
fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get_all("cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, v)| {
            percent_encoding::percent_decode_str(v)
                .decode_utf8_lossy()
                .into_owned()
        })
}
async fn health(State(app): State<App>) -> Result<&'static str, StatusCode> {
    app.pool
        .get()
        .await
        .map_err(db_error)?
        .simple_query("SELECT 1")
        .await
        .map_err(db_error)?;
    Ok("ok")
}
fn router() -> Router<App> {
    Router::new()
        .route("/health", get(health))
        .merge(timeline::routes())
        .merge(auth::routes())
        .merge(billing::routes())
        .merge(cards::routes())
        .merge(author::routes())
        .merge(extra::routes())
        .merge(notifications::routes())
        .merge(messages::routes())
        .merge(media::routes())
        .merge(listings::routes())
        .merge(preferences::routes())
        .merge(search_alerts::routes())
        .merge(api::routes())
        .merge(social::routes())
        .merge(admin::routes())
        .merge(assets::routes())
        .merge(admin_reads::routes())
        .merge(pages::routes())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(start());
    // Dropping a Tokio runtime normally waits indefinitely for blocking jobs.
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}
async fn start() -> Result<(), Box<dyn std::error::Error>> {
    let mut config: tokio_postgres::Config = env::var("DATABASE_URL")?.parse()?;
    config.options("-c timezone=UTC -c jit=off -c statement_timeout=10000");
    config.connect_timeout(Duration::from_secs(3));
    let pool = database::Database::configured(config)?;
    let redis = if let Ok(url) = env::var("REDIS_URL") {
        let opts = redis::aio::ConnectionManagerConfig::new()
            .set_response_timeout(Duration::from_millis(60))
            .set_number_of_retries(1);
        redis::aio::ConnectionManager::new_with_config(redis::Client::open(url)?, opts)
            .await
            .ok()
    } else {
        None
    };
    let bind = env::var("BIND").unwrap_or_else(|_| "127.0.0.1:3080".into());
    let origin = env::var("SITE_URL").unwrap_or_else(|_| format!("http://{bind}"));
    let origin = url::Url::parse(&origin)?.origin().ascii_serialization();
    let app = App {
        pool,
        redis,
        origin: origin.into(),
        secret: env::var("SESSION_SECRET")
            .ok()
            .filter(|s| s.len() >= 32)
            .map(Into::into),
    };
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    pages::start_digest(app.clone());
    extra::start_alerts(app.clone());
    shutdown::serve(
        listener,
        router()
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                home_cache::render,
            ))
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                region_limit::check,
            ))
            .layer(CompressionLayer::new())
            .with_state(app),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod inventory;
