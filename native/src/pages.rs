// HTML is rendered on the server, including subsequent pages. No client
// template duplicates a card, and pagination works without scripts.
use crate::{App, timeline};
use axum::{
    Json, Router,
    extract::{OriginalUri, Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
};
use unicode_normalization::UnicodeNormalization;
use url::{Url, form_urlencoded};

mod account;
mod activity;
mod ads;
mod analytics;
mod browse;
mod metrics;
mod operations;
mod threads;
pub(crate) use browse::topic_name;
mod chat;
mod conflicts;
mod connections;
mod dashboard;
mod digest;
mod discussion;
pub(crate) use digest::start_digest;
mod editor;
mod embed;
mod guides;
mod hub;
mod locale;
mod market;
mod metadata;
mod notices;
mod profile;
mod publisher;
mod restaurant_admin;
mod signin;
pub(crate) use signin::landing as login_landing;
mod sitemap;
mod sky;
mod source_wiki;
mod special;
pub(crate) use source_wiki::{apply as apply_wiki, wiki_key};
mod translations;
pub(crate) use search::cards;
mod search;
pub(crate) use search::alert_ids;
pub use search::{filtered_ids, search_ids};

type Params = HashMap<String, String>;
type Result<T> = std::result::Result<T, StatusCode>;

const BAD: StatusCode = StatusCode::BAD_REQUEST;
const MISSING: StatusCode = StatusCode::NOT_FOUND;

pub fn routes() -> Router<App> {
    let pages = Router::new()
        .route("/", get(home))
        .route("/api/users/{id}", get(connections::user))
        .route("/api/users/{id}/following", get(connections::following))
        .route("/messages", get(chat::page))
        .route(
            "/assets/chat.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/chat.js"),
                )
            }),
        )
        .route("/profile/blocked", get(connections::page))
        .route("/profile/following", get(connections::page))
        .route("/profile/preferences", get(account::settings))
        .route("/profile/password", get(account::settings))
        .route("/profile/notifications", get(account::settings))
        .route("/timeline-fragment", get(fragment))
        .route("/pin/{id}", get(short_pin))
        .route("/pin/{id}/{slug}", get(pin))
        .route("/search", get(search::page))
        .route("/api/pins/search", get(search::api))
        .route("/api/search", get(search::api))
        .route(
            "/assets/chronopin.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    include_str!("../static/chronopin.css"),
                )
            }),
        )
        .route(
            "/assets/timeline.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/timeline.js"),
                )
            }),
        )
        .route(
            "/assets/pin-editor.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/pin-editor.js"),
                )
            }),
        )
        .route(
            "/assets/map-tools.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/map-tools.js"),
                )
            }),
        )
        .route(
            "/assets/series.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/series.js"),
                )
            }),
        )
        .route(
            "/assets/alerts.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/alerts.js"),
                )
            }),
        )
        .route("/favicon.ico", get(logo))
        .route("/assets/logo.svg", get(logo))
        .merge(browse::routes())
        .route("/admin/restaurants", get(restaurant_admin::page))
        .merge(dashboard::routes())
        .merge(embed::routes())
        .merge(special::routes())
        .merge(profile::routes())
        .merge(guides::routes())
        .merge(publisher::routes());
    locale::routes(pages.route_layer(axum::middleware::from_fn(signin::remember)))
        .route("/api/horoscope", get(publisher::daily))
        .route("/api/horoscope/me", get(publisher::personal))
        .merge(ads::routes())
        .merge(translations::routes())
        .route(
            "/api/admin/weekly-digest",
            axum::routing::post(digest::test),
        )
        .merge(operations::routes())
        .merge(metrics::routes())
        .merge(hub::routes())
        .merge(conflicts::routes())
        .merge(metadata::routes())
        .merge(restaurant_admin::routes())
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response
                    .headers_mut()
                    .entry(header::CACHE_CONTROL)
                    .or_insert(axum::http::HeaderValue::from_static("private, no-store"));
                response
            },
        ))
}

fn asset(mime: &'static str, content: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        content,
    )
        .into_response()
}
async fn logo() -> Response {
    asset("image/svg+xml", include_str!("../static/logo.svg"))
}
fn esc(text: &str) -> String {
    html_escape::encode_double_quoted_attribute(text).into_owned()
}
fn field<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or_default()
}
fn items<'a>(p: &'a Value, k: &str) -> &'a [Value] {
    p[k].as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn id(p: &Value) -> i64 {
    p["id"].as_i64().unwrap_or_default()
}
fn slug(title: &str) -> String {
    let plain = title
        .nfkd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_ascii_lowercase();
    plain
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
pub(crate) fn topic_slug(title: &str) -> String {
    let mut s = slug(title);
    if s.is_empty() {
        s = title
            .to_lowercase()
            .split(|c: char| c.is_whitespace() || "/?#%\\".contains(c))
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("-");
    }
    s
}
fn component(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}
fn href(p: &Value) -> String {
    let title = p["originalTitle"]
        .as_str()
        .unwrap_or_else(|| field(p, "title"));
    pin_path(id(p) as i32, title)
}
pub fn pin_path(id: i32, title: &str) -> String {
    let mut s = slug(title);
    s.truncate(80);
    let path = format!("/pin/{}/{}", id, s.trim_end_matches('-'));
    path.trim_end_matches('/').to_owned()
}
fn safe_url(s: &str) -> bool {
    Url::parse(s).is_ok_and(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
}
fn image_url(m: &Value) -> Option<String> {
    let key = field(m, "thumbName");
    if key.is_empty() {
        return None;
    }
    if safe_url(key) {
        return Some(key.to_string());
    }
    if key.starts_with('/') && !key.starts_with("//") && !key.contains('\\') {
        return Some(key.to_string());
    }
    let base = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
    if !safe_url(&base) {
        return None;
    }
    Some(format!(
        "{}{}",
        base,
        key.split('/').map(component).collect::<Vec<_>>().join("/")
    ))
}
fn zone(headers: &HeaderMap) -> Tz {
    headers
        .get(header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').find_map(|c| c.trim().strip_prefix("tz=")))
        .and_then(|s| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8()
                .ok()?
                .parse()
                .ok()
        })
        .unwrap_or(chrono_tz::UTC)
}
fn day(p: &Value, tz: Tz) -> Option<NaiveDate> {
    let at = DateTime::parse_from_rfc3339(field(p, "utcStartDateTime")).ok()?;
    Some(if p["allDay"] == true {
        at.date_naive()
    } else {
        at.with_timezone(&tz).date_naive()
    })
}
fn doc(title: &str, query: &str, body: &str) -> Html<String> {
    rendered(title, query, body, None)
}
fn rendered(
    title: &str,
    query: &str,
    body: &str,
    pin: Option<(&Value, &str, &sitemap::Policy)>,
) -> Html<String> {
    let (title, query) = (locale::title(title), esc(query));
    let social = metadata::social(&title, pin);
    let languages = locale::selector();
    let bell = notices::bell(signin::has_credentials());
    let labels = locale::script_labels(body);
    let year = Utc::now().format("%Y").to_string();
    locale::render(format!(
        r##"<!doctype html><html lang="en"><head><meta charset="utf-8">{labels}<meta name="viewport" content="width=device-width,initial-scale=1"><title>{title} · Chronopin</title>{social}<link rel="icon" href="/assets/logo.svg"><link rel="stylesheet" href="/assets/chronopin.css"><script defer src="/assets/timeline.js"></script></head><body>
<a class="skip" href="#content">Skip to content</a>
<header data-navbar><a href="/" class="brand" aria-label="Chronopin"><img width="31" height="31" src="/assets/logo.svg" alt=""><b>Chronopin</b></a>
<form action="/search" role="search"><input name="q" type="search" maxlength="500" placeholder="Search" aria-label="Search pins" value="{query}"><button aria-label="Search"><svg viewBox="0 0 24 24"><circle cx="10" cy="10" r="7"/><path d="M15 15l6 6"/></svg></button></form>
<nav><a href="/">Timeline</a><a href="/map">Map</a><a href="/profile">Account</a></nav>
{bell}<details class="menu"><summary aria-label="Menu">☰</summary><nav><a href="/">Timeline</a><a href="/map">Map</a><a href="/map?show=market">Marketplace</a><a href="/tags">All tags</a><a href="/companies">All companies</a><a href="/people">People</a><a href="/profile">My profile</a><a href="/profile/preferences">Preferences</a><a href="/messages">Messages</a><a href="/search?f=watch">Watched pins</a><a href="/profile/search-alerts">Search alerts</a><a href="/on-this-day">On this day</a><a href="/forecasts">Forecasts</a><a href="/predictions">Predictions</a><a href="/construction">Construction</a><a href="/products">Products</a><a href="/cars">Cars</a><a href="/music">Music</a><a href="/travel">Travel</a><a href="/restaurants">Restaurants</a><a href="/activities">Activities</a><a href="/trades">Trades</a><a href="/notifications">Notifications</a><a href="/create">Create</a><a href="/search-guide">Search guide</a>{languages}<button id="theme">Change theme</button></nav></details></header>
<main id="content">{body}</main><footer>© {year} Chronopin <a href="/about">About</a><a href="/embed">Embed</a><a href="/advertise">Advertise</a><a href="/premium">Premium</a><a href="/heavy-use">Heavy use</a><a href="/privacy">Privacy policy</a><a href="/terms">Terms of use</a><a href="/contact">Contact</a><a href="/search-guide">Search guide</a></footer></body></html>"##
    ))
}

fn card(p: &Value, tz: Tz, expanded: bool) -> String {
    let mut out = String::new();
    let link = href(p);
    let title = esc(field(p, "title"));
    let at = field(p, "utcStartDateTime");
    let stamp = DateTime::parse_from_rfc3339(at)
        .ok()
        .map(|t| {
            if p["allDay"] == true {
                t.format("%b %-d, %Y").to_string()
            } else {
                t.with_timezone(&tz)
                    .format("%b %-d, %Y · %-I:%M %p %Z")
                    .to_string()
            }
        })
        .unwrap_or_default();
    let _ = write!(
        out,
        r#"<article><div class="meta"><time datetime="{}">{}</time>"#,
        esc(at),
        stamp
    );
    if let Some(category) = p["categories"][0].as_str() {
        let _ = write!(
            out,
            r#"<a href="/tag/{}">{}</a>"#,
            component(&topic_slug(category)),
            esc(category)
        );
    }
    let _ = write!(out, "</div>");
    if expanded {
        let _ = write!(out, "<h1>{title}</h1>");
    } else {
        let _ = write!(out, r#"<h2><a href="{link}">{title}</a></h2>"#);
    }
    let company = field(p, "company");
    if !company.is_empty() {
        let _ = write!(
            out,
            r#"<a class="company" href="/company/{}">{}</a>"#,
            component(&topic_slug(company)),
            esc(company)
        );
    }
    if let Some(address) = p["address"].as_str() {
        let _ = write!(out, r#"<div class="address">{}</div>"#, esc(address));
    }
    if p["latitude"].is_number() && p["longitude"].is_number() {
        let _ = write!(
            out,
            r#"<a class="map-link" href="/map?pin={}">View on map</a>"#,
            id(p)
        );
    }
    for m in items(p, "media")
        .iter()
        .filter_map(image_url)
        .take(if expanded { 8 } else { 1 })
    {
        let _ = write!(
            out,
            r#"<a class="picture" href="{link}"><img loading="lazy" decoding="async" src="{}" alt="{}"></a>"#,
            esc(&m),
            title
        );
    }
    if let Some(label) = p["dateConfidence"].as_str() {
        let _ = write!(
            out,
            r#"<details class="confidence"><summary>{}</summary><p>{}</p></details>"#,
            esc(label),
            esc(field(p, "dateConfidenceReasoning"))
        );
    }
    let sources = if expanded {
        editor::sources(p)
    } else {
        Vec::new()
    };
    for key in if expanded {
        &["description", "longFormSummary"][..]
    } else {
        &["description"][..]
    } {
        let raw = field(p, key);
        if !raw.is_empty() {
            let content = if expanded {
                editor::display(raw, &sources)
            } else {
                ammonia::clean(raw)
            };
            let _ = write!(out, r#"<div class="copy">{content}</div>"#);
        }
    }
    out.push_str(r#"<div class="tags">"#);
    for t in items(p, "tags")
        .iter()
        .filter(|t| t["kind"] != "reserved")
        .take(if expanded { 40 } else { 6 })
    {
        let name = field(t, "name");
        let _ = write!(
            out,
            r#"<a href="/tag/{}">{}</a>"#,
            component(&topic_slug(name)),
            esc(name)
        );
    }
    out.push_str("</div>");
    if expanded {
        for (index, url) in sources.into_iter().enumerate() {
            let number = index + 1;
            if index == 0 {
                out.push_str("<h2>Sources</h2>");
            }
            let _ = write!(
                out,
                r#"<p id="ref-{number}">[{number}] <a rel="nofollow noreferrer" href="{}">{}</a></p>"#,
                esc(url),
                esc(url)
            );
        }
        for m in items(p, "merchants") {
            let url = field(m, "url");
            if safe_url(url) {
                let _ = write!(
                    out,
                    r#"<a rel="sponsored noreferrer" href="{}">{}</a>"#,
                    esc(url),
                    esc(field(m, "label"))
                );
            }
        }
    }
    let n = id(p);
    if !expanded {
        for stock in items(p, "stocks").iter().take(3) {
            if let Some(symbol) = crate::extra::stocks::normalize(field(stock, "symbol")) {
                let _ = write!(
                    out,
                    r#"<span data-quote="{symbol}" data-quote-pin="{n}"></span>"#
                );
            }
        }
    }
    let watched = p["hasFavorite"] == true;
    let liked = p["hasLike"] == true;
    let _ = write!(
        out,
        r#"<div class="stats"><a href="/search?q={}">{}</a><span data-views="{n}">{} views</span><span>{} likes</span><button type="button" aria-pressed="{liked}" data-toggle="/api/pins/{n}/like">Like</button><button type="button" aria-pressed="{watched}" data-toggle="/api/pins/{n}/favorite">Watch</button><button type="button" data-copy="{link}">Share</button></div></article>"#,
        component(&format!("user:{}", field(&p["user"], "userName"))),
        esc(field(&p["user"], "userName")),
        p["viewCount"].as_u64().unwrap_or(0),
        p["likeCount"].as_u64().unwrap_or(0)
    );
    out
}

fn groups(pins: &[Value], markers: &[Value], tz: Tz, show_today: bool) -> String {
    let mut days = BTreeMap::<NaiveDate, (Vec<&Value>, Vec<&Value>)>::new();
    let today = Utc::now().with_timezone(&tz).date_naive();
    if show_today {
        days.entry(today).or_default();
    }
    for p in pins {
        if let Some(date) = day(p, tz) {
            days.entry(date).or_default().0.push(p)
        }
    }
    for m in markers {
        if let Some(date) = day(m, chrono_tz::UTC) {
            days.entry(date).or_default().1.push(m)
        }
    }
    let mut out = String::new();
    for (date, (cards, markers)) in days {
        let delta = (date - today).num_days();
        let when = match delta {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            -1 => "Yesterday".to_string(),
            d if d < 0 => format!("{} days ago", -d),
            d => format!("In {d} days"),
        };
        let _ = write!(
            out,
            r#"<section data-day="{date}" id="day-{date}" class="day {}"><div class="rail"><a href="/search?q=date%3A{date}">{}</a><strong>{when}</strong>"#,
            if delta == 0 {
                "today"
            } else if delta < 0 {
                "past"
            } else {
                "future"
            },
            date.format("%a, %b %-d, %Y")
        );
        for m in markers {
            let _ = write!(
                out,
                r#"<span data-marker="{}">{}</span>"#,
                id(m),
                esc(field(m, "title"))
            );
        }
        out.push_str(r#"</div><div class="cards" role="list">"#);
        for p in cards {
            let _ = write!(
                out,
                r#"<div role="listitem" id="pin-{}" data-start="{}" aria-label="{}">{}</div>"#,
                id(p),
                esc(field(p, "utcStartDateTime")),
                esc(field(p, "title")),
                card(p, tz, false)
            );
        }
        out.push_str("</div></section>");
    }
    out
}

fn query(params: &Params) -> String {
    let mut q = form_urlencoded::Serializer::new(String::new());
    for (k, v) in params {
        q.append_pair(k, v);
    }
    q.finish()
}
fn cursor(params: &Params, p: &Value, back: bool) -> String {
    let mut q = params.clone();
    q.remove("pin");
    q.remove("around");
    q.insert(
        "from_date_time".into(),
        format!(
            "{}{}",
            if back { "-" } else { "" },
            field(p, "utcStartDateTime")
        ),
    );
    q.insert("last_pin_id".into(), id(p).to_string());
    format!("/?{}", query(&q))
}
fn paging(rel: &str, url: &str, label: &str) -> String {
    format!(
        r#"<a class="pager" rel="{rel}" href="{}">{label}</a>"#,
        esc(url)
    )
}
async fn timeline_html(app: &App, mut params: Params, tz: Tz, viewer: i32) -> Result<String> {
    if let Some(lang) = locale::current() {
        params.insert("lang".into(), lang.into());
    }
    if let Some(id) = params.get("pin").and_then(|v| v.parse::<i32>().ok()) {
        let pin = timeline::detail_for(app, id, viewer, None).await?;
        params.insert("around".into(), field(&pin, "utcStartDateTime").to_string());
    }
    let size = if params.contains_key("from_date_time") {
        25
    } else {
        15
    };
    let cutoff = timeline::cutoff(&params, Utc::now())?;
    if let Some(cutoff) = cutoff {
        params.remove("created_within");
        params.insert("created_since".into(), cutoff.to_rfc3339());
    }
    let data =
        timeline::load_for(app, &params, tz.name(), timeline::View::Html, viewer, size).await?;
    let pins = items(&data, "pins");
    if pins.is_empty() {
        return Ok("<p class=empty>No pins found.</p>".into());
    }
    let mut out = paging("prev", &cursor(&params, &pins[0], true), "← Earlier pins");
    out.push_str(&groups(
        pins,
        items(&data, "dateTimes"),
        tz,
        !params.contains_key("from_date_time") && !params.contains_key("around"),
    ));
    out.push_str(&paging(
        "next",
        &cursor(&params, &pins[pins.len() - 1], false),
        "Later pins →",
    ));
    Ok(out)
}
fn timeline_controls(p: &Params) -> String {
    let date = p
        .get("around")
        .and_then(|s| s.get(..10))
        .and_then(|s| s.parse::<NaiveDate>().ok())
        .map(|d| d.to_string())
        .unwrap_or_default();
    let span = p.get("created_within").map(String::as_str).unwrap_or("");
    let watching = p.get("hasFavorite").is_some_and(|v| !v.is_empty());
    let checked = if watching { " checked" } else { "" };
    let mut choices = String::new();
    let mut matched = false;
    for (value, name) in [
        ("", "All"),
        ("12h", "12 hours"),
        ("1d", "24 hours"),
        ("3d", "3 days"),
        ("1w", "1 week"),
        ("1mo", "1 month"),
    ] {
        let selected = if value == span {
            matched = true;
            " selected"
        } else {
            ""
        };
        let _ = write!(
            choices,
            r#"<option value="{value}"{selected}>{name}</option>"#
        );
    }
    if !matched {
        let _ = write!(
            choices,
            r#"<option value="{0}" selected>{0}</option>"#,
            esc(span)
        );
    }
    let mut active = vec![];
    if !date.is_empty() {
        active.push(date.as_str());
    }
    if !span.is_empty() {
        active.push(span);
    }
    if watching {
        active.push("Watching");
    }
    let mut preserved = String::new();
    for key in ["near", "within", "lang"] {
        if let Some(value) = p.get(key) {
            let _ = write!(
                preserved,
                r#"<input type="hidden" name="{key}" value="{}">"#,
                esc(value)
            );
        }
    }
    if p.contains_key("near") && p.contains_key("within") {
        active.push("Nearby");
    }
    let status = if active.is_empty() {
        "Jump to date".into()
    } else {
        esc(&active.join(" · "))
    };
    format!(
        r#"<details class="timeline-controls"><summary>Filters · {status}</summary><form action="/">
<label>Jump to date <input type="date" name="around" value="{date}"></label>
<label>Refreshed within <select name="created_within">{choices}</select></label>
<label><input type="checkbox" name="hasFavorite" value="1"{checked}> Watching</label>{preserved}
<button>Apply</button><nav><a href="/">Today</a><a href="/tags">Tags</a><a href="/companies">Companies</a></nav>
</form></details>"#
    )
}
async fn home(
    State(app): State<App>,
    Query(params): Query<Params>,
    headers: HeaderMap,
) -> Result<Response> {
    let tz = zone(&headers);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let mut params = params;
    params.retain(|key, val| key != "around" || !val.is_empty());
    if params.get("f").is_some_and(|s| s == "watch") {
        params.insert("hasFavorite".into(), "1".into());
    }
    if viewer == 0 && params.get("hasFavorite").is_some_and(|v| !v.is_empty()) {
        let target = signin::link("/login", &format!("/?{}", query(&params)));
        return Ok(Redirect::temporary(&target).into_response());
    }
    let quotes = if viewer > 0 && !account::defaults(&app, viewer, &mut params).await? {
        " data-hide-quotes"
    } else {
        ""
    };
    let controls = timeline_controls(&params);
    let (timeline, aside) = tokio::join!(
        timeline_html(&app, params, tz, viewer),
        browse::sidebar(&app)
    );
    let title = "Chronopin: upcoming release dates, events and other important dates";
    Ok(doc(
        title,
        "",
        &format!(
            r#"<h1 class="sr">{title}</h1><div class="layout"><div id="timeline"{quotes}>{}</div><aside>{controls}{}</aside></div>"#,
            timeline?,
            aside.unwrap_or_default()
        ),
    ).into_response())
}
async fn fragment(
    State(app): State<App>,
    Query(params): Query<Params>,
    headers: HeaderMap,
) -> Result<Response> {
    let tz = zone(&headers);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let scope = app.redis.as_ref().and_then(|_| {
        crate::home_cache::fragment_scope(
            &app.origin,
            &headers,
            viewer,
            tz.name(),
            locale::current(),
            &params,
        )
    });
    crate::home_cache::fragment(&app, scope, async {
        Ok(locale::render(
            timeline_html(&app, params, tz, viewer).await?,
        ))
    })
    .await
}
async fn short_pin(
    State(app): State<App>,
    Path(id): Path<i32>,
    headers: HeaderMap,
) -> Result<Response> {
    pin(State(app), Path((id, String::new())), headers).await
}
async fn pin(
    State(app): State<App>,
    Path((n, s)): Path<(i32, String)>,
    headers: HeaderMap,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let p = timeline::detail_for(&app, n, viewer, locale::current()).await?;
    if p["id"].is_null() {
        return Err(MISSING);
    }
    let canonical = href(&p);
    if canonical != format!("/pin/{n}/{s}").trim_end_matches('/') {
        return Ok(Redirect::permanent(&canonical).into_response());
    }
    let ((admin, discussion, signals), controls, directory) = tokio::try_join!(
        discussion::load(&app, n, viewer),
        connections::pin_controls(&app, viewer, &p),
        hub::directory(&app, n)
    )?;
    let mut links = String::new();
    if viewer > 0 {
        let _ = write!(links, r#"<a href="/respond/{n}">Respond</a>"#);
        if admin || id(&p["user"]) == i64::from(viewer) {
            let _ = write!(links, r#"<a href="/update/{n}">Edit</a>"#);
        }
    }
    let thread = threads::render(&signals, n, zone(&headers));
    let map = if p["latitude"].is_number() && p["longitude"].is_number()
        || p["flightPath"].is_object()
        || signals["siteShape"] == true
        || (!thread.is_empty()
            && items(&signals, "thread")
                .iter()
                .any(|row| row["latitude"].is_number() && row["longitude"].is_number()))
    {
        format!(
            r#"<details class="pin-map" data-pin="{n}" data-shape="{}" data-lat="{}" data-lon="{}" data-track="{}"><summary>Explore map</summary><div class="map-viewport"></div><div data-map-tools></div><script defer src="/assets/map-tools.js"></script></details>"#,
            signals["siteShape"] == true,
            p["latitude"],
            p["longitude"],
            esc(&p["flightPath"].to_string())
        )
    } else {
        String::new()
    };
    let charts = analytics::render(&p, &signals);
    Ok(rendered(
        field(&p, "title"),
        "",
        &format!(
            r#"<div class="detail"><nav><a href="/?pin={n}">← Timeline</a>{links}</nav>{}{map}{controls}{thread}{charts}{directory}<div data-placement="pin-strip" data-pin="{n}"></div>{discussion}</div>"#,
            card(&p, zone(&headers), true),
        ),
        Some((&p,&canonical,&sitemap::pin_policy(&signals,&p))),
    )
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_slug() {
        assert_eq!(pin_path(42, "Björk & Crème"), "/pin/42/bjork-creme");
        assert_eq!(pin_path(5, "北京"), "/pin/5");
        assert_eq!(topic_slug("北京 上海"), "北京-上海");
        assert_eq!(pin_path(2, &"a".repeat(110)).len(), 87);
    }
    #[test]
    fn escape_untrusted_card() {
        let pin = json!({"id":1,"title":"<h3>Title","description":"<script>alert(1)</script><em>OK</em>","sourceUrl":"javascript:alert(1)","address":"\"><img onerror=evil>","tags":[{"name":"<a onfocus=evil>"}]});
        let html = card(&pin, chrono_tz::UTC, true);
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<img onerror"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("&lt;h3&gt;Title"));
        assert!(html.contains("<em>OK</em>"));
    }
    #[test]
    fn local_and_utc_days() {
        let mut pin = json!({"utcStartDateTime":"2026-01-01T00:00:00.000Z"});
        let tz = chrono_tz::America::Los_Angeles;
        assert_eq!(day(&pin, tz).unwrap().to_string(), "2025-12-31");
        pin["allDay"] = true.into();
        assert_eq!(day(&pin, tz).unwrap().to_string(), "2026-01-01");
    }
    #[test]
    fn active_filters_are_escaped() {
        let html = timeline_controls(&Params::from([
            ("around".into(), "2028-02-29".into()),
            ("created_within".into(), "2w".into()),
            ("hasFavorite".into(), "1".into()),
            ("lang".into(), "\"><script>".into()),
        ]));
        assert!(html.contains("2028-02-29 · 2w · Watching"));
        assert!(html.contains("value=\"2w\" selected"));
        assert!(html.contains("value=\"1\" checked"));
        assert!(!html.contains("<script>"));
    }
    #[test]
    fn cursor_preserves_filters() {
        let p = json!({"id":15,"utcStartDateTime":"2026-01-01T00:00:00.000Z"});
        let query = cursor(
            &Params::from([("pin".into(), "42".into()), ("near".into(), "10,30".into())]),
            &p,
            true,
        );
        assert!(query.contains("from_date_time=-2026-01-01T00"));
        assert!(
            query.contains("near=10%2C30")
                && query.contains("last_pin_id=15")
                && !query.contains("?pin=")
        );
    }
}
