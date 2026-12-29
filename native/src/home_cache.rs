// Only the unfiltered anonymous homepage is shared. Restrict cookies to
// the timezone and anonymous visit ID. Other sessions or preferences bypass.
use crate::{App, cookie, timeline};
use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use redis::AsyncCommands;
use sha2::{Digest, Sha256};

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
                env!("CARGO_PKG_VERSION"),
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
