//! Public guide links and the restaurant report shown under Admin › Landing pages.
use super::*;
use axum::{
    extract::{ConnectInfo, Request},
    middleware::Next,
};
use hmac::{Hmac, Mac};
use std::net::SocketAddr;

// Only add GET aliases for website pages. APIs and static assets must retain
// their exact paths. Locale dispatch adds the language back to the redirect.
pub(super) fn routes(mut pages: Router<App>) -> Router<App> {
    for path in sitemap::BASE
        .iter()
        .map(|item| item.0)
        .filter(|p| *p != "/")
        .chain([
            "/trades/outlook",
            "/notifications",
            "/notifications/trades",
            "/search",
            "/login",
            "/signup",
            "/restaurants/{region}",
            "/activities/{city}",
            "/forecasts/{slug}",
            "/company/{slug}",
            "/company/{slug}/{product}",
            "/person/{slug}",
            "/tag/{slug}",
            "/election/{year}",
            "/on-this-day/{day}",
            "/pin/{id}",
            "/pin/{id}/{slug}",
            "/admin/landing",
        ])
    {
        pages = pages.route(&format!("{path}/"), get(canonical));
    }
    for (from, to) in [
        ("/company", "/companies"),
        ("/tag", "/tags"),
        ("/person/", "/people"),
        ("/company/", "/companies"),
        ("/tag/", "/tags"),
    ] {
        pages = pages.route(from, get(move || async move { Redirect::temporary(to) }));
    }
    pages
}

async fn canonical(OriginalUri(uri): OriginalUri) -> Redirect {
    let mut dest = uri.path().trim_end_matches('/').to_owned();
    if let Some(query) = uri.query() {
        dest.push('?');
        dest.push_str(query);
    }
    Redirect::permanent(&dest)
}

fn english(path: &str) -> &str {
    if let Some((prefix, rest)) = path.strip_prefix('/').and_then(|s| s.split_once('/'))
        && locale::LANGUAGES.iter().any(|(code, _)| *code == prefix)
    {
        &path[path.len() - rest.len() - 1..]
    } else {
        path
    }
}

fn guide(path: &str) -> bool {
    path == "/restaurants"
        || path
            .strip_prefix("/restaurants/")
            .is_some_and(|city| guides::PLACES.contains_key(city))
}

fn host(s: &str) -> &str {
    s.strip_prefix("www.").unwrap_or(s)
}

fn source(s: &str) -> &str {
    let site = host(s);
    for (domain, label) in [
        ("bing.com", "Bing"),
        ("duckduckgo.com", "DuckDuckGo"),
        ("ecosia.org", "Ecosia"),
        ("baidu.com", "Baidu"),
        ("chatgpt.com", "ChatGPT"),
        ("openai.com", "ChatGPT"),
        ("perplexity.ai", "Perplexity"),
        ("facebook.com", "Facebook"),
        ("fb.com", "Facebook"),
        ("twitter.com", "X"),
        ("x.com", "X"),
        ("t.co", "X"),
        ("reddit.com", "Reddit"),
    ] {
        if site == domain || site.strip_suffix(domain).is_some_and(|p| p.ends_with('.')) {
            return label;
        }
    }
    for part in site.split('.') {
        match part {
            "google" => return "Google",
            "yahoo" => return "Yahoo",
            "yandex" => return "Yandex",
            _ => {}
        }
    }
    site.get(..120).unwrap_or(site)
}

#[derive(Debug, PartialEq)]
struct Visit {
    path: String,
    source: String,
    pin: Option<i32>,
}

fn event(path: &str, h: &HeaderMap, origin: &str) -> Option<Visit> {
    let path = english(path);
    let pin = if guide(path) {
        None
    } else {
        let id = path
            .strip_prefix("/pin/")?
            .split('/')
            .next()?
            .parse::<i32>()
            .ok()?;
        if id <= 0 {
            return None;
        }
        Some(id)
    };
    let value = |k: &str| h.get(k).and_then(|s| s.to_str().ok()).unwrap_or("");
    if metrics::bot(h)
        || !value("user-agent").starts_with("Mozilla/")
        || h.contains_key("next-router-prefetch")
        || ["purpose", "sec-purpose"]
            .iter()
            .any(|k| value(k).to_ascii_lowercase().contains("prefetch"))
        || value("cache-control").split(',').any(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "max-age=0" | "no-cache"
            )
        })
        || value("pragma").eq_ignore_ascii_case("no-cache")
    {
        return None;
    }
    let from = Url::parse(value("referer"))
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"));
    let own = Url::parse(origin).ok()?;
    let internal = from.as_ref().is_some_and(|url| {
        url.host_str().map(host) == own.host_str().map(host) && url.port() == own.port()
    });
    if pin.is_some() {
        let url = from.filter(|_| internal)?;
        let path = english(url.path()).trim_end_matches('/');
        return guide(path).then(|| Visit {
            path: path.to_owned(),
            source: String::new(),
            pin,
        });
    }
    let label = if internal {
        "internal"
    } else {
        from.as_ref()
            .and_then(Url::host_str)
            .map(source)
            .unwrap_or("direct")
    };
    Some(Visit {
        path: path.to_owned(),
        source: label.to_owned(),
        pin,
    })
}

pub(crate) async fn count(State(app): State<App>, req: Request, next: Next) -> Response {
    if req.method() != axum::http::Method::GET || app.secret.is_none() {
        return next.run(req).await;
    }
    let Some(visit) = event(req.uri().path(), req.headers(), &app.origin) else {
        return next.run(req).await;
    };
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|p| p.0.ip());
    let h = req.headers().clone();
    let res = next.run(req).await;
    if res.status() == StatusCode::OK
        && let Some(peer) = peer
    {
        // Never delay a guide, or turn a reporting failure into a page error.
        tokio::spawn(async move {
            if let Err(status) = record(&app, &h, peer, visit).await {
                eprintln!("Landing report update failed ({status})");
            }
        });
    }
    res
}

async fn record(app: &App, h: &HeaderMap, peer: std::net::IpAddr, visit: Visit) -> Result<()> {
    let viewer = crate::auth::viewer(app, h).await?;
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(app.secret.as_deref().unwrap().as_bytes())
        .expect("valid HMAC key length");
    let date = Utc::now().date_naive();
    mac.update(format!("landing\n{date}\n").as_bytes());
    if viewer > 0 {
        mac.update(format!("u:{viewer}").as_bytes());
    } else if let Some(cookie) = crate::cookie(h, "vid").filter(|s| metrics::valid_vid(s)) {
        mac.update(format!("v:{cookie}").as_bytes());
    } else {
        let ip = crate::client_ip::resolve(peer, h);
        mac.update(format!("ip:{ip}|").as_bytes());
        mac.update(h[header::USER_AGENT].as_bytes());
    }
    let key = match visit.pin {
        Some(id) => format!("\npin\n{id}"),
        None => format!("\npage\n{}", visit.path),
    };
    mac.update(key.as_bytes());
    let hash = hex::encode(mac.finalize().into_bytes());
    let db = app.db().await?;
    // A single statement ensures a retry cannot lose or double-count a visit.
    db.execute(r#"WITH cleanup AS (
        DELETE FROM "LandingSeen" WHERE day < $1::date - 1
    ), first_today AS (
        INSERT INTO "LandingSeen"(day,hash)
        SELECT $1,$2 WHERE NOT EXISTS (SELECT FROM "User" WHERE id=$3 AND role='admin')
        ON CONFLICT DO NOTHING RETURNING day
    ), visits AS (
        INSERT INTO "LandingVisit"(day,path,source)
        SELECT day,$4,$5 FROM first_today WHERE $6::integer IS NULL
        ON CONFLICT(day,path,source) DO UPDATE SET hits="LandingVisit".hits+1,"utcLastDateTime"=now()
    )
    INSERT INTO "LandingClick"(day,"fromPath","pinId")
    SELECT day,$4,$6 FROM first_today WHERE $6 IS NOT NULL
    ON CONFLICT(day,"fromPath","pinId") DO UPDATE SET hits="LandingClick".hits+1,"utcLastDateTime"=now()"#,
    &[&date,&hash,&viewer,&visit.path,&visit.source,&visit.pin]).await.map_err(crate::db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ORIGIN: &str = "https://www.chronopin.com";

    #[test]
    fn count_only_real_guide_navigation_and_first_party_openings() {
        let mut h = HeaderMap::new();
        h.insert(
            header::USER_AGENT,
            "Mozilla/5.0 Chrome/130".parse().unwrap(),
        );
        h.insert(
            header::REFERER,
            "https://www.google.com/search?q=private".parse().unwrap(),
        );
        let visit = event("/fr/restaurants/san-diego", &h, ORIGIN).unwrap();
        assert_eq!(visit.source, "Google");
        assert_eq!(visit.path, "/restaurants/san-diego");
        assert!(event("/travel", &h, ORIGIN).is_none());
        assert!(event("/pin/3/example", &h, ORIGIN).is_none());
        h.insert(
            header::REFERER,
            "https://www.chronopin.com/es/restaurants/?q=private"
                .parse()
                .unwrap(),
        );
        let click = event("/de/pin/42/example", &h, ORIGIN).unwrap();
        assert_eq!(click.path, "/restaurants");
        assert_eq!(click.pin, Some(42));
        assert_eq!(
            event("/restaurants", &h, ORIGIN).unwrap().source,
            "internal"
        );
        for (name, value) in [
            ("cache-control", "max-age=0"),
            ("sec-purpose", "prefetch;prerender"),
            ("user-agent", "Mozilla/5.0 Googlebot"),
        ] {
            let mut skip = h.clone();
            skip.insert(name, value.parse().unwrap());
            assert!(event("/restaurants", &skip, ORIGIN).is_none());
        }
    }
}
