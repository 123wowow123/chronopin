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
pub(crate) mod landing;
mod metrics;
mod operations;
mod threads;
pub(crate) use browse::topic_name;
mod calendar;
mod catalog;
mod chat;
mod conflicts;
mod connections;
mod dashboard;
mod digest;
mod discussion;
pub(crate) mod display;
mod explore;
mod forecasts;
mod people;
mod predictions;
mod projects;
pub(crate) use digest::start_digest;
mod editor;
mod embed;
mod guides;
mod hub;
pub(crate) mod locale;
mod market;
mod metadata;
pub(crate) use metadata::plain;
mod navigation;
mod notices;
mod profile;
mod publisher;
mod rail;
mod restaurant_admin;
pub(crate) mod seo;
mod service_status;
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

fn fonts() -> Router<App> {
    let mut fonts = Router::new();
    let files: &[(&str, &'static [u8])] = &[
        (
            "NotoSans-cyrillic-ext.woff2",
            include_bytes!("../static/fonts/NotoSans-cyrillic-ext.woff2"),
        ),
        (
            "NotoSans-cyrillic.woff2",
            include_bytes!("../static/fonts/NotoSans-cyrillic.woff2"),
        ),
        (
            "NotoSans-devanagari.woff2",
            include_bytes!("../static/fonts/NotoSans-devanagari.woff2"),
        ),
        (
            "NotoSans-greek-ext.woff2",
            include_bytes!("../static/fonts/NotoSans-greek-ext.woff2"),
        ),
        (
            "NotoSans-greek.woff2",
            include_bytes!("../static/fonts/NotoSans-greek.woff2"),
        ),
        (
            "NotoSans-vietnamese.woff2",
            include_bytes!("../static/fonts/NotoSans-vietnamese.woff2"),
        ),
        (
            "NotoSans-latin-ext.woff2",
            include_bytes!("../static/fonts/NotoSans-latin-ext.woff2"),
        ),
        (
            "NotoSans-latin.woff2",
            include_bytes!("../static/fonts/NotoSans-latin.woff2"),
        ),
        (
            "Cinzel-latin-ext.woff2",
            include_bytes!("../static/fonts/Cinzel-latin-ext.woff2"),
        ),
        (
            "Cinzel-latin.woff2",
            include_bytes!("../static/fonts/Cinzel-latin.woff2"),
        ),
        (
            "IBMPlexSans.woff2",
            include_bytes!("../static/fonts/IBMPlexSans.woff2"),
        ),
        (
            "AstronomicSigns.ttf",
            include_bytes!("../static/fonts/AstronomicSigns.ttf"),
        ),
    ];
    for &(file, bytes) in files {
        let mime = if file.ends_with(".ttf") {
            "font/ttf"
        } else {
            "font/woff2"
        };
        fonts = fonts.route(
            &format!("/assets/fonts/{file}"),
            get(move || async move {
                (
                    [
                        (header::CONTENT_TYPE, mime),
                        (header::CACHE_CONTROL, "public, max-age=604800"),
                    ],
                    bytes,
                )
            }),
        );
    }
    fonts
}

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
        .route("/timeline-highlights", get(highlights))
        .route("/pin/{id}", get(short_pin))
        .route("/pin-service-status/{id}", get(service_status::fragment))
        .route("/pin/{id}/{slug}", get(pin))
        .route("/pin/{id}/related/cards", get(related_cards))
        .route("/search", get(search::page))
        .route("/api/pins/search", get(search::api))
        .route("/api/search", get(search::api))
        .route(
            "/assets/landing.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    concat!(
                        include_str!("../static/theme.css"),
                        include_str!("../static/chronopin.css"),
                        include_str!("../static/navigation.css"),
                        include_str!("../static/notices.css"),
                        include_str!("../static/chat.css"),
                        include_str!("../static/signin.css"),
                        include_str!("../static/plans.css")
                    ),
                )
            }),
        )
        .route(
            "/assets/chronopin.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    concat!(
                        include_str!("../static/theme.css"),
                        include_str!("../static/chronopin.css"),
                        include_str!("../static/timeline.css"),
                        include_str!("../static/navigation.css"),
                        include_str!("../static/notices.css"),
                        include_str!("../static/chat.css"),
                        include_str!("../static/cards.css"),
                        include_str!("../static/panels.css"),
                        include_str!("../static/signin.css"),
                        include_str!("../static/profile.css"),
                        include_str!("../static/plans.css"),
                        include_str!("../static/market.css"),
                        include_str!("../static/calendar.css"),
                        include_str!("../static/sections.css"),
                        include_str!("../static/dashboard.css"),
                        include_str!("../static/amazon-tags.css"),
                        include_str!("../static/projects.css"),
                        include_str!("../static/catalog.css"),
                        include_str!("../static/explore.css"),
                        include_str!("../static/predictions.css"),
                        include_str!("../static/elections.css"),
                        include_str!("../static/trades.css"),
                        include_str!("../static/weekly.css"),
                        include_str!("../static/dining.css"),
                        include_str!("../static/activities.css"),
                        include_str!("../static/forecasts.css"),
                        include_str!("../static/people.css"),
                        include_str!("../static/map.css"),
                        include_str!("../static/pin-detail.css"),
                        include_str!("../static/pin-rubrics.css"),
                        include_str!("../static/pin-insights.css"),
                        include_str!("../static/pin-reviews.css"),
                        include_str!("../static/pin-discussion.css"),
                        include_str!("../static/pin-duplicates.css"),
                        include_str!("../static/pin-service-status.css"),
                        include_str!("../static/pin-article.css"),
                        include_str!("../static/pin-map.css"),
                        include_str!("../static/pin-updates.css")
                    ),
                )
            }),
        )
        .route(
            "/assets/admin-review.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    include_str!("../static/admin-review.css"),
                )
            }),
        )
        .route(
            "/assets/admin-review.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/admin-review.js"),
                )
            }),
        )
        .route(
            "/assets/timeline.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    concat!(
                        include_str!("../static/timeline.js"),
                        "\n;",
                        include_str!("../static/navigation.js"),
                        "\n",
                        include_str!("../static/notices.js"),
                        "\n;",
                        include_str!("../static/calendar.js"),
                        "\n",
                        include_str!("../static/chat-preview.js"),
                        "\n;",
                        include_str!("../static/cards.js"),
                        "\n;",
                        include_str!("../static/pin-detail.js"),
                        "\n;",
                        include_str!("../static/panels.js"),
                        "\n;",
                        include_str!("../static/projects.js"),
                        "\n;",
                        include_str!("../static/directory.js"),
                        "\n;",
                        include_str!("../static/people.js"),
                        "\n;",
                        include_str!("../static/forecasts.js"),
                        "\n;",
                        include_str!("../static/catalog.js"),
                        "\n;",
                        include_str!("../static/dining.js"),
                        "\n;",
                        include_str!("../static/activities.js"),
                        "\n;",
                        include_str!("../static/trades.js")
                    ),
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
            "/assets/pin-panels.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    concat!(
                        include_str!("../static/pin-reviews.js"),
                        "\n;",
                        include_str!("../static/pin-duplicates.js"),
                        "\n;",
                        include_str!("../static/pin-rubrics.js"),
                        "\n;",
                        include_str!("../static/pin-discussion.js"),
                        "\n;",
                        include_str!("../static/pin-service-status.js")
                    ),
                )
            }),
        )
        .route(
            "/assets/steam-players.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../static/steam-players.js"),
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
    locale::routes(
        landing::routes(pages)
            .route_layer(axum::middleware::from_fn(seo::scope))
            .route_layer(axum::middleware::from_fn(signin::remember)),
    )
    .merge(fonts())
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

fn asset_version() -> &'static str {
    option_env!("CHRONOPIN_REVISION").unwrap_or("classic")
}

fn asset(mime: &'static str, content: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                if cfg!(debug_assertions) {
                    "no-cache"
                } else {
                    "public, max-age=3600"
                },
            ),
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
// Some imported pins store the full address of our retired public Azure
// container. Resolve those photos on the CDN without changing stored credits,
// signed URLs, third-party images, or the Azurite prefix for local uploads.
fn published_image(url: &str) -> String {
    if let Some(name) = url.strip_prefix("https://chronopin.blob.core.windows.net/thumb/")
        && !name.contains(['?', '#'])
    {
        return format!("https://img.chronopin.com/thumb/{name}");
    }
    url.to_owned()
}

fn image_url(m: &Value) -> Option<String> {
    let key = field(m, "thumbName");
    if key.is_empty() {
        return None;
    }
    if safe_url(key) {
        return Some(published_image(key));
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
    let public = seo::current(title);
    let title = public
        .as_ref()
        .map(|p| esc(&p.title))
        .unwrap_or_else(|| locale::title(title));
    let query = esc(query);
    let social = metadata::social(&title, pin, public.as_ref());
    let related = public.as_ref().map(seo::Page::links).unwrap_or_default();
    let languages = locale::selector();
    let has_credentials = signin::has_credentials();
    let bell = notices::bell(has_credentials);
    let labels = locale::script_labels(body);
    let display = display::attributes();
    let version = asset_version();
    let messenger = if has_credentials {
        format!(r#"<script defer src="/assets/chat.js?v={version}"></script>"#)
    } else {
        String::new()
    };
    // Keep optional assets in sync with the controls in this release.
    let mut body = std::borrow::Cow::Borrowed(body);
    for src in [
        r#"src="/assets/forms.js""#,
        r#"src="/assets/alerts.js""#,
        r#"src="/assets/pin-editor.js""#,
        r#"src="/assets/plans.js""#,
        r#"src="/assets/person-premium.js""#,
        r#"src="/assets/dashboard.js""#,
        r#"src="/assets/admin-review.js""#,
        r#"href="/assets/admin-review.css""#,
        r#"src="/assets/advertiser.js""#,
        r#"src="/assets/map-tools.js""#,
    ] {
        if body.contains(src) {
            body = std::borrow::Cow::Owned(
                body.replace(src, &format!("{}?v={version}\"", src.trim_end_matches('"'))),
            );
        }
    }
    let stylesheet = if public
        .as_ref()
        .is_some_and(|p| p.entity["@type"] == "Service")
    {
        "landing"
    } else {
        "chronopin"
    };
    let theme_boot = include_str!("../static/theme.js");
    let header = navigation::header(&query, &languages, &bell);
    let footer = navigation::footer(&Utc::now().format("%Y").to_string());
    locale::render(format!(
        r##"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover"><title>{title} · Chronopin</title>{social}{labels}<link rel="icon" href="/assets/logo.svg"><link rel="preload" href="/assets/fonts/NotoSans-latin.woff2" as="font" type="font/woff2" crossorigin><script>{theme_boot}</script><link rel="stylesheet" href="/assets/{stylesheet}.css?v={version}"><script defer src="/assets/timeline.js?v={version}"></script>{messenger}</head><body{display}>
<a class="skip" href="#content">Skip to content</a>
{header}
<main id="content">{body}{related}</main>{footer}</body></html>"##
    ))
}

mod pin_card;
pub(crate) use pin_card::youtube_poster;
mod pin_evidence;
mod pin_names;

fn card(p: &Value, tz: Tz, expanded: bool) -> String {
    if expanded {
        pin_card::story(p, tz)
    } else {
        pin_card::render(p, tz)
    }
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
        let tense = match delta.cmp(&0) {
            std::cmp::Ordering::Equal => "today",
            std::cmp::Ordering::Less => "past",
            std::cmp::Ordering::Greater => "future",
        };
        let _ = write!(
            out,
            r#"<section data-day="{date}" id="day-{date}" class="day {tense}" aria-label="{}">{}<div class="day-content"><div class="cards" role="list">"#,
            date.format("%m/%d/%Y"),
            rail::render(date, today, &markers, cards.is_empty())
        );
        if cards.is_empty() && !markers.is_empty() {
            out.push_str(r#"<div class="day-notes">"#);
            for m in &markers {
                let _ = write!(
                    out,
                    r#"<p><strong>{}</strong><br>{}</p>"#,
                    esc(field(m, "title")),
                    esc(field(m, "description"))
                );
            }
            out.push_str("</div>");
        }
        for p in cards {
            let _ = write!(
                out,
                r#"<div role="listitem" id="pin-{}" data-start="{}" data-priority="{}" aria-label="{}">{}</div>"#,
                id(p),
                esc(field(p, "utcStartDateTime")),
                rail::priority(p, today, date),
                esc(field(p, "title")),
                card(p, tz, false)
            );
        }
        let _ = write!(
            out,
            r#"</div><div class="day-more"><a href="/search?q=date%3A{date}">View all <span></span></a></div></div></section>"#
        );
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
fn refresh_options(span: &str) -> String {
    let mut choices = String::new();
    let mut matched = false;
    for (value, name) in [
        ("12h", "12 hours"),
        ("1d", "1 day"),
        ("3d", "3 days"),
        ("5d", "5 days"),
        ("1w", "1 week"),
        ("1mo", "1 month"),
        ("3mo", "3 months"),
        ("6mo", "6 months"),
        ("1y", "1 year"),
        ("", "All"),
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
    choices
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
    let choices = refresh_options(span);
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
    for key in ["near", "within", "lang", "hasFavorite"] {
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
        esc(locale::label(locale::current().unwrap_or("en"), "All"))
    } else {
        esc(&active.join(" · "))
    };
    let form = format!(
        r#"<form action="/">
<label class="panel-range">Refreshed within <select name="created_within">{choices}</select></label>
{preserved}<noscript><button>Apply</button></noscript></form>"#
    );
    browse::timeline_panels(&status, &form, !active.is_empty())
}
async fn home(
    State(app): State<App>,
    Query(params): Query<Params>,
    headers: HeaderMap,
) -> Result<Response> {
    let tz = zone(&headers);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let mut params = params;
    search::posted_span(&mut params);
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
            r#"<h1 class="sr">{title}</h1><div class="layout"><div id="timeline"{quotes}>{}</div><aside class="timeline-side">{controls}{}</aside></div>"#,
            timeline?,
            aside.unwrap_or_default()
        ),
    ).into_response())
}
// Reuse the timeline's server-side labels, ranking and image fallbacks
// in the phone drawer, including on pages without a timeline.
async fn highlights(State(app): State<App>) -> Result<Response> {
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        locale::render(browse::sidebar(&app).await?),
    )
        .into_response())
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
// The public related API has anonymous counts. Render this private fragment
// with the current viewer so a saved watch or like is never toggled off.
async fn related_cards(
    State(app): State<App>,
    Path(id): Path<i32>,
    headers: HeaderMap,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let ids = crate::extra::pins::related_ids(&app, id).await?;
    let pins = cards(&app, &ids, viewer, locale::current()).await?;
    Ok(related_response(&pins, zone(&headers)))
}

fn related_response(pins: &[Value], tz: Tz) -> Response {
    let html = pins.iter().map(|p| card(p, tz, false)).collect::<String>();
    (
        [(header::CACHE_CONTROL, "private, no-store")],
        locale::render(html),
    )
        .into_response()
}

async fn short_pin(
    State(app): State<App>,
    Path(id): Path<i32>,
    uri: OriginalUri,
    headers: HeaderMap,
) -> Result<Response> {
    pin(State(app), Path((id, String::new())), uri, headers).await
}
async fn pin(
    State(app): State<App>,
    Path((n, s)): Path<(i32, String)>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let p = timeline::detail_for(&app, n, viewer, locale::current()).await?;
    if p["id"].is_null() {
        return Err(MISSING);
    }
    // Older chat messages linked to a parent pin. Only forward a listing
    // which is still public and actually belongs to that pin.
    if let Some(listing) = form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .find_map(|(k, v)| (k == "listing").then(|| v.parse::<i32>().ok()).flatten())
        .filter(|id| *id > 0)
        && let Some(item) = crate::cards::listing(&app, listing).await?
        && item["pinId"] == n
    {
        return Ok(
            Redirect::temporary(&format!("/map?show=market&listing={listing}")).into_response(),
        );
    }
    let canonical = href(&p);
    if canonical != format!("/pin/{n}/{s}").trim_end_matches('/') {
        let mut destination = canonical;
        if let Some(query) = uri.query() {
            destination.push('?');
            destination.push_str(query);
        }
        return Ok(Redirect::permanent(&destination).into_response());
    }
    let ((admin, discussion, signals), controls, directory) = tokio::try_join!(
        discussion::load(&app, n, viewer, field(&p, "sourceUrl"), zone(&headers)),
        connections::pin_controls(&app, viewer, &p),
        hub::directory(&app, n)
    )?;
    let thread = threads::render(&signals, n, zone(&headers), &app.origin);
    let map = if p["latitude"].is_number() && p["longitude"].is_number()
        || p["flightPath"].is_object()
        || signals["siteShape"] == true
        || (!thread.is_empty()
            && items(&signals, "thread")
                .iter()
                .any(|row| row["latitude"].is_number() && row["longitude"].is_number()))
    {
        let title = esc(field(&p, "title"));
        let map_label = esc(locale::label(locale::current().unwrap_or("en"), "Map"));
        let flight = pin_card::flight_caption(&p["flightPath"]);
        let location = if p["latitude"].is_number() && p["longitude"].is_number() {
            format!(
                r#"<a class="pin-distance" href="/map?pin={n}" data-place-pin="{n}" data-lat="{}" data-lon="{}" referrerpolicy="no-referrer" hidden></a><div class="pin-weather" hidden></div>"#,
                p["latitude"], p["longitude"]
            )
        } else {
            String::new()
        };
        format!(
            r#"<section class="pin-map" data-pin="{n}" data-shape="{}" data-lat="{}" data-lon="{}" data-track="{}" data-title="{title}">
<div class="pin-map-frame" role="group" aria-label="{map_label} · {title}">
<div class="map-viewport"></div>
<div data-map-tools></div>
</div>{flight}{location}<script defer src="/assets/map-tools.js"></script></section>"#,
            signals["siteShape"] == true,
            p["latitude"],
            p["longitude"],
            esc(&p["flightPath"].to_string())
        )
    } else {
        String::new()
    };
    let charts = analytics::render(&p, &signals);
    let story = pin_card::story_with_signals(&p, zone(&headers), &signals, &controls, admin);
    let address = pin_card::address(&p);
    let tags = pin_names::render(&p, &signals["translatedTitles"]);
    let sources = pin_evidence::render(&p, zone(&headers));
    let correction = pin_evidence::correction(n, viewer);
    Ok(rendered(
        field(&p, "title"),
        "",
        &format!(
            r#"<div class="detail" data-pin-page><div data-pin-grid>
{story}
<aside data-pin-side>{address}{map}{thread}{directory}{charts}{tags}<div data-placement="pin-strip" data-pin="{n}"></div>{discussion}</aside>
<div data-pin-main-end>{sources}{correction}</div>
<div data-placement="pin-bottom" data-pin="{n}"></div>
</div></div>
<script defer src="/assets/pin-panels.js?v={version}"></script><section class="related" data-related="{n}" aria-labelledby="related-heading" aria-busy="true">
<h2 id="related-heading" hidden>More like this</h2><div class="results-grid"></div></section>"#,
            version = asset_version()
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
    #[tokio::test]
    async fn related_cards_are_private_ranked_and_viewer_aware() {
        let pins = [
            json!({"id":7,"title":"First <script>","hasFavorite":true}),
            json!({"id":4,"title":"Second","hasFavorite":false}),
        ];
        let response = related_response(&pins, chrono_tz::UTC);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let bytes = axum::body::to_bytes(response.into_body(), 100_000)
            .await
            .unwrap();
        let html = std::str::from_utf8(&bytes).unwrap();
        assert!(!html.contains("<script>"));
        let first = html
            .find(r#"/api/pins/7/favorite" aria-pressed="true""#)
            .unwrap();
        let second = html
            .find(r#"/api/pins/4/favorite" aria-pressed="false""#)
            .unwrap();
        assert!(first < second);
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
        assert!(html.contains(r#"type="hidden" name="hasFavorite" value="1""#));
        assert!(!html.contains("panel-options") && !html.contains("Jump to date"));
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
