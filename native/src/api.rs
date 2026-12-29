// Read-only public endpoints. Every SQL projection is static and limited to
// fields in the public JSON format. Private resources have separate handlers.
use crate::App;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio_postgres::types::ToSql;

pub(crate) mod calendar;
pub(crate) mod counts;
mod maps;
mod profiles;
pub(crate) mod public;
mod queries;
pub(crate) use queries::RESOURCES;
pub(crate) mod shapes;
type Params = HashMap<String, String>;
type Result<T> = std::result::Result<T, StatusCode>;
const BAD: StatusCode = StatusCode::BAD_REQUEST;
const MISSING: StatusCode = StatusCode::NOT_FOUND;
const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

pub fn routes() -> Router<App> {
    let mut routes = Router::new()
        .merge(profiles::routes())
        .merge(calendar::routes())
        .route("/api/companies", get(companies))
        .route("/api/dates", get(dates))
        .route("/api/dams", get(maps::dams))
        .route("/api/pins/map", get(maps::map))
        .route("/api/pins.geojson", get(maps::geojson))
        .route("/api/pins/popular-queries", get(popular))
        .route("/api/pins/review-summaries", get(counts::review_summaries))
        .route("/api/pins/tag-counts", get(counts::tags))
        .route("/api/pins/place-counts", get(counts::places));
    for &(resource, sql) in RESOURCES {
        let path = format!("/api/pins/{{id}}/{resource}");
        routes = routes.route(
            &path,
            get(
                move |State(app): State<App>, Path(id): Path<String>| async move {
                    let id = id.parse::<i32>().ok().filter(|n| *n > 0).ok_or(MISSING)?;
                    pin_data(&app, id, resource, sql).await
                },
            ),
        );
    }
    routes
}

fn viewer_zone(h: &axum::http::HeaderMap) -> chrono_tz::Tz {
    crate::cookie(h, "tz")
        .and_then(|name| name.parse().ok())
        .unwrap_or(chrono_tz::UTC)
}

async fn search_matches(
    app: &App,
    q: &str,
    viewer: i32,
    watched: bool,
    tz: chrono_tz::Tz,
) -> Result<Vec<i32>> {
    if viewer == 0 && !watched && tz == chrono_tz::UTC {
        crate::pages::search_ids(app, q).await
    } else {
        crate::pages::filtered_ids(app, q, viewer, watched, tz).await
    }
}

async fn rows(app: &App, sql: &str, params: &[&(dyn ToSql + Sync)]) -> Result<Vec<Value>> {
    let db = app.pool.get().await.map_err(|_| UNAVAILABLE)?;
    let sql = format!("SELECT row_to_json(public_row) FROM ({sql}) AS public_row");
    let stmt = db.prepare_cached(&sql).await.map_err(db_error)?;
    db.query(&stmt, params)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.try_get(0).map_err(db_error))
        .collect()
}

fn db_error(err: tokio_postgres::Error) -> StatusCode {
    eprintln!("Public data query failed: {err}");
    UNAVAILABLE
}

fn instant(s: &str) -> Result<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Ok(dt.to_utc());
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .map(|t| t.and_utc())
        .ok_or(BAD)
}

fn normalize_times(row: &mut Value, keys: &[&str]) {
    for key in keys {
        if let Some(time) = row[*key].as_str().and_then(|s| instant(s).ok()) {
            row[*key] = Value::String(time.to_rfc3339_opts(SecondsFormat::Millis, true));
        }
    }
}

fn media_url(value: &Value) -> Value {
    let Some(name) = value.as_str().filter(|s| !s.is_empty()) else {
        return value.clone();
    };
    let prefix = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://img.chronopin.com/thumb/".into());
    if let Some(path) = name.strip_prefix("https://chronopin.blob.core.windows.net/thumb/") {
        return Value::String(prefix + path);
    }
    if name.starts_with('/')
        || name.to_ascii_lowercase().starts_with("https://")
        || name.to_ascii_lowercase().starts_with("http://")
    {
        return value.clone();
    }
    Value::String(prefix + name)
}

fn project(kind: &str, mut row: Value) -> Value {
    normalize_times(&mut row, &["checkedAt", "onSaleDate"]);
    match kind {
        "factory" => {
            let mut profile = row["profile"].take();
            if profile.is_object() {
                profile["checkedAt"] = row["checkedAt"].take()
            }
            profile
        }
        "model-training" => {
            let hw = if row["hardwareTitle"].is_string() {
                json!({"id":row["hardwarePinId"],"title":row["hardwareTitle"]})
            } else {
                Value::Null
            };
            if let Some(map) = row.as_object_mut() {
                map.remove("hardwareTitle");
                map.remove("hardwarePinId");
                map.insert("hardwarePin".to_string(), hw);
            }
            row
        }
        "candidates" => {
            let work = if row["workTitle"].is_string() {
                json!({"id":row["workPinId"],"title":row["workTitle"],"thumbName":row["thumbName"],"originalUrl":row["thumbOriginalUrl"]})
            } else {
                Value::Null
            };
            json!({"category":row["category"],"rank":row["rank"],"name":row["name"],"artist":row["artist"],
              "odds":row["odds"],"oddsLabel":row["oddsLabel"],"sourceUrl":row["sourceUrl"],"previewUrl":row["previewUrl"],"asOf":row["asOf"],"work":work})
        }
        "competitors" => {
            let pin = if row["competitorTitle"].is_string() {
                json!({"id":row["competitorPinId"],"title":row["competitorTitle"],"thumbName":row["thumbName"],"originalUrl":media_url(&row["thumbOriginalUrl"])})
            } else {
                Value::Null
            };
            let picture = if row["pictureUrl"].is_string() {
                json!({"url":media_url(&row["pictureUrl"]),"pageUrl":row["picturePageUrl"]})
            } else {
                Value::Null
            };
            json!({"rank":row["rank"],"name":row["name"],"maker":row["maker"],"summary":row["summary"],"sourceUrl":row["sourceUrl"],"pin":pin,"picture":picture})
        }
        "outcome-photos" => {
            row["imageUrl"] = media_url(&row["imageUrl"]);
            row
        }
        "pro-tips" => json!({"tip":row["tip"],"sourceUrl":row["sourceUrl"]}),
        _ => row,
    }
}

async fn pin_data(app: &App, id: i32, kind: &str, sql: &str) -> Result<Response> {
    if kind == "factory"
        && rows(
            app,
            r#"SELECT "id" FROM "Pin" WHERE "id"=$1 AND "utcDeletedDateTime" IS NULL"#,
            &[&id],
        )
        .await?
        .is_empty()
    {
        return Err(MISSING);
    }
    let data = rows(app, sql, &[&id]).await?;
    if matches!(
        kind,
        "candidates" | "competitors" | "outcome-photos" | "sales" | "pro-tips"
    ) {
        if data.is_empty() && matches!(kind, "sales" | "pro-tips") {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Ok(Json(
            data.into_iter()
                .map(|r| project(kind, r))
                .collect::<Vec<_>>(),
        )
        .into_response());
    }
    let Some(row) = data.into_iter().next() else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    if kind == "critic-reviews" && row["reviews"].as_array().is_none_or(Vec::is_empty) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if kind == "site-shape" {
        let shape = tokio::task::spawn_blocking(move || shapes::simplify(row))
            .await
            .map_err(|_| UNAVAILABLE)?;
        return Ok((
            [(header::CACHE_CONTROL, "public, max-age=3600")],
            Json(shape),
        )
            .into_response());
    }
    let mut data = project(kind, row);
    if kind == "forecast" {
        let evidence = data["evidence"].as_array_mut().ok_or(UNAVAILABLE)?;
        let ids: Vec<i32> = evidence
            .iter()
            .filter_map(|e| i32::try_from(e["pinId"].as_i64()?).ok())
            .collect();
        let titles=rows(app,r#"SELECT "id","title" FROM "Pin" WHERE "id" = ANY($1::integer[]) AND "utcDeletedDateTime" IS NULL"#,&[&ids]).await?;
        evidence.retain_mut(|e| {
            if let Some(p) = titles.iter().find(|p| p["id"] == e["pinId"]) {
                e["title"] = p["title"].clone();
                true
            } else {
                false
            }
        });
        if data["checkedAt"].is_null() {
            data.as_object_mut().unwrap().remove("checkedAt");
        }
    }
    Ok(Json(data).into_response())
}

async fn companies(State(app): State<App>) -> Result<Json<Vec<Value>>> {
    let mut data = rows(
        &app,
        r#"SELECT "id","name","logoUrl" FROM "Company" ORDER BY "name""#,
        &[],
    )
    .await?;
    for c in &mut data {
        c["logoUrl"] = media_url(&c["logoUrl"])
    }
    Ok(Json(data))
}

async fn dates(State(app): State<App>, Query(p): Query<Params>) -> Result<Json<Value>> {
    let start = instant(p.get("start").ok_or(BAD)?)?;
    let end = instant(p.get("end").ok_or(BAD)?)?;
    let mut dates = rows(&app, include_str!("../sql/dates.sql"), &[&start, &end]).await?;
    for date in &mut dates {
        normalize_times(
            date,
            &[
                "utcStartDateTime",
                "utcEndDateTime",
                "utcCreatedDateTime",
                "utcUpdatedDateTime",
            ],
        );
        if let Some(fields) = date.as_object_mut() {
            fields.retain(|_, v| !v.is_null())
        }
    }
    Ok(Json(json!({"dateTimes":dates,"queryCount":dates.len()})))
}

async fn popular(State(app): State<App>) -> Result<Response> {
    let data = rows(
        &app,
        r#"SELECT "query" FROM "SearchQueryLog"
       WHERE "day" >= (now() AT TIME ZONE 'UTC')::date - 30 AND "query" !~ '(^|\s)pin:'
       GROUP BY "query" ORDER BY count(*) DESC, max("day") DESC LIMIT 8"#,
        &[],
    )
    .await?;
    Ok((
        [(header::CACHE_CONTROL, "public, max-age=60")],
        Json(
            data.into_iter()
                .map(|mut r| r["query"].take())
                .collect::<Vec<_>>(),
        ),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_are_unique_read_only_projections() {
        let mut seen = std::collections::HashSet::new();
        for &(kind, sql) in RESOURCES {
            assert!(seen.insert(kind));
            assert!(sql.starts_with("SELECT") && sql.contains("$1") && !sql.contains("SELECT *"));
        }
        let _router = routes();
    }
    #[test]
    fn linked_entities_require_live_titles() {
        let row = json!({"competitorPinId":77,"competitorTitle":null,"name":"B","thumbName":"deleted.jpg"});
        let out = project("competitors", row);
        assert_eq!(out["pin"], Value::Null);
        assert!(out.get("thumbName").is_none());
        assert!(out.get("competitorPinId").is_none());
    }
    #[test]
    fn timestamps_and_factory() {
        let out = project(
            "factory",
            json!({"profile":{"status":"announced"},"checkedAt":"2026-07-17T15:30:21.893794+03:00"}),
        );
        assert_eq!(
            out,
            json!({"status":"announced","checkedAt":"2026-07-17T12:30:21.893Z"})
        );
        assert!(instant("invalid").is_err());
    }
}
pub(crate) async fn read_resource(app: &App, id: i32, kind: &str) -> Result<Response> {
    let (_, sql) = RESOURCES
        .iter()
        .find(|(k, _)| *k == kind)
        .ok_or(MISSING)?;
    pin_data(app, id, kind, sql).await
}
