use crate::{App, cookie, db_error, social::actor};
use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use std::collections::HashMap;
pub fn routes() -> Router<App> {
    Router::new().route("/api/notifications", get(list))
}
fn zone(s: &str) -> &str {
    if s.parse::<chrono_tz::Tz>().is_ok() {
        s
    } else {
        "UTC"
    }
}
pub(crate) async fn unread(app: &App, id: i32, tz: &str) -> Result<i64, StatusCode> {
    let c = app.pool.get().await.map_err(db_error)?;
    let r = c
        .query_one(include_str!("../sql/unread.sql"), &[&id, &zone(tz)])
        .await
        .map_err(db_error)?;
    r.try_get::<_, i64>(0).map_err(db_error)
}
fn stamp(v: &mut Value) {
    if let Some(date) = v
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    {
        *v = json!(
            date.to_utc()
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        );
    }
}
pub(crate) async fn entries(
    app: &App,
    id: i32,
    tz: &str,
    kind: Option<&str>,
    n: i64,
    offset: i64,
) -> Result<Value, StatusCode> {
    let tz = zone(tz);
    let n = if n == 0 {
        30
    } else {
        n.clamp(1, if kind.is_some() { 2000 } else { 100 })
    };
    let c = app.pool.get().await.map_err(db_error)?;
    c.query(include_str!("../sql/today.sql"), &[&id, &tz])
        .await
        .map_err(db_error)?;
    let rows = c
        .query(
            include_str!("../sql/notifications.sql"),
            &[&id, &tz, &n, &kind, &offset.clamp(0, 1_000_000)],
        )
        .await
        .map_err(db_error)?;
    drop(c);
    let items = rows
        .into_iter()
        .map(|r| {
            let mut row: Value = r.get(0);
            stamp(&mut row["utcCreatedDateTime"]);
            if let Some(list) = row["pinStarts"].as_array_mut() {
                list.iter_mut().for_each(stamp)
            }
            row
        })
        .collect::<Vec<_>>();
    Ok(json!({"notifications":items,"unreadCount":unread(app,id,tz).await?}))
}
async fn list(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response, StatusCode> {
    let id = actor(&app, &h, false).await?;
    let body = entries(
        &app,
        id,
        &cookie(&h, "tz").unwrap_or_default(),
        q.get("type").map(String::as_str),
        q.get("limit").and_then(|x| x.parse().ok()).unwrap_or(30),
        q.get("offset").and_then(|x| x.parse().ok()).unwrap_or(0),
    )
    .await?;
    Ok(([("cache-control", "private, no-store")], Json(body)).into_response())
}
