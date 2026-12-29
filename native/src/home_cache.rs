// Only anonymous home and cursor fragment responses are shared. Restrict cookies to
// the timezone and anonymous visit ID. Other sessions or preferences bypass.
use crate::{App, cookie, timeline};
use axum::{
    body::Bytes,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use redis::AsyncCommands;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, LazyLock, Mutex, Weak},
};

fn anonymous(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::AUTHORIZATION)
        && headers.get_all(header::COOKIE).iter().all(|v| {
            v.to_str().is_ok_and(|s| {
                s.split(';')
                    .all(|p| p.trim().starts_with("tz=") || p.trim().starts_with("vid="))
            })
        })
}
pub async fn render(State(app): State<App>, req: Request, next: Next) -> Response {
    let private = req.headers().contains_key(header::AUTHORIZATION)
        || cookie(req.headers(), "token").is_some();
    let eligible = req.method() == Method::GET
        && req.uri().path() == "/"
        && req.uri().query().is_none()
        && anonymous(req.headers());
    let mut cache = app.redis.clone().filter(|_| eligible);
    let mut key = String::new();
    if let Some(db) = cache.as_mut() {
        if let Ok(generation) = db.get::<_, Option<u64>>(timeline::GENERATION).await {
            // A length-delimited tuple prevents timezone and origin collisions.
            let scope = serde_json::to_vec(&(&*app.origin, cookie(req.headers(), "tz"))).unwrap();
            key = format!(
                "chronopin:home:{}:{}:{:x}",
                option_env!("CHRONOPIN_REVISION").unwrap_or(env!("CARGO_PKG_VERSION")),
                generation.unwrap_or(0),
                Sha256::digest(scope)
            );
            if let Ok(Some(page)) = db.get::<_, Option<String>>(&key).await {
                return (
                    [
                        ("cache-control", "private, no-store"),
                        ("x-home-cache", "HIT"),
                    ],
                    Html(page),
                )
                    .into_response();
            }
        } else {
            cache = None
        }
    }
    let mut res = next.run(req).await;
    if private || eligible {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
    }
    if let Some(db) = cache.as_mut()
        && res.status().is_success()
        && !res.headers().contains_key(header::SET_COOKIE)
        && res
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|h| h.as_bytes().starts_with(b"text/html"))
    {
        let (mut parts, body) = res.into_parts();
        // The handler returns a complete Html<String>. No streamed API responses
        // pass through the body collection path.
        let Ok(data) = axum::body::to_bytes(body, usize::MAX).await else {
            return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        if data.len() <= 1_048_576 && db.set_ex::<_, _, ()>(&key, &data[..], 15).await.is_ok() {
            parts
                .headers
                .insert("x-home-cache", header::HeaderValue::from_static("MISS"));
        }
        return Response::from_parts(parts, data.into());
    }
    res
}
// Only canonical cursor requests share HTML. The locale prefix is resolved by
// the router before this handler, and may override an explicit query language.
pub(crate) fn fragment_scope(
    origin: &str,
    headers: &HeaderMap,
    viewer: i32,
    zone: &str,
    locale: Option<&str>,
    params: &HashMap<String, String>,
) -> Option<String> {
    if viewer != 0
        || !anonymous(headers)
        || params.iter().any(|(key, value)| {
            value.len() > 64
                || !matches!(
                    key.as_str(),
                    "from_date_time" | "last_pin_id" | "lang" | "created_since"
                )
        })
    {
        return None;
    }
    let cursor = params.get("from_date_time")?;
    chrono::DateTime::parse_from_rfc3339(cursor.strip_prefix('-').unwrap_or(cursor)).ok()?;
    params
        .get("last_pin_id")?
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0)?;
    let fields = params.iter().collect::<BTreeMap<_, _>>();
    let revision = option_env!("CHRONOPIN_REVISION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let scope = serde_json::to_vec(&(revision, origin, zone, locale, fields)).ok()?;
    Some(format!(
        "chronopin:timeline-fragment:v1:{:x}",
        Sha256::digest(scope)
    ))
}

type Rendered = Result<Bytes, StatusCode>;

// One in-flight render per key per worker process. The table retains no
// rendered pages. If a leader is cancelled, a waiter can initialize the cell.
struct Flight {
    key: String,
    result: tokio::sync::OnceCell<Rendered>,
}
static ACTIVE: LazyLock<Mutex<HashMap<String, Weak<Flight>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl Flight {
    fn acquire(key: String) -> Arc<Self> {
        let mut active = ACTIVE.lock().unwrap();
        if let Some(cell) = active.get(&key).and_then(Weak::upgrade) {
            return cell;
        }
        let cell = Arc::new(Self {
            key: key.clone(),
            result: tokio::sync::OnceCell::new(),
        });
        active.insert(key, Arc::downgrade(&cell));
        cell
    }
}
impl Drop for Flight {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap();
        // A new flight could have started after the last reference was dropped.
        if active
            .get(&self.key)
            .is_some_and(|weak| std::ptr::eq(weak.as_ptr(), self))
        {
            active.remove(&self.key);
        }
    }
}

pub(crate) async fn fragment(
    app: &App,
    scope: Option<String>,
    render: impl Future<Output = Result<Html<String>, StatusCode>>,
) -> Result<Response, StatusCode> {
    let mut status = "BYPASS";
    let bytes = if let Some((scope, mut db)) = scope.zip(app.redis.clone())
        && let Ok(generation) = db.get::<_, Option<u64>>(timeline::GENERATION).await
    {
        // Include the generation in both keys. An older render that finishes
        // after invalidation can only populate the previous generation.
        let flight = Flight::acquire(format!("{scope}:{}", generation.unwrap_or(0)));
        status = "COALESCED";
        flight
            .result
            .get_or_init(|| async {
                status = "BYPASS";
                if let Ok(Some(bytes)) = db.get::<_, Option<Vec<u8>>>(&flight.key).await {
                    status = "HIT";
                    return Ok(Bytes::from(bytes));
                }
                let data = Bytes::from(render.await?.0);
                if data.len() <= 1_048_576
                    && db
                        .set_ex::<_, _, ()>(&flight.key, &data[..], 15)
                        .await
                        .is_ok()
                {
                    status = "MISS";
                }
                Ok(data)
            })
            .await
            .clone()?
    } else {
        Bytes::from(render.await?.0)
    };
    Ok((
        [
            ("cache-control", "private, no-store"),
            ("x-fragment-cache", status),
        ],
        Html(bytes),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_isolation() {
        let mut h = HeaderMap::new();
        assert!(anonymous(&h));
        h.append("cookie", "tz=America%2FLos_Angeles".parse().unwrap());
        assert!(anonymous(&h));
        h.append("cookie", "vid=random".parse().unwrap());
        assert!(anonymous(&h));
        h.append("cookie", "token=session".parse().unwrap());
        assert!(!anonymous(&h));
        h.clear();
        h.insert("authorization", "Bearer test".parse().unwrap());
        assert!(!anonymous(&h));
    }
}

#[cfg(test)]
mod integration;
