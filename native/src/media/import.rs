use super::*;
use axum::{body::Bytes, extract::Query, routing::get};
use scraper::{Html, Selector};
use serde_json::json;
use std::{net::IpAddr, time::Duration};
use url::Url;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route(
            "/upload/uploadFile",
            post(upload_file).layer(DefaultBodyLimit::max(16 * MB)),
        )
        .route("/upload/fetchUrl", post(fetch_url))
        .route("/api/scrape", get(page).post(page))
        .route("/api/scrape/images", get(images))
}
async fn verified(app: &App, h: &HeaderMap, write: bool) -> Result<i32> {
    let id = actor(app, h, write).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    rights(&tx, id, true).await?;
    crate::auth::limit(format!("import:{id}"), 60, 60)?;
    Ok(id)
}
pub(crate) fn address(s: &str) -> Result<Url> {
    if s.len() > 4096 || s.chars().any(char::is_control) {
        return Err(BAD);
    }
    let u = Url::parse(s).map_err(|_| BAD)?;
    let host = u.domain().ok_or(BAD)?.trim_end_matches('.');
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !host.contains('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.ends_with(".internal")
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err(BAD);
    }
    Ok(u)
}
async fn fetch(mut url: Url, limit: usize) -> Result<(Url, Vec<u8>)> {
    if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(OFF);
    }
    for _ in 0..5 {
        let host = url.domain().ok_or(BAD)?;
        let port = url.port_or_known_default().ok_or(BAD)?;
        // Resolve once per hop and pin the transport to the approved address.
        let addrs = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| BAD)?
            .collect::<Vec<_>>();
        if addrs.is_empty() || !addrs.iter().all(|a| public(a.ip())) {
            return Err(BAD);
        }
        let client = reqwest::Client::builder()
            .no_proxy()
            .resolve_to_addrs(host, &addrs)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .user_agent("Chronopin/1.0")
            .build()
            .map_err(|_| OFF)?;
        let mut r = client
            .get(url.clone())
            .send()
            .await
            .map_err(|_| S::BAD_GATEWAY)?;
        if r.status().is_redirection() {
            let next = r
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or(BAD)?;
            url = address(url.join(next).map_err(|_| BAD)?.as_str())?;
            continue;
        }
        if !r.status().is_success() {
            return Err(S::BAD_GATEWAY);
        }
        if r.content_length().is_some_and(|n| n > limit as u64) {
            return Err(LARGE);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|_| S::BAD_GATEWAY)? {
            if bytes.len() + chunk.len() > limit {
                return Err(LARGE);
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((url, bytes));
    }
    Err(BAD)
}
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_link_local()
                && !v.is_loopback()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !(a == 100 && (64..=127).contains(&b))
                && !(a == 198 && matches!(b, 18 | 19))
                && !(a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99)))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && a != 0x3fff
        }
    }
}
pub(crate) async fn bounded(url: Url, limit: usize) -> Result<(Url, Vec<u8>)> {
    tokio::time::timeout(Duration::from_secs(20), fetch(url, limit))
        .await
        .map_err(|_| S::GATEWAY_TIMEOUT)?
}
async fn thumb(id: i32, bytes: Vec<u8>) -> Result<Json<V>> {
    let pic = tokio::task::spawn_blocking(move || image_data(bytes, "editor"))
        .await
        .map_err(|_| BAD)??;
    let name = format!("editor-{id}-{}.{}", uuid()?, pic.ext);
    let mut opts = PutOptions::default();
    opts.attributes
        .insert(Attribute::ContentType, pic.mime.into());
    store()?
        .put_opts(&key(&name), pic.bytes.into(), opts)
        .await
        .map_err(|_| OFF)?;
    let prefix = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
    Ok(Json(
        json!({"success":1,"file":{"url":format!("{}/{name}",prefix.trim_end_matches('/'))}}),
    ))
}
async fn upload_file(State(app): State<App>, h: HeaderMap, mut data: Multipart) -> Result<Json<V>> {
    let id = verified(&app, &h, true).await?;
    let _permit = SLOTS.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
    while let Some(part) = data.next_field().await.map_err(|_| BAD)? {
        if part.name() != Some("image") {
            continue;
        }
        let bytes = part.bytes().await.map_err(|_| BAD)?;
        if bytes.len() > 15 * MB {
            return Err(LARGE);
        }
        return thumb(id, bytes.to_vec()).await;
    }
    Err(BAD)
}
async fn fetch_url(State(app): State<App>, h: HeaderMap, Json(body): Json<V>) -> Result<Json<V>> {
    let id = verified(&app, &h, true).await?;
    let url = address(body["url"].as_str().ok_or(BAD)?)?;
    let _permit = SLOTS.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
    thumb(id, bounded(url, 15 * MB).await?.1).await
}
fn extract(base: &Url, html: &str) -> V {
    let doc = Html::parse_document(html);
    let mut props = HashMap::new();
    for element in doc.select(&Selector::parse("meta[content]").unwrap()) {
        if let Some(k) = element.attr("property").or_else(|| element.attr("name")) {
            props
                .entry(k.to_ascii_lowercase())
                .or_insert(element.attr("content").unwrap_or_default().trim());
        }
    }
    let title = props
        .get("og:title")
        .map(|s| s.to_string())
        .or_else(|| {
            doc.select(&Selector::parse("title").unwrap())
                .next()
                .map(|e| e.text().collect::<String>())
        })
        .unwrap_or_default();
    let desc = props
        .get("og:description")
        .or_else(|| props.get("description"))
        .copied()
        .unwrap_or("");
    let mut media = Vec::new();
    for source in ["og:image", "twitter:image"]
        .iter()
        .filter_map(|k| props.get(*k).copied())
        .chain(
            doc.select(&Selector::parse("img[src]").unwrap())
                .filter_map(|e| e.attr("src")),
        )
    {
        if let Some(u) = base
            .join(source)
            .ok()
            .and_then(|u| address(u.as_str()).ok())
            && !media.iter().any(|m: &V| m["originalUrl"] == u.as_str())
        {
            media.push(json!({"originalUrl":u.as_str(),"type":"1"}));
            if media.len() == 8 {
                break;
            }
        }
    }
    let tags = props
        .get("keywords")
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(20)
        .collect::<Vec<_>>();
    let mut out = json!({"sourceUrl":base.as_str(),"type":"web","title":title.trim().chars().take(1024).collect::<String>(),"description":desc.chars().take(10000).collect::<String>(),"media":media,"tags":tags});
    if let Some(t) = props
        .get("article:published_time")
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    {
        out["utcStartDateTime"] = json!(t.to_utc())
    }
    out
}
async fn page(
    State(app): State<App>,
    h: HeaderMap,
    method: axum::http::Method,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Result<Json<V>> {
    verified(&app, &h, method != axum::http::Method::GET).await?;
    let b: V = if method == axum::http::Method::GET {
        json!(q)
    } else {
        serde_json::from_slice(&body).map_err(|_| BAD)?
    };
    let url = address(b["url"].as_str().ok_or(BAD)?)?;
    let note = b["note"].as_str().unwrap_or("").trim();
    if note.encode_utf16().count() > 2000 {
        return Err(BAD);
    }
    let _permit = SLOTS.try_acquire().map_err(|_| S::TOO_MANY_REQUESTS)?;
    let (base, bytes) = bounded(url, 3 * MB).await?;
    let mut pin =
        tokio::task::spawn_blocking(move || extract(&base, &String::from_utf8_lossy(&bytes)))
            .await
            .map_err(|_| BAD)?;
    if !note.is_empty() {
        pin["llm"] = json!("session");
        pin["llmTasks"] = json!([{"note":note,"url":pin["sourceUrl"]}])
    }
    Ok(Json(pin))
}
async fn images(State(app): State<App>, h: HeaderMap, uri: Uri) -> Result<Json<V>> {
    let id = actor(&app, &h, false).await?;
    crate::auth::limit(format!("images:{id}"), 60, 60)?;
    let pairs = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .into_owned()
        .collect::<Vec<_>>();
    let params: HashMap<_, _> = pairs.iter().cloned().collect();
    let title = params
        .get("title")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.len() < 500)
        .ok_or(BAD)?;
    let have = params
        .get("have")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let count = params
        .get("images")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(have);
    let need = 3usize.saturating_sub(have).max(usize::from(count == 0));
    let mut images = vec![];
    if need > 0 && std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1") {
        let mut url = Url::parse("https://en.wikipedia.org/w/api.php").map_err(|_| BAD)?;
        url.query_pairs_mut().extend_pairs([
            ("action", "query"),
            ("generator", "search"),
            ("gsrsearch", title),
            ("gsrlimit", "10"),
            ("prop", "pageimages|info"),
            ("inprop", "url"),
            ("piprop", "original"),
            ("format", "json"),
        ]);
        let result: V =
            serde_json::from_slice(&bounded(url, 2 * MB).await?.1).map_err(|_| S::BAD_GATEWAY)?;
        if let Some(pages) = result["query"]["pages"].as_object() {
            for page in pages.values() {
                if let Some(src) = page["original"]["source"]
                    .as_str()
                    .filter(|s| s.starts_with("https://upload.wikimedia.org/"))
                    && !pairs.iter().any(|(k, v)| k == "skip" && v == src)
                {
                    images
                        .push(json!({"url":src,"sourceUrl":page["fullurl"],"title":page["title"]}));
                    if images.len() == need {
                        break;
                    }
                }
            }
        }
    }
    Ok(Json(json!({"images":images,"references":[]})))
}
#[test]
fn extracts_html_and_disallows_internal_targets() {
    let u = address("https://example.org/news").unwrap();
    let pin = extract(
        &u,
        "<title>Example &amp; More</title><meta property='og:image' content='/cover.jpg'><img src='/cover.jpg'><meta name='keywords' content='test, news'>",
    );
    assert_eq!(pin["title"], "Example & More");
    assert_eq!(pin["media"].as_array().unwrap().len(), 1);
    for bad in [
        "file:///demo",
        "http://localhost",
        "http://127.0.0.1",
        "https://example.org:9999",
        "https://me@example.org",
    ] {
        assert!(address(bad).is_err())
    }
    for bad in [
        "127.0.0.1",
        "10.0.0.1",
        "192.168.0.2",
        "169.254.169.254",
        "::ffff:127.0.0.1",
        "::1",
        "fd00::1",
        "2001:db8::1",
    ] {
        assert!(!public(bad.parse().unwrap()))
    }
}
