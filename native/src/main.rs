use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    middleware::from_fn_with_state,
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
mod brand;
mod cards;
mod client_ip;
mod database;
mod extra;
mod home_cache;
mod listings;
mod media;
mod messages;
mod notifications;
mod pages;
mod preferences;
mod random;
mod region_limit;
mod release;
mod search_alerts;
mod shutdown;
mod social;
mod timeline;
mod traders;

#[derive(Clone)]
pub struct App {
    pub pool: database::Database,
    pub redis: Option<redis::aio::ConnectionManager>,
    pub origin: Arc<str>,
    secret: Option<Arc<str>>,
}

impl App {
    async fn from_env(bind: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let pool = database::Database::configured()?;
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
        let origin = env::var("SITE_URL").unwrap_or_else(|_| format!("http://{bind}"));
        let origin = url::Url::parse(&origin)?.origin().ascii_serialization();
        Ok(Self {
            pool,
            redis,
            origin: origin.into(),
            secret: env::var("SESSION_SECRET")
                .ok()
                .filter(|s| s.len() >= 32)
                .map(Into::into),
        })
    }

    async fn db(&self) -> Result<deadpool_postgres::Object, StatusCode> {
        self.pool.get().await.map_err(db_error)
    }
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
    app.db()
        .await?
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
    let bind = env::var("BIND").unwrap_or_else(|_| "127.0.0.1:3080".into());
    let app = App::from_env(&bind).await?;
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    cards::warm(app.clone());
    pages::start_digest(app.clone());
    extra::start_alerts(app.clone());
    shutdown::serve(
        listener,
        router()
            .layer(from_fn_with_state(
                pages::display::DisplaySettings::new(app.clone()),
                pages::display::render,
            ))
            .layer(from_fn_with_state(app.clone(), pages::landing::count))
            .layer(from_fn_with_state(app.clone(), home_cache::render))
            .layer(from_fn_with_state(app.clone(), region_limit::check))
            .layer(CompressionLayer::new())
            .with_state(app),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod inventory;
