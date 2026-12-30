use crate::{App, cookie, db_error};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Duration, Months, SecondsFormat, Utc};
use redis::{AsyncCommands, aio::ConnectionManager};
use serde_json::{Map, Value as V, json};
use sha1::Digest;
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};
type Params = HashMap<String, String>;
type Result<T> = std::result::Result<T, StatusCode>;
const BAD: StatusCode = StatusCode::BAD_REQUEST;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/main", get(list))
        .route("/api/pins", get(list))
        .route("/api/pins/{id}", get(pin))
}
fn iso(v: DateTime<Utc>) -> String {
    v.to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn time(s: &str) -> Result<DateTime<Utc>> {
    s.parse()
        .or_else(|_| format!("{s}T00:00:00Z").parse())
        .map_err(|_| BAD)
}
fn opt<'a>(q: &'a Params, k: &str) -> Option<&'a str> {
    q.get(k).map(String::as_str).filter(|s| !s.is_empty())
}
pub fn cutoff(q: &Params, now: DateTime<Utc>) -> Result<Option<DateTime<Utc>>> {
    if let Some(s) = opt(q, "created_since") {
        return Ok(Some(time(s)?));
    }
    let Some(s) = opt(q, "created_within") else {
        return Ok(None);
    };
    let s = s.trim().to_ascii_lowercase();
    let i = s.find(char::is_alphabetic).ok_or(BAD)?;
    let n: f64 = s[..i].trim().parse().map_err(|_| BAD)?;
    let unit = &s[i..];
    if !n.is_finite() || n <= 0. {
        return Err(BAD);
    }
    let days = n * match unit {
        "m" => 1. / 1440.,
        "h" => 1. / 24.,
        "d" => 1.,
        "w" => 7.,
        "mo" => 365.2425 / 12.,
        "y" => 365.2425,
        _ => return Err(BAD),
    };
    if days > 7300. {
        return Err(BAD);
    }
    if matches!(unit, "mo" | "y") {
        if n.fract() != 0. {
            return Err(BAD);
        }
        let months = n as u32 * if unit == "y" { 12 } else { 1 };
        let target = now.checked_sub_months(Months::new(months)).ok_or(BAD)?;
        let day = chrono::Datelike::day(&now) - chrono::Datelike::day(&target);
        return Ok(Some(target + Duration::days(day.into())));
    }
    Ok(Some(
        now - Duration::milliseconds((days * 86400000.) as i64),
    ))
}
#[derive(Debug)]
pub(crate) struct Near {
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
}
pub(crate) fn near(q: &Params) -> Result<Option<Near>> {
    let (Some(coords), Some(dist)) = (opt(q, "near"), opt(q, "within")) else {
        return Ok(None);
    };
    let (a, b) = coords.split_once(',').ok_or(BAD)?;
    let lat: f64 = a.parse().map_err(|_| BAD)?;
    let lon: f64 = b.parse().map_err(|_| BAD)?;
    let dist = dist.trim().to_lowercase();
    let (n, u) = dist.split_at(dist.find(char::is_alphabetic).unwrap_or(dist.len()));
    let km = n.trim().parse::<f64>().map_err(|_| BAD)?
        * match u {
            "mi" | "mile" | "miles" => 1.609344,
            "" | "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => 1.,
            _ => return Err(BAD),
        };
    if !(lat.abs() <= 90. && lon.abs() <= 180. && km > 0. && km <= 20100.) {
        return Err(BAD);
    }
    Ok(Some(Near { lat, lon, km }))
}
fn source_key(s: &str) -> String {
    let Ok(url) = url::Url::parse(s) else {
        return s.to_string();
    };
    format!(
        "{}{}{}",
        url.host_str()
            .unwrap_or_default()
            .trim_start_matches("www."),
        url.path().trim_end_matches('/'),
        &url[url::Position::AfterPath..]
    )
}
static PRICES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
    let mut map = HashMap::new();
    for file in ["topRestaurants", "regionalRestaurants", "restaurantPrices"] {
        if let Some(rows) = std::fs::read(format!("{root}/src/server/data/{file}.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<V>>(&b).ok())
        {
            for r in rows {
                if let (Some(url), Some(p)) = (
                    r["sourceUrl"].as_str().or(r["pinSourceUrl"].as_str()),
                    r["priceRange"].as_str(),
                ) {
                    if (1..=4).contains(&p.len()) && p.bytes().all(|c| c == b'$') {
                        map.insert(source_key(url), p.into());
                    }
                }
            }
        }
    }
    map
});
fn clean(v: &mut V) {
    if let Some(obj) = v.as_object_mut() {
        obj.retain(|_, v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty));
        for (k, v) in obj {
            if k.ends_with("DateTime")
                && let Some(t) = v.as_str().and_then(|x| time(x).ok())
            {
                *v = V::String(iso(t))
            }
        }
    }
}
// A cache row represents a media x merchant combination. Reassemble the
// public object once per pin. The SQL projection explicitly limits user fields.
pub(crate) fn fold(rows: Vec<tokio_postgres::Row>) -> Vec<V> {
    let mut pins = BTreeMap::new();
    for row in rows {
        let mut v: V = row.get(0);
        let id = v["id"].as_i64().unwrap();
        let mut media = Map::new();
        let mut merchant = Map::new();
        let mut user = Map::new();
        v.as_object_mut().unwrap().retain(|k, x| {
            if x.is_null() {
                return false;
            }
            if let Some(key) = k.strip_prefix("Media.") {
                media.insert(key.into(), x.take());
                false
            } else if let Some(key) = k.strip_prefix("Merchant.") {
                merchant.insert(key.into(), x.take());
                false
            } else if let Some(key) = k.strip_prefix("User.") {
                user.insert(key.into(), x.take());
                false
            } else {
                true
            }
        });
        let pin = pins.entry(id).or_insert_with(|| {
            clean(&mut v);
            if !v["userId"].is_null() {
                user.insert("id".into(), v["userId"].clone());
                v["user"] = V::Object(user)
            }
            for name in ["ratings", "references"] {
                if let Some(list) = v.get_mut(name).and_then(V::as_array_mut) {
                    for item in list {
                        if let Some(m) = item.as_object_mut() {
                            m.retain(|_, v| !v.is_null());
                            m.insert("pinId".into(), id.into());
                        }
                    }
                }
            }
            if let Some(range) = v["sourceUrl"]
                .as_str()
                .and_then(|s| PRICES.get(&source_key(s)))
            {
                v["restaurantPriceRange"] = range.clone().into()
            }
            v
        });
        for (key, mut item) in [("media", media), ("merchants", merchant)] {
            if !item.contains_key("id") {
                continue;
            }
            if key == "merchants" {
                item.insert("pinId".into(), id.into());
            }
            let items = pin
                .as_object_mut()
                .unwrap()
                .entry(key)
                .or_insert(json!([]))
                .as_array_mut()
                .unwrap();
            if !items.iter().any(|old| old["id"] == item["id"]) {
                items.push(V::Object(item))
            }
        }
    }
    let mut out: Vec<_> = pins.into_values().collect();
    for p in &mut out {
        if let Some(items) = p.get_mut("media").and_then(V::as_array_mut) {
            items.sort_by(|a, b| {
                b["weight"]
                    .as_f64()
                    .unwrap_or(1.)
                    .total_cmp(&a["weight"].as_f64().unwrap_or(1.))
                    .then_with(|| a["id"].as_i64().cmp(&b["id"].as_i64()))
            });
            for item in items {
                if item["weight"].as_f64() == Some(1.) {
                    item.as_object_mut().unwrap().remove("weight");
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a["utcStartDateTime"]
            .as_str()
            .cmp(&b["utcStartDateTime"].as_str())
    });
    out
}
pub fn restaurant_price(url: &str) -> Option<&'static str> {
    PRICES.get(&source_key(url)).map(String::as_str)
}
struct Page<'a> {
    viewer: i32,
    fav: bool,
    zone: &'a str,
    min: Option<i32>,
    since: Option<DateTime<Utc>>,
    point: Option<String>,
    meters: Option<f64>,
    size: i64,
    focus: i32,
}
impl Page<'_> {
    async fn query(
        &self,
        c: &deadpool_postgres::Client,
        date: DateTime<Utc>,
        last: i32,
        forward: bool,
    ) -> Result<Vec<tokio_postgres::Row>> {
        let ids = if self.fav {
            include_str!("../sql/favorites.sql")
        } else {
            include_str!("../sql/timeline.sql")
        };
        let sql = format!(
            "SELECT row_to_json(r) FROM ({ids} {}) r",
            include_str!("../sql/cards.sql")
        )
        .replace("{order}", if forward { "ASC" } else { "DESC" })
        .replace("{op}", if forward { ">" } else { "<" });
        let stmt = c.prepare_cached(&sql).await.map_err(db_error)?;
        let mut args: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = vec![
            &self.viewer,
            &date,
            &last,
            &self.since,
            &self.size,
            &self.min,
            &self.point,
            &self.meters,
        ];
        if !self.fav {
            args.push(&self.zone);
            args.push(&self.focus)
        }
        c.query(&stmt, &args).await.map_err(db_error)
    }
}
// HTML cards display date confidence but never the aggregate thread score.
// Keep the confidence filter in timeline.sql for all three representations.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum View {
    Html,
    Main,
    Pins,
}

pub(crate) async fn load_for(
    app: &App,
    q: &Params,
    tz: &str,
    view: View,
    viewer: i32,
    size: i64,
) -> Result<V> {
    let dates = view != View::Pins;
    let now = Utc::now();
    let since = cutoff(q, now)?;
    let loc = if dates { near(q)? } else { None };
    let fav = opt(q, "hasFavorite").is_some();
    let cur = opt(q, "from_date_time");
    let backward = cur.is_some_and(|s| s.starts_with('-'));
    let date = match cur {
        Some(s) => time(s.strip_prefix('-').unwrap_or(s))?,
        None => {
            if dates {
                opt(q, "around").and_then(|s| time(s).ok()).unwrap_or(now)
            } else {
                now
            }
        }
    };
    let c = app.db().await?;
    let min = if fav {
        None
    } else {
        let setting = c
            .query_opt(
                "SELECT value FROM \"AppSetting\" WHERE key='timelineConfidence'",
                &[],
            )
            .await
            .map_err(db_error)?
            .map(|r| r.get::<_, V>(0))
            .unwrap_or(V::Null);
        if setting["enabled"] == false {
            None
        } else {
            Some(
                setting["threshold"]
                    .as_i64()
                    .filter(|x| (0..=100).contains(x))
                    .unwrap_or(70) as i32,
            )
        }
    };
    let cfg = Page {
        viewer,
        fav,
        zone: tz,
        min,
        since,
        point: loc
            .as_ref()
            .map(|l| format!("SRID=4326;POINT({} {})", l.lon, l.lat)),
        meters: loc.map(|l| l.km * 1000.),
        size,
        // A pin link can fall in the middle of many pins at one timestamp.
        // Other representations and cursor pages retain normal filtering.
        focus: if view == View::Html && cur.is_none() {
            opt(q, "pin")
                .and_then(|id| id.parse().ok())
                .filter(|id| *id > 0)
                .unwrap_or(0)
        } else {
            0
        },
    };
    let rows = if cur.is_some() {
        let last = opt(q, "last_pin_id")
            .and_then(|s| s.parse().ok())
            .filter(|&n| n != 0)
            .unwrap_or(if backward { i32::MAX } else { 0 });
        cfg.query(&c, date, last, !backward).await?
    } else {
        // Both predicates are strict: < focus followed by >= focus.
        let (mut prev, next) = tokio::try_join!(
            cfg.query(&c, date, cfg.focus, false),
            cfg.query(&c, date, (cfg.focus - 1).max(0), true)
        )?;
        prev.reverse();
        prev.extend(next);
        prev
    };
    let count = rows.len();
    let mut pins = fold(rows);
    let ids = pins
        .iter()
        .filter_map(|p| p["id"].as_i64().map(|id| id as i32))
        .collect::<Vec<_>>();
    let mut marks = Vec::new();
    if !pins.is_empty() {
        if !fav && view != View::Html {
            let stmt = c
                .prepare_cached(include_str!("../sql/thread.sql"))
                .await
                .map_err(db_error)?;
            let scores: HashMap<i32, i32> = c
                .query(&stmt, &[&ids])
                .await
                .map_err(db_error)?
                .into_iter()
                .filter_map(|r| r.get::<_, Option<i32>>(1).map(|score| (r.get(0), score)))
                .collect();
            for (id, p) in ids.iter().zip(&mut pins) {
                if let Some(score) = scores.get(id) {
                    p["threadConfidence"] = (*score).into()
                }
            }
        }
        if dates {
            let lo = if cur.is_some() && !backward {
                date
            } else {
                time(pins[0]["utcStartDateTime"].as_str().ok_or(BAD)?)?
            };
            let hi = if backward {
                date
            } else {
                time(
                    pins.last().unwrap()["utcStartDateTime"]
                        .as_str()
                        .ok_or(BAD)?,
                )?
            };
            let stmt = c
                .prepare_cached(concat!(
                    "SELECT row_to_json(r) FROM (",
                    include_str!("../sql/dates.sql"),
                    ") r"
                ))
                .await
                .map_err(db_error)?;
            for row in c.query(&stmt, &[&lo, &hi]).await.map_err(db_error)? {
                let mut v = row.get(0);
                clean(&mut v);
                marks.push(v)
            }
            translate(&c, &mut pins, &ids, opt(q, "lang")).await?;
        }
    }
    let mut body = json!({"queryCount":count});
    body["pins"] = V::Array(pins);
    if dates {
        body["dateTimes"] = V::Array(marks)
    }
    Ok(body)
}
pub(crate) async fn detail_for(app: &App, id: i32, viewer: i32, lang: Option<&str>) -> Result<V> {
    let c = app.db().await?;
    let stmt = c
        .prepare_cached(concat!(
            "SELECT row_to_json(r) FROM (",
            include_str!("../sql/detail.sql"),
            ") r"
        ))
        .await
        .map_err(db_error)?;
    let mut pins = fold(c.query(&stmt, &[&id]).await.map_err(db_error)?);
    if pins.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    if viewer > 0 {
        let row=c.query_one(r#"SELECT EXISTS(SELECT FROM "Favorite" WHERE "userId"=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL), (SELECT reaction::text FROM "Like" WHERE "userId"=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL LIMIT 1)"#,&[&viewer,&id]).await.map_err(db_error)?;
        pins[0]["hasFavorite"] = row.get::<_, bool>(0).into();
        let reaction: Option<String> = row.get(1);
        pins[0]["hasLike"] = reaction.is_some().into();
        if let Some(s) = reaction {
            pins[0]["myReaction"] = s.into()
        }
    }
    translate(&c, &mut pins, &[id], lang).await?;
    Ok(pins.pop().unwrap())
}
fn whole(en: &str, tr: &str) -> bool {
    let meaningful = |s: &str| s.chars().take(200).any(char::is_alphanumeric);
    !meaningful(en)
        || (meaningful(tr)
            && ["<li>", "<cite"]
                .iter()
                .all(|s| en.matches(s).count() == tr.matches(s).count())
            && !(en.trim_end().ends_with(['.', '!', '?', '。', '！', '？'])
                && tr.trim_end().ends_with(char::is_alphanumeric)
                && tr.encode_utf16().count() * 4 < en.encode_utf16().count()))
}
pub(crate) async fn translate(
    c: &deadpool_postgres::Client,
    pins: &mut [V],
    ids: &[i32],
    lang: Option<&str>,
) -> Result<()> {
    let Some(lang) = lang.filter(|s| {
        matches!(
            *s,
            "es" | "fr"
                | "de"
                | "ja"
                | "zh"
                | "ko"
                | "hi"
                | "ar"
                | "th"
                | "it"
                | "ru"
                | "pt"
                | "ms"
                | "vi"
                | "id"
        )
    }) else {
        return Ok(());
    };
    let rows=c.query(r#"SELECT p.id,ARRAY[p.title,p.description,p."longFormSummary",p."dateConfidenceReasoning",p."delayReasoning"]::text[],
 ARRAY[t.title,t.description,t."longFormSummary",t."dateConfidenceReasoning",t."delayReasoning"]::text[],t."sourceHash"::text
 FROM "Pin" p JOIN "PinTranslation" t ON p.id=t."pinId" WHERE p.id=ANY($1::int[]) AND t.locale=$2"#,&[&ids,&lang]).await.map_err(db_error)?;
    for row in rows {
        let Some(i) = ids.iter().position(|id| *id == row.get::<_, i32>(0)) else {
            continue;
        };
        let src: Vec<Option<String>> = row.get(1);
        let dst: Vec<Option<String>> = row.get(2);
        let text = src
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect::<Vec<_>>()
            .join("\n--\n");
        if hex::encode(sha1::Sha1::digest(text)) != row.get::<_, String>(3).trim() {
            continue;
        }
        let p = &mut pins[i];
        p["originalTitle"] = p["title"].clone();
        p["translatedTo"] = lang.into();
        for (key, tr) in [
            "title",
            "description",
            "longFormSummary",
            "dateConfidenceReasoning",
            "delayReasoning",
        ]
        .into_iter()
        .zip(dst)
        {
            if let (Some(s), Some(t)) = (p[key].as_str(), tr)
                && !s.is_empty()
                && whole(s, &t)
            {
                p[key] = t.into()
            }
        }
    }
    Ok(())
}
async fn pin(
    State(app): State<App>,
    Path(id): Path<i32>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    let body = detail_for(&app, id, user, opt(&q, "lang")).await?;
    let mut response = ([("cache-control", "private, no-store")], Json(body)).into_response();
    if let Some(nonce) = opt(&q, crate::release::QUERY)
        && let Some(revision) = option_env!("CHRONOPIN_REVISION")
        && let Ok(slot) = std::env::var("CHRONOPIN_SLOT")
        && let Some(marker) = crate::release::marker(revision, &slot, nonce)
    {
        response.headers_mut().insert(
            crate::release::HEADER,
            marker.parse().expect("hex release marker"),
        );
    }
    Ok(response)
}
fn pagination(origin: &str, path: &str, q: &Params, body: &V) -> Result<String> {
    let arr = body["pins"].as_array().ok_or(BAD)?;
    let (Some(first), Some(last)) = (arr.first(), arr.last()) else {
        return Ok(String::new());
    };
    let mut suffix = String::new();
    if let Some(date) = opt(q, "created_since") {
        suffix.push_str(&format!("&created_since={}", date.replace(':', "%3A")))
    }
    if path == "/api/main"
        && let Some(n) = near(q)?
    {
        suffix.push_str(&format!("&near={}%2C{}&within={}km", n.lat, n.lon, n.km))
    }
    let link = |p: &V, sign: &str, rel: &str| {
        format!(
            "<{origin}{path}?from_date_time={sign}{}&last_pin_id={}{suffix}>; rel=\"{rel}\"",
            p["utcStartDateTime"].as_str().unwrap_or_default(),
            p["id"]
        )
    };
    Ok(format!(
        "{}, {}",
        link(first, "-", "previous"),
        link(last, "", "next")
    ))
}
fn response(bytes: Vec<u8>, status: &str) -> Result<Response> {
    let mut parts = bytes.splitn(3, |b| *b == b'\n');
    let count = parts.next().ok_or(BAD)?;
    let link = parts.next().ok_or(BAD)?;
    let data = parts.next().ok_or(BAD)?;
    let mut res = (
        [
            ("content-type", "application/json; charset=utf-8"),
            ("cache-control", "private, no-store"),
            ("x-timeline-cache", status),
        ],
        data.to_vec(),
    )
        .into_response();
    if !link.is_empty() {
        res.headers_mut()
            .insert("link", link.try_into().map_err(|_| BAD)?);
        res.headers_mut()
            .insert("x-range-count", count.try_into().map_err(|_| BAD)?);
    }
    Ok(res)
}
const GENERATION: &str = "chronopin:native:generation";
const CACHE_TTL_SECONDS: u64 = 15;
const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;

// Capture the generation once, before rendering. If Redis cannot read it,
// bypass both reads and writes. Only a missing counter means generation zero.
pub(crate) async fn cache_generation(app: &App) -> Option<(ConnectionManager, u64)> {
    let mut db = app.redis.clone()?;
    let generation: Option<u64> = db.get(GENERATION).await.ok()?;
    Some((db, generation.unwrap_or(0)))
}

pub(crate) async fn store_page(
    db: &mut ConnectionManager,
    key: &str,
    data: &[u8],
    max_bytes: usize,
) -> bool {
    data.len() <= max_bytes
        && db
            .set_ex::<_, _, ()>(key, data, CACHE_TTL_SECONDS)
            .await
            .is_ok()
}

pub async fn invalidate(app: &App) {
    if let Some(mut db) = app.redis.clone() {
        let _: redis::RedisResult<i64> = db.incr(GENERATION, 1i64).await;
    }
}
async fn list(
    State(app): State<App>,
    headers: HeaderMap,
    uri: Uri,
    Query(mut q): Query<Params>,
) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    let dates = uri.path() == "/api/main";
    let zone = cookie(&headers, "tz")
        .filter(|z| z.parse::<chrono_tz::Tz>().is_ok())
        .unwrap_or_else(|| "UTC".into());
    if dates
        && !q.contains_key("lang")
        && let Some(lang) = cookie(&headers, "locale")
    {
        q.insert("lang".into(), lang);
    }
    let eligible = user == 0
        && !["hasFavorite", "near", "within", "created_within"]
            .iter()
            .any(|k| q.contains_key(*k));
    if let Some(date) = cutoff(&q, Utc::now())? {
        q.insert("created_since".into(), iso(date));
    }
    let cache = if eligible && let Some((mut db, generation)) = cache_generation(&app).await {
        let fields = q.iter().collect::<BTreeMap<_, _>>();
        let encoded =
            serde_json::to_vec(&(&*app.origin, uri.path(), &zone, fields)).map_err(|_| BAD)?;
        let key = format!(
            "chronopin:native:v1:{generation}:{:x}",
            sha2::Sha256::digest(encoded)
        );
        if let Ok(Some(bytes)) = db.get::<_, Option<Vec<u8>>>(&key).await
            && let Ok(res) = response(bytes, "HIT")
        {
            return Ok(res);
        }
        Some((db, key))
    } else {
        None
    };
    let view = if dates { View::Main } else { View::Pins };
    let body = load_for(&app, &q, &zone, view, user, 25).await?;
    let link = pagination(&app.origin, uri.path(), &q, &body)?;
    let mut payload = format!("{}\n{link}\n", body["queryCount"]).into_bytes();
    serde_json::to_writer(&mut payload, &body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let status = if let Some((mut db, key)) = cache
        && store_page(&mut db, &key, &payload, MAX_JSON_BYTES).await
    {
        "MISS"
    } else {
        "BYPASS"
    };
    response(payload, status)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters() {
        let now = time("2026-03-31T12:00:00Z").unwrap();
        let q = |s: &str| Params::from([("created_within".into(), s.into())]);
        for s in ["0d", "-1d", "NaN", "9999d", "2.5mo", "2secs"] {
            assert!(cutoff(&q(s), now).is_err())
        }
        assert_eq!(
            iso(cutoff(&q("1mo"), now).unwrap().unwrap()),
            "2026-03-03T12:00:00.000Z"
        );
        assert_eq!(
            iso(cutoff(&q("24h"), now).unwrap().unwrap()),
            "2026-03-30T12:00:00.000Z"
        );
    }
    #[test]
    fn precision() {
        let p = Params::from([
            ("near".into(), "34,-118".into()),
            ("within".into(), "30mi".into()),
        ]);
        assert!((near(&p).unwrap().unwrap().km - 48.28032).abs() < 1e-7);
        assert_eq!(
            iso(time("2026-12-01T00:00:00.123999+00:00").unwrap()),
            "2026-12-01T00:00:00.123Z"
        );
    }
    #[test]
    fn translation_shape() {
        assert!(!whole("<li>Words.</li>", "Palabras"));
        assert!(whole("Hi.", "Hola."))
    }
}
