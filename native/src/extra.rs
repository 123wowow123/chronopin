use crate::{App, auth, db_error, social::actor};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode as S, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use serde_json::{Value as V, json};
use std::collections::{HashMap, HashSet};
use tokio_postgres::types::ToSql;
type Result<T> = std::result::Result<T, S>;
type Params = HashMap<String, String>;
const BAD: S = S::BAD_REQUEST;
const MISSING: S = S::NOT_FOUND;
const PRIVATE: [(&str, &str); 1] = [("cache-control", "private, no-store")];
const PUBLIC: [(&str, &str); 1] = [("cache-control", "public, max-age=300")];
fn private(v: V) -> Response {
    (PRIVATE, Json(v)).into_response()
}
fn public(v: V) -> Response {
    (PUBLIC, Json(v)).into_response()
}
fn integer(p: &Params, key: &str, default: i32, max: i32) -> i32 {
    p.get(key)
        .and_then(|s| s.parse().ok())
        .filter(|&v| v != 0)
        .unwrap_or(default)
        .clamp(1, max)
}
fn timestamp(v: &mut V, field: &str) {
    if let Some(t) = v[field]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
    {
        v[field] = t
            .to_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true)
            .into()
    }
}
async fn rows(app: &App, sql: &str, args: &[&(dyn ToSql + Sync)]) -> Result<Vec<V>> {
    let db = app.db().await?;
    let query = format!("SELECT row_to_json(r) FROM ({sql}) r");
    let stmt = db.prepare_cached(&query).await.map_err(db_error)?;
    db.query(&stmt, args)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| row.try_get(0).map_err(db_error))
        .collect()
}
mod alerts;
mod reminders;
pub(crate) use reminders::{notify_tickers, start_alerts};
mod autocomplete;
mod calendar;
mod commerce;
mod earnings;
mod external;
pub(crate) use external::json as provider_json;
pub(crate) mod forecasts;
pub(crate) mod guide;
pub(crate) mod holdings;
mod jinsei;
mod live;
pub(crate) use live::direct;
pub(crate) use wiki::compiler as wiki_compiler;
mod markets;
mod models;
mod music;
mod people;
pub(crate) mod pins;
mod series;
mod sources;
pub(crate) mod stocks;
mod suggestions;
mod thread;
pub(crate) use thread::welcome_thread;
mod transcript;
mod valuation;
mod weather;
pub(crate) use weather::{geo_code, language_country};
mod wiki;
pub(crate) use wiki::preference::rebuild as rebuild_user_wiki;
pub fn routes() -> Router<App> {
    Router::new()
        .merge(wiki::routes())
        .merge(sources::routes())
        .merge(thread::routes())
        .merge(transcript::routes())
        .merge(valuation::routes())
        .merge(suggestions::routes())
        .merge(weather::routes())
        .merge(music::routes())
        .merge(models::routes())
        .merge(commerce::routes())
        .route("/api/restaurants/guide", get(guide::handler))
        .route("/api/pins/autocomplete", get(autocomplete::handler))
        .route("/api/calendar/{kind}/{slug}", get(calendar::handler))
        .route("/api/pins/{id}/series", get(series::handler))
        .route("/api/pins/{id}/earnings-trends", get(earnings::handler))
        .merge(alerts::routes())
        .merge(live::routes())
        .merge(forecasts::routes())
        .merge(stocks::routes())
        .merge(people::routes())
        .merge(pins::routes())
        .route("/api/trades/recent", get(recent))
        .route(
            "/api/people/{id}/holdings",
            get(holdings::get).put(holdings::save),
        )
        .route("/api/pins/{id}/trend", get(markets::trend))
        .route("/api/jinsei", get(board).post(jinsei::score))
}
async fn recent(State(app): State<App>, Query(q): Query<Params>) -> Result<Response> {
    let days = integer(&q, "days", 3, 84);
    let notes = recent_trades(&app, days).await?;
    Ok(Json(json!({"notifications":notes})).into_response())
}
pub(crate) async fn recent_trades(app: &App, days: i32) -> Result<Vec<V>> {
    let mut notes = rows(app, include_str!("extra/recent.sql"), &[&days]).await?;
    for n in &mut notes {
        timestamp(n, "utcCreatedDateTime")
    }
    Ok(notes)
}
async fn board(State(app): State<App>) -> Result<Response> {
    let leaders = rows(
        &app,
        r#"SELECT u."userName",s.score FROM "JinseiScore" s LEFT JOIN "User" u ON u.id=s."userId"
 WHERE s.day=(now() AT TIME ZONE 'UTC')::date AND u."utcDeletedDateTime" IS NULL
 ORDER BY s.score DESC,s."achievedAt",s.player LIMIT 3"#,
        &[],
    )
    .await?;
    Ok(private(json!({"leaders":leaders})))
}
// Keep the role check and write in one transaction so concurrent account
// changes cannot silently upgrade a stale session's permissions.
async fn admin(tx: &tokio_postgres::Transaction<'_>, user: i32) -> Result<()> {
    tx.query_opt(r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&user]).await.map_err(db_error)?.ok_or(S::FORBIDDEN)?;
    Ok(())
}

pub(crate) fn market_key(s: &str) -> Option<String> {
    markets::parse(s).map(|m| m.alert_key())
}
