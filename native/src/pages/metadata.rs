use super::*;
use crate::db_error;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/llms.txt", get(index))
        .route("/sitemap.xml", get(sitemap::document))
        .route("/robots.txt", get(robots))
        .route("/manifest.webmanifest", get(manifest))
        .route("/sitemap-restaurants.xml", get(sitemap))
        .route("/pin-not-found", get(missing))
}
async fn missing(Query(p): Query<Params>) -> Response {
    let lang = p.get("lang").map(String::as_str).unwrap_or("en");
    let lang = locale::LANGUAGES
        .iter()
        .find(|(l, _)| *l == lang)
        .map(|p| p.0)
        .unwrap_or("en");
    let (heading, body) = if p.contains_key("page") {
        (
            "Page not found",
            "That pin or page doesn't exist, or it was removed.",
        )
    } else {
        (
            "Pin not found",
            "That pin doesn't exist, or it was removed.",
        )
    };
    let prefix = if lang == "en" {
        String::new()
    } else {
        format!("/{lang}")
    };
    let title = esc(locale::label(lang, heading));
    let message = esc(locale::label(lang, body));
    let link = esc(locale::label(lang, "Back to the timeline"));
    let dir = if lang == "ar" { "rtl" } else { "ltr" };
    let html = format!(
        r#"<!doctype html><html lang="{lang}" dir="{dir}"><head><meta charset="utf-8"><meta name="robots" content="noindex"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title} · Chronopin</title><link rel="stylesheet" href="/assets/chronopin.css"></head><body><main class="prose"><h1>{title}</h1><p>{message}</p><a href="{prefix}/">{link}</a></main></body></html>"#
    );
    (MISSING, Html(html)).into_response()
}

pub(crate) fn plain(s: &str, n: usize) -> String {
    static MARKUP: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new("<[^>]*>").unwrap());
    let value = MARKUP.replace_all(s, " ");
    html_escape::decode_html_entities(&value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(['[', ']'], "")
        .chars()
        .take(n)
        .collect()
}
async fn index(State(app): State<App>) -> Result<Response> {
    let db = app.db().await?;
    let settings = db
        .query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='timelineConfidence'"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get::<_, Value>(0))
        .unwrap_or_default();
    let min = (settings["enabled"] != false).then(|| {
        settings["threshold"]
            .as_i64()
            .filter(|n| (0..=100).contains(n))
            .unwrap_or(70) as i32
    });
    let rows=db.query(r#"SELECT p.id,p.title::text,coalesce(left(p.description,2000),''),p."utcStartDateTime",p."allDay",(SELECT name::text FROM "PinTag" WHERE "pinId"=p.id AND kind='category' ORDER BY id LIMIT 1)
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND p."utcStartDateTime">=now()
 AND ($1::integer IS NULL OR coalesce((SELECT c.score FROM "PinConfidence" c WHERE c."pinId"=p.id),$1)>=$1 OR EXISTS(SELECT FROM "PinTagView" pt WHERE pt."pinId"=p.id AND (pt.name='Predicted' OR (p."dateConfidence"='estimated' AND pt.name='Prediction Market'))))
 ORDER BY p."utcStartDateTime",p.id LIMIT 300"#,&[&min]).await.map_err(db_error)?;
    let mut body = String::from(
        "# Chronopin\n\n> Chronopin tracks releases, launches, premieres, events, deadlines and laws by date. Each pin links to its sources.\n\n> Licensing: this content is not licensed for AI training, dataset building or bulk collection. Automated use needs a written agreement; see /terms and /robots.txt, and write to the contact address on /contact to ask.\n\nDates may be confirmed, scheduled, estimated, delayed or unverified. All-day entries use a calendar day. Times below use UTC. References on the pin explain the evidence for each date.\n\n## Pages\n\n",
    );
    for (label, path) in [
        ("Timeline", ""),
        ("Map", "map"),
        ("Tags", "tags"),
        ("On this day", "on-this-day"),
        ("Products", "products"),
        ("Cars", "cars"),
        ("Construction", "construction"),
        ("US dam construction", "dams"),
        ("Forecasts", "forecasts"),
        ("Travel", "travel"),
        ("Activities", "activities"),
        ("Companies", "companies"),
        ("People", "people"),
        ("About", "about"),
        ("Sitemap", "sitemap.xml"),
    ] {
        let _ = writeln!(body, "- [{label}]({}/{path})", app.origin);
    }
    body.push_str("\n## Upcoming dates\n\n");
    for row in rows {
        let title: &str = row.get(1);
        let at: DateTime<Utc> = row.get(3);
        let when = at.format(if row.get::<_, bool>(4) {
            "%Y-%m-%d"
        } else {
            "%Y-%m-%d %H:%M UTC"
        });
        let _ = write!(
            body,
            "- [{}]({}{}) - {when}",
            plain(title, 500),
            app.origin,
            pin_path(row.get(0), title)
        );
        if let Some(category) = row.get::<_, Option<&str>>(5) {
            let _ = write!(body, " · {}", plain(category, 100));
        }
        let desc = plain(row.get(2), 200);
        if !desc.is_empty() {
            let _ = write!(body, ": {desc}");
        }
        body.push('\n');
    }
    Ok(([(header::CACHE_CONTROL, "public, max-age=3600")], body).into_response())
}
async fn sitemap(State(app): State<App>) -> Result<Response> {
    let db = app.db().await?;
    let (slugs, names): (Vec<_>, Vec<_>) =
        guides::PLACES.iter().map(|(s, (n, _, _))| (s, n)).unzip();
    let rows=db.query(r#"WITH cities AS (SELECT * FROM unnest($1::text[],$2::text[]) c(slug,name)),
 curated AS (SELECT profile->>'pinSourceUrl' AS url,enabled,profile->'tile'->>'regionSlug' AS region FROM "RestaurantContent"),
 matches AS (SELECT c.slug,t."pinId" FROM cities c JOIN "PinTag" t ON t.name=c.name::citext
 WHERE EXISTS(SELECT FROM "PinTag" k WHERE k."pinId"=t."pinId" AND k.name IN ('Restaurant Opening','Restaurant','Restaurants','Top Restaurants'))
 UNION SELECT c.region,p.id FROM curated c JOIN "Pin" p ON p."sourceUrl"=c.url WHERE c.enabled AND c.region IS NOT NULL),
 active AS (SELECT m.slug,p.id FROM matches m JOIN "Pin" p ON m."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL
 AND NOT EXISTS(SELECT FROM curated c WHERE c.url=p."sourceUrl" AND (NOT c.enabled OR c.region<>m.slug))
 UNION SELECT "regionSlug",NULL::integer FROM "RestaurantSpecialVenue" WHERE enabled AND "regionSlug" IS NOT NULL)
 SELECT slug,count(id) FROM active GROUP BY slug ORDER BY slug"#,&[&slugs,&names]).await.map_err(db_error)?;
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
    );
    for r in rows {
        let slug: &str = r.get(0);
        if !guides::PLACES.contains_key(slug) {
            continue;
        }
        let count: i64 = r.get(1);
        for offset in (0..count.max(1)).step_by(25) {
            let suffix = if offset == 0 {
                String::new()
            } else {
                format!("?offset={offset}")
            };
            let _ = write!(
                xml,
                "<url><loc>{}/restaurants/{}{suffix}</loc><changefreq>daily</changefreq><priority>0.5</priority></url>",
                esc(&app.origin),
                component(slug)
            );
        }
    }
    xml.push_str("</urlset>");
    Ok((
        [
            (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        xml,
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_markdown_and_markup() {
        assert_eq!(plain("A [new] <b>pin</b>\n&amp; C", 100), "A new pin & C");
        assert_eq!(plain("東京発", 2), "東京");
    }
}

const BULK_AGENTS: &[&str] = &[
    "GPTBot",
    "ChatGPT-User",
    "OAI-SearchBot",
    "ClaudeBot",
    "Claude-User",
    "Claude-SearchBot",
    "anthropic-ai",
    "PerplexityBot",
    "Perplexity-User",
    "Google-Extended",
    "Applebot-Extended",
    "CCBot",
    "Bytespider",
    "Meta-ExternalAgent",
    "Amazonbot",
    "cohere-ai",
    "Diffbot",
    "YouBot",
    "MistralAI-User",
    "DuckAssistBot",
    "Timpibot",
    "ExaSearchBot",
    "ExaBot",
    "KeenableBot",
    "Keenable-User",
    "Reflectionbot",
    "ElevenlabsCrawler",
    "KweluxBot",
    "AhrefsBot",
    "SemrushBot",
    "MJ12bot",
    "DotBot",
    "DataForSeoBot",
    "Screaming Frog",
    "ShapBot",
    "AionBot",
];
fn crawler_rules(origin: &str) -> String {
    let mut restrictions = String::new();
    for path in [
        "/*?_rsc=", "/*&_rsc=", "/api/", "/auth/", "/upload/", "/logout",
    ] {
        let _ = writeln!(restrictions, "Disallow: {path}");
    }
    for &(lang, _) in locale::LANGUAGES {
        let prefix = if lang == "en" {
            String::new()
        } else {
            format!("/{lang}")
        };
        for path in [
            "/admin",
            "/settings",
            "/preferences",
            "/profile",
            "/following",
            "/notifications",
            "/create",
            "/update/",
            "/respond/",
            "/login",
            "/signup",
            "/messages",
            "/listings",
        ] {
            let _ = writeln!(restrictions, "Disallow: {prefix}{path}");
        }
    }
    let mut out = format!("User-agent: *\nAllow: /\n{restrictions}\n");
    for agent in BULK_AGENTS {
        let _ = writeln!(out, "User-agent: {agent}");
    }
    let _ = write!(
        out,
        "Disallow: /\n\nUser-agent: Applebot\nAllow: /\n{restrictions}Crawl-delay: 2\n\nHost: {origin}\nSitemap: {origin}/sitemap.xml\nSitemap: {origin}/sitemap-restaurants.xml\n"
    );
    out
}
async fn robots(State(app): State<App>) -> Response {
    (
        [(header::CACHE_CONTROL, "public, max-age=3600")],
        crawler_rules(&app.origin),
    )
        .into_response()
}
async fn manifest() -> Response {
    let value = json!({"id":"/","name":"Chronopin","short_name":"Chronopin",
    "description":"Discover and track upcoming release dates, events, and other important dates.",
    "start_url":"/","scope":"/","display":"standalone","background_color":"#111111","theme_color":"#13161b",
    "categories":["news","lifestyle","utilities"],"icons":[
       {"src":"/icons/icon-192.png","sizes":"192x192","type":"image/png","purpose":"any"},
       {"src":"/icons/icon-512.png","sizes":"512x512","type":"image/png","purpose":"any"},
       {"src":"/icons/icon-maskable-512.png","sizes":"512x512","type":"image/png","purpose":"maskable"}
    ]});
    (
        [
            (
                header::CONTENT_TYPE,
                "application/manifest+json; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        value.to_string(),
    )
        .into_response()
}

pub(super) static ORIGIN: LazyLock<String> = LazyLock::new(|| {
    let base = std::env::var("SITE_URL").unwrap_or_else(|_| {
        format!(
            "http://{}",
            std::env::var("BIND").unwrap_or_else(|_| "127.0.0.1:3080".into())
        )
    });
    Url::parse(&base)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
});
pub(super) fn social(
    escaped_title: &str,
    pin: Option<(&Value, &str, &sitemap::Policy)>,
    page: Option<&seo::Page>,
) -> String {
    let origin = esc(&ORIGIN);
    let mut html = String::from(
        r##"<link rel="manifest" href="/manifest.webmanifest"><link rel="apple-touch-icon" href="/apple-touch-icon.png"><meta name="theme-color" content="#13161b"><meta property="og:site_name" content="Chronopin"><meta name="twitter:card" content="summary_large_image">"##,
    );
    // Put the complete thumbnail metadata before alternate URLs and JSON-LD
    // so even clients reading only the first chunk get the image and caption.
    let (kind, path) = if let Some((pin, ..)) = pin {
        ("article", format!("/og/pin/{}", id(pin)))
    } else {
        (
            "website",
            page.map_or_else(|| "/og/site".into(), |p| p.image.clone()),
        )
    };
    let language = locale::current().unwrap_or("en");
    let region = match language {
        "en" => "en_US",
        "zh" => "zh_CN",
        "pt" => "pt_BR",
        "es" => "es_ES",
        "fr" => "fr_FR",
        "de" => "de_DE",
        "ja" => "ja_JP",
        "ko" => "ko_KR",
        "hi" => "hi_IN",
        "ar" => "ar_SA",
        "th" => "th_TH",
        "it" => "it_IT",
        "ru" => "ru_RU",
        "ms" => "ms_MY",
        "vi" => "vi_VN",
        "id" => "id_ID",
        _ => "en_US",
    };
    let _ = write!(html, r#"<meta property="og:locale" content="{region}">"#);
    let version = if let Some((pin, ..)) = pin {
        let rev = crate::cards::revision(&(
            &pin["utcUpdatedDateTime"],
            &pin["title"],
            &pin["media"],
            &pin["categories"],
            &pin["utcStartDateTime"],
            &pin["utcEndDateTime"],
            &pin["dateConfidence"],
            &pin["address"],
            &pin["latitude"],
            &pin["longitude"],
            &pin["company"],
        ));
        // An event can start or finish midway through the UTC hour.
        // Keep both the URL and renderer cache in step with the visible clock.
        let now = Utc::now().timestamp();
        let timestamp = |key: &str| {
            DateTime::parse_from_rfc3339(field(pin, key))
                .ok()
                .map(|date| date.timestamp())
        };
        let clock = crate::cards::share_time(
            timestamp("utcStartDateTime"),
            timestamp("utcEndDateTime"),
            field(pin, "dateConfidence"),
            now,
        );
        let tick = crate::cards::revision(&clock);
        format!("v=6&lang={language}&h={}&r={rev}&t={tick}", now / 3600)
    } else if let Some(rev) = page.and_then(|p| p.listing_revision.as_ref()) {
        format!("v=3&r={rev}")
    } else if path == "/og/site" || path.starts_with("/og/topic/") {
        format!("d={}&lang={language}&v=4", Utc::now().date_naive())
    } else {
        format!("v=4&lang={language}")
    };
    let image = format!("{origin}{}?{}", esc(&path), esc(&version));
    let _ = write!(
        html,
        r#"<meta property="og:type" content="{kind}"><meta property="og:title" content="{escaped_title}"><meta property="og:image" content="{image}"><meta property="og:image:type" content="image/jpeg"><meta property="og:image:width" content="1200"><meta property="og:image:height" content="630"><meta property="og:image:alt" content="{escaped_title}"><meta name="twitter:title" content="{escaped_title}"><meta name="twitter:image" content="{image}"><meta name="twitter:image:alt" content="{escaped_title}">"#
    );
    if let Some((pin, canonical, policy)) = pin {
        if !policy.index
            || locale::current().is_some_and(|v| v != "en" && !policy.languages.contains(&v))
        {
            html.push_str(r#"<meta name="robots" content="noindex, follow">"#);
        } else {
            sitemap::alternates(
                &mut html,
                &origin,
                &esc(canonical),
                &policy.languages,
                false,
            );
        }
        let lang = locale::current()
            .filter(|v| *v != "en")
            .map(|v| format!("/{v}"))
            .unwrap_or_default();
        let url = format!("{origin}{lang}{}", esc(canonical));
        let _ = write!(
            html,
            r#"<meta property="og:url" content="{url}"><link rel="canonical" href="{url}">"#
        );
        let description = ["description", "longFormSummary"]
            .iter()
            .map(|key| plain(field(pin, key), 160))
            .find(|text| !text.is_empty())
            .map(|text| esc(&text))
            .unwrap_or_else(|| format!("{escaped_title} · Chronopin"));
        let _ = write!(
            html,
            r#"<meta name="description" content="{description}"><meta property="og:description" content="{description}"><meta name="twitter:description" content="{description}">"#
        );
        let created = field(pin, "utcCreatedDateTime");
        let updated = pin["utcUpdatedDateTime"]
            .as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or(created);
        let section = items(pin, "categories")
            .first()
            .and_then(Value::as_str)
            .unwrap_or("");
        for (key, value) in [
            ("published_time", created),
            ("modified_time", updated),
            ("section", locale::label(language, section)),
        ] {
            if !value.is_empty() {
                let _ = write!(
                    html,
                    r#"<meta property="article:{key}" content="{}">"#,
                    esc(value)
                );
            }
        }
        let mut graph = json!({"@context":"https://schema.org","@type":"WebPage","name":field(pin,"title"),"url":url,"image":image.replace("&amp;","&")});
        let entity = seo::pin_entity(pin);
        if !entity.is_null() {
            graph["mainEntity"] = entity;
        }
        seo::schema(&mut html, &graph);
    } else if let Some(page) = page {
        seo::head(&mut html, page);
    }
    html
}
#[cfg(test)]
mod discovery_tests {
    use super::*;
    #[test]
    fn robots_excludes_accounts_and_bulk_agents() {
        let body = crawler_rules("https://example.invalid");
        assert_eq!(body.matches("Disallow: /ja/profile\n").count(), 2);
        assert!(body.contains("User-agent: GPTBot\n"));
        assert!(body.contains("User-agent: Applebot\nAllow: /"));
        assert_eq!(body.matches("Sitemap: https://example.invalid/").count(), 2);
    }
    #[test]
    fn pin_head_escapes_injected_html() {
        let pin = json!({"id":12,"description":"A &#34;great&#34; <em>new</em> pin"});
        let signals = json!({"chars":899,"sources":3});
        let tags = social(
            "Safe",
            Some((&pin, "/pin/12/safe", &sitemap::pin_policy(&signals, &pin))),
            None,
        );
        assert!(tags.contains("noindex, follow"));
        assert_eq!(tags.matches("/og/pin/12?v=6").count(), 3);
        assert!(tags.contains(r#"property="og:image:type" content="image/jpeg""#));
        assert!(tags.contains(r#"property="og:image:alt" content="Safe""#));
        assert!(tags.find("og:image").unwrap() < tags.find("application/ld+json").unwrap());
        assert!(tags.contains("&quot;great&quot; new pin"));
        assert!(!tags.contains("<em>"));
    }
    #[test]
    fn share_description_uses_plain_summary_then_title() {
        for (summary, expected) in [("<p>A &amp; B</p>", "A &amp; B"), ("", "Safe · Chronopin")] {
            let pin = json!({"id":12,"description":" ","longFormSummary":summary,"categories":["Sports"],"utcCreatedDateTime":"2026-01-01T00:00:00Z"});
            let tags = social(
                "Safe",
                Some((&pin, "/pin/12/safe", &sitemap::pin_policy(&json!({}), &pin))),
                None,
            );
            for key in ["twitter:description", "og:description"] {
                assert!(
                    tags.contains(&format!(r#"{key}" content="{expected}""#)),
                    "{tags}"
                );
            }
            assert!(tags.contains(r#"article:section" content="Sports""#));
            assert!(tags.contains(r#"article:modified_time" content="2026-01-01T00:00:00Z""#));
        }
    }
    #[test]
    fn changed_share_fields_change_urls_even_in_the_same_hour() {
        let image = |pin: &Value| {
            let tags = social(
                "Pin",
                Some((pin, "/pin/12/pin", &sitemap::pin_policy(&json!({}), pin))),
                None,
            );
            tags.split_once("property=\"og:image\" content=\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap()
                .to_owned()
        };
        let mut value = json!({"id":12,"title":"Original","media":[{"thumbName":"photo.jpg"}]});
        let initial = image(&value);
        value["title"] = json!("Edited");
        let changed = image(&value);
        assert_ne!(initial, changed);
        value["media"][0]["thumbName"] = json!("second.jpg");
        assert_ne!(changed, image(&value));
        for (key, new_value) in [
            ("company", json!("Example")),
            ("latitude", json!(12.6)),
            ("longitude", json!(-65.0)),
            ("utcStartDateTime", json!("2030-04-02T04:12:00Z")),
            ("utcEndDateTime", json!("2030-04-02T04:42:00Z")),
        ] {
            let before = image(&value);
            value[key] = new_value;
            assert_ne!(before, image(&value), "{key}");
        }
    }
}
