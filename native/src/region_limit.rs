//! Shared regional visitor budget across page and API reads.
//! The checked-in APNIC allocation snapshot was converted from the 2026-10-30 list.
use super::App;
use axum::{
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use std::{
    collections::HashSet,
    net::{IpAddr, SocketAddr},
    sync::{LazyLock, Mutex},
    time::Instant,
};
#[derive(serde::Deserialize)]
struct Ranges {
    v4: Vec<(u64, u64)>,
    v6: Vec<(u64, u64)>,
}
static RANGES: LazyLock<Ranges> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/china_ranges.json")).expect("APNIC range table")
});
static PROXIES: LazyLock<Vec<IpAddr>> = LazyLock::new(|| {
    std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
});
pub(crate) fn visitor(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    crate::extra::client_ip(peer.to_canonical(), headers, &PROXIES).to_canonical()
}
static CRAWLER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(include_str!("data/exempt_crawlers.txt")).expect("Crawler regex")
});
fn contains(ip: IpAddr) -> bool {
    if ip.is_loopback() {
        return false;
    }
    let (ranges, n) = match ip.to_canonical() {
        IpAddr::V4(a) => (&RANGES.v4, u32::from(a) as u64),
        IpAddr::V6(a) => (&RANGES.v6, (u128::from(a) >> 64) as u64),
    };
    let i = ranges.partition_point(|r| r.0 <= n);
    i > 0 && ranges[i - 1].1 >= n
}
struct Window {
    start: Instant,
    seen: HashSet<IpAddr>,
}
impl Window {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            seen: HashSet::new(),
        }
    }
    fn retry(&mut self, ip: IpAddr, now: Instant) -> Option<u64> {
        let seconds = now.saturating_duration_since(self.start).as_secs();
        if seconds >= 60 {
            self.start = now;
            self.seen.clear()
        }
        if self.seen.len() < 60 || self.seen.contains(&ip) {
            self.seen.insert(ip);
            None
        } else {
            Some(60 - seconds)
        }
    }
}
static WINDOW: LazyLock<Mutex<Window>> = LazyLock::new(|| Mutex::new(Window::new(Instant::now())));
fn limited(path: &str, h: &HeaderMap) -> bool {
    if let Some(api) = path.strip_prefix("/api/") {
        return !matches!(
            api.split('/').next(),
            Some(
                "billing"
                    | "bundle"
                    | "premium"
                    | "users"
                    | "admin"
                    | "advertise"
                    | "auth"
                    | "digest"
                    | "push"
                    | "scrape"
                    | "ebay"
            )
        );
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let first = parts.next().unwrap_or("");
    let section = if first.len() == 2 || matches!(first, "zh-CN" | "zh-TW" | "pt-BR") {
        parts.next().unwrap_or("")
    } else {
        first
    };
    if matches!(
        section,
        "login"
            | "signup"
            | "heavy-use"
            | "assets"
            | "auth"
            | "logout"
            | "og"
            | "embed"
            | "upload"
            | "pin-not-found"
            | "icons"
            | "ads"
            | "platforms"
            | "restaurant-images"
            | "apps"
            | "jinsei"
            | "pachi-dodgeball"
            | "rescue-veggies"
            | ".well-known"
            | "health"
            | "sw.js"
            | "manifest.webmanifest"
            | "favicon.ico"
            | "ads.txt"
            | "privacy.html"
            | "termsofservice.html"
    ) || matches!(
        path.rsplit_once('.').map(|x| x.1),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "avif"
                | "svg"
                | "ico"
                | "woff"
                | "woff2"
                | "css"
                | "map"
        )
    ) {
        return false;
    }
    !h.get(header::USER_AGENT)
        .and_then(|s| s.to_str().ok())
        .is_some_and(|ua| CRAWLER.is_match(ua))
}
const PAID: &str = r#"SELECT coalesce(u.role='admin',false)
 OR EXISTS(SELECT FROM "AdFreeSubscription" WHERE "userId"=u.id AND (status IN ('active','past_due','trialing') OR (status='canceled' AND "currentPeriodEnd">now())))
 OR EXISTS(SELECT FROM "PremiumSubscription" WHERE "userId"=u.id AND (status IN ('active','past_due','trialing') OR (status='canceled' AND "currentPeriodEnd">now())))
 OR EXISTS(SELECT FROM "PrepaidPlan" WHERE "userId"=u.id AND plan IN ('adfree','premium','bundle') AND "utcStartDateTime"<=now() AND "utcEndDateTime">now())
 OR EXISTS(SELECT FROM "HeavyUserPlan" WHERE "userId"=u.id AND ((plan='subscription' AND status IN ('active','past_due','trialing')) OR "currentPeriodEnd">now()))
 FROM "User" u WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL"#;
async fn exempt(app: &App, h: &HeaderMap) -> bool {
    let Ok(id) = crate::auth::viewer(app, h).await else {
        return false;
    };
    if id == 0 {
        return false;
    }
    let Ok(db) = app.pool.get().await else {
        return false;
    };
    db.query_one(PAID, &[&id]).await.is_ok_and(|r| r.get(0))
}
fn blocked(seconds: u64, api: bool, h: &HeaderMap) -> Response {
    let wants_page = !api
        && h.get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.contains("text/html"));
    let mut response = if wants_page {
        let cn = h
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.to_ascii_lowercase().starts_with("zh"));
        let body = if cn {
            format!(
                r#"<p>请求过多，请在 {seconds} 秒后重试。</p><a href="/heavy-use">查看订阅方案</a>"#
            )
        } else {
            format!(
                r#"<p>Too many requests. Try again in {seconds} seconds.</p><a href="/heavy-use">View plans</a>"#
            )
        };
        Html(format!(r#"<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Chronopin</title><h1>Chronopin</h1>{body}"#)).into_response()
    } else {
        "Too many requests - please slow down.".into_response()
    };
    *response.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, seconds.into());
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "private, no-store".parse().unwrap());
    response
}
pub async fn check(State(app): State<App>, req: Request, next: Next) -> Response {
    if req.method() == Method::GET
        && let Some(ConnectInfo(peer)) = req.extensions().get::<ConnectInfo<SocketAddr>>()
    {
        let ip = visitor(peer.ip(), req.headers());
        if contains(ip)
            && limited(req.uri().path(), req.headers())
            && !exempt(&app, req.headers()).await
        {
            let wait = WINDOW
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retry(ip, Instant::now());
            if let Some(seconds) = wait {
                return blocked(
                    seconds,
                    req.uri().path().starts_with("/api/"),
                    req.headers(),
                );
            }
        }
    }
    next.run(req).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allocations() {
        for a in ["114.114.114.114", "::ffff:114.114.114.114", "2400:3200::1"] {
            assert!(contains(a.parse().unwrap()))
        }
        for a in ["8.8.8.8", "2001:4860:4860::8888", "::1"] {
            assert!(!contains(a.parse().unwrap()))
        }
        for ranges in [&RANGES.v4, &RANGES.v6] {
            assert!(ranges.windows(2).all(|p| p[0].1 < p[1].0))
        }
    }
    #[test]
    fn fixed_window() {
        let start = Instant::now();
        let mut w = Window::new(start);
        for n in 0..60 {
            assert!(w.retry(IpAddr::from([114, 114, 114, n]), start).is_none())
        }
        let ip = IpAddr::from([114, 114, 114, 61]);
        assert_eq!(
            w.retry(ip, start + std::time::Duration::from_secs(11)),
            Some(49)
        );
        assert!(w.retry(IpAddr::from([114, 114, 114, 3]), start).is_none());
        assert!(
            w.retry(ip, start + std::time::Duration::from_secs(60))
                .is_none()
        );
    }
    #[test]
    fn paths() {
        let mut h = HeaderMap::new();
        for path in [
            "/api/billing/checkout",
            "/api/users/me",
            "/zh/login",
            "/signup",
            "/assets/app.js",
            "/heavy-use",
        ] {
            assert!(!limited(path, &h))
        }
        for path in ["/api/pins", "/zh/pin/3", "/"] {
            assert!(limited(path, &h))
        }
        h.insert(header::USER_AGENT, "Googlebot".parse().unwrap());
        assert!(!limited("/pin/1", &h));
        assert!(limited("/api/main", &h));
        h.insert(header::USER_AGENT, "unknownbot".parse().unwrap());
        assert!(limited("/pin/1", &h));
        let r = blocked(39, true, &h);
        assert_eq!(r.status(), 429);
        assert_eq!(r.headers()["retry-after"], "39");
    }
}
