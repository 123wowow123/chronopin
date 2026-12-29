use super::*;
use crate::db_error;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/llms.txt", get(index))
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

fn plain(s: &str, n: usize) -> String {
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
    let db = app.pool.get().await.map_err(db_error)?;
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
    let db = app.pool.get().await.map_err(db_error)?;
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
        for offset in (0..count.max(1)).step_by(24) {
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
