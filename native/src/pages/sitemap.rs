// Bound the XML by both uncompressed bytes and entry count. Shards share one
// snapshot, so the index and every part use identical ordering.
use super::*;
use crate::db_error;
use axum::body::Bytes;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub(super) const BASE: &[(&str, &str, u8, bool)] = &[
    ("/", "hourly", 10, true),
    ("/about", "monthly", 4, true),
    ("/contact", "yearly", 3, true),
    ("/privacy", "yearly", 2, false),
    ("/terms", "yearly", 2, false),
    ("/search-guide", "monthly", 3, false),
    ("/embed", "monthly", 4, false),
    ("/map", "daily", 5, true),
    ("/tags", "daily", 6, true),
    ("/products", "daily", 6, true),
    ("/cars", "daily", 6, true),
    ("/construction", "daily", 6, true),
    ("/dams", "daily", 5, true),
    ("/forecasts", "daily", 6, true),
    ("/predictions", "daily", 5, true),
    ("/travel", "daily", 6, true),
    ("/activities", "daily", 6, true),
    ("/restaurants", "daily", 7, true),
    // Seed rankings with a pin ID survive even without a chart override.
    // The checked-in catalog already exceeds the eight-ranking threshold.
    ("/music", "daily", 5, true),
    ("/trades", "daily", 5, true),
    ("/advertise", "monthly", 4, true),
    ("/premium", "monthly", 4, true),
    ("/heavy-use", "monthly", 4, true),
    ("/companies", "daily", 6, true),
    ("/people", "daily", 6, true),
];
fn offered(config: &Value) -> Vec<&'static str> {
    locale::LANGUAGES
        .iter()
        .map(|&(lang, _)| lang)
        .filter(|lang| *lang != "en" && items(config, "locales").iter().any(|v| v == *lang))
        .collect()
}
fn language_tag(s: &str) -> &str {
    match s {
        "en" => "en-US",
        "zh" => "zh-CN",
        "pt" => "pt-BR",
        _ => s,
    }
}
fn required_views(lang: &str) -> i64 {
    match lang {
        "es" | "zh" | "fr" | "ar" | "id" | "hi" => 35,
        "de" | "ja" | "pt" | "ru" => 45,
        _ => 60,
    }
}
pub(super) struct Policy {
    pub index: bool,
    pub languages: Vec<&'static str>,
}
pub(super) fn policy(
    offered: &[&'static str],
    hide: bool,
    chars: i32,
    sources: i32,
    views: i64,
    favorite: bool,
    translated: &[String],
) -> Policy {
    let index = !hide || (chars >= 900 && sources >= 3);
    let languages = offered
        .iter()
        .copied()
        .filter(|lang| {
            !hide
                || (index
                    && chars >= 1200
                    && (favorite || views >= required_views(lang))
                    && translated.iter().any(|s| s == lang))
        })
        .collect();
    Policy { index, languages }
}
pub(super) fn pin_policy(data: &Value, pin: &Value) -> Policy {
    policy(
        &offered(&data["config"]),
        data["hide"] != false,
        data["chars"].as_i64().unwrap_or_default() as i32,
        data["sources"].as_i64().unwrap_or_default() as i32,
        pin["viewCount"].as_i64().unwrap_or_default(),
        pin["favoriteCount"].as_i64().unwrap_or_default() > 0,
        &items(data, "translations")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )
}
pub(super) fn alternates(
    out: &mut String,
    origin: &str,
    path: &str,
    languages: &[&str],
    xml: bool,
) {
    if languages.is_empty() {
        return;
    }
    let tag = if xml { "xhtml:link" } else { "link" };
    for lang in std::iter::once("en")
        .chain(languages.iter().copied())
        .chain(std::iter::once("x-default"))
    {
        let code = language_tag(lang);
        let prefix = if matches!(lang, "en" | "x-default") {
            String::new()
        } else {
            format!("/{lang}")
        };
        let suffix = if path == "/" && !prefix.is_empty() {
            ""
        } else {
            path
        };
        let _ = write!(
            out,
            r#"<{tag} rel="alternate" hreflang="{code}" href="{origin}{prefix}{suffix}" />"#
        );
    }
}
const OPEN: &str = r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">"#;
struct Builder<'a> {
    origin: &'a str,
    current: String,
    len: usize,
    parts: Vec<Bytes>,
}
impl<'a> Builder<'a> {
    fn new(origin: &'a str) -> Self {
        Self {
            origin,
            current: OPEN.to_string(),
            len: 0,
            parts: vec![],
        }
    }
    fn flush(&mut self) {
        self.current.push_str("</urlset>");
        self.parts
            .push(std::mem::replace(&mut self.current, OPEN.into()).into());
        self.len = 0;
    }
    fn add(
        &mut self,
        path: &str,
        frequency: &str,
        priority: u8,
        langs: &[&str],
        modified: Option<DateTime<Utc>>,
    ) {
        // Each locale needs its own loc with the same set of reciprocal links.
        let path = esc(path);
        let mut links = String::new();
        alternates(&mut links, self.origin, &path, langs, true);
        self.entry(&path, &links, frequency, priority, modified);
        for lang in langs {
            let suffix = if path == "/" { "" } else { &path };
            self.entry(
                &format!("/{lang}{suffix}"),
                &links,
                frequency,
                priority,
                modified,
            );
        }
    }
    fn entry(
        &mut self,
        path: &str,
        links: &str,
        frequency: &str,
        priority: u8,
        modified: Option<DateTime<Utc>>,
    ) {
        if self.origin.len() + path.len() > 2048 {
            return;
        }
        if self.len >= 50_000
            || self.current.len() + links.len() + path.len() + self.origin.len() + 256 >= 49_000_000
        {
            self.flush()
        }
        let _ = write!(self.current, "<url><loc>{}{path}</loc>{links}", self.origin);
        if let Some(at) = modified {
            let _ = write!(
                self.current,
                "<lastmod>{}</lastmod>",
                at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
        }
        let _ = write!(
            self.current,
            "<changefreq>{frequency}</changefreq><priority>{:.1}</priority></url>",
            f32::from(priority) / 10.
        );
        self.len += 1;
    }
    fn finish(mut self) -> Vec<Bytes> {
        self.flush();
        if self.parts.len() > 1 {
            let mut index = String::from(
                r#"<?xml version="1.0" encoding="UTF-8"?><sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
            );
            for part in 1..=self.parts.len() {
                let _ = write!(
                    index,
                    "<sitemap><loc>{}/sitemap.xml?part={part}</loc></sitemap>",
                    self.origin
                );
            }
            index.push_str("</sitemapindex>");
            self.parts.insert(0, index.into());
        }
        self.parts
    }
}
const PINS: &str = r#"SELECT p.id,p.title::text,coalesce(p."utcUpdatedDateTime",p."utcCreatedDateTime"),
 coalesce(q."textLength",0),coalesce(q."sourceCount",0),
 CASE WHEN $2::bool THEN (SELECT count(*) FROM "PinView" v WHERE v."pinId"=p.id) ELSE 0 END,
 CASE WHEN $2 THEN EXISTS(SELECT FROM "Favorite" f WHERE f."pinId"=p.id AND f."utcDeletedDateTime" IS NULL) ELSE false END,
 CASE WHEN $2 THEN ARRAY(SELECT t.locale::text FROM "PinTranslation" t WHERE t."pinId"=p.id AND btrim(t.title)<>'') ELSE ARRAY[]::text[] END
 FROM "Pin" p LEFT JOIN "PinSearchQuality" q ON q."pinId"=p.id
 WHERE p."utcDeletedDateTime" IS NULL AND (NOT $1::bool OR (q."textLength">=900 AND q."sourceCount">=3))
 ORDER BY p.id"#;

async fn build(app: &App, settings: &Value) -> Result<Vec<Bytes>> {
    let hide = settings["hideThinPins"]["enabled"] != false;
    let languages = offered(&settings["multilingual"]);
    let origin = esc(&app.origin);
    let mut xml = Builder::new(&origin);
    for &(path, frequency, priority, translate) in BASE {
        let variants: Vec<_> = languages
            .iter()
            .copied()
            .filter(|lang| translate && seo::translated(path, lang))
            .collect();
        xml.add(path, frequency, priority, &variants, None);
    }
    for region in guides::PLACES.keys() {
        xml.add(
            &format!("/restaurants/{}", component(region)),
            "daily",
            7,
            &[],
            None,
        );
    }
    for city in guides::CITIES.keys() {
        xml.add(
            &format!("/activities/{}", component(city)),
            "daily",
            6,
            &[],
            None,
        );
    }
    for n in 1..=366 {
        let day = NaiveDate::from_yo_opt(2024, n).unwrap();
        xml.add(
            &format!("/on-this-day/{}", day.format("%m-%d")),
            "daily",
            5,
            &languages,
            None,
        );
    }
    for kind in ["tag", "company", "person", "forecasts"] {
        for item in browse::entries(app, kind).await? {
            let topic = matches!(kind, "tag" | "company");
            if topic && item.count < 8 {
                continue;
            }
            xml.add(
                &format!("/{kind}/{}", component(&item.slug)),
                "daily",
                if kind == "forecasts" { 6 } else { 7 },
                if !topic || item.count < 50 {
                    &[]
                } else {
                    &languages
                },
                None,
            );
        }
    }
    let db = app.db().await?;
    let rows = db
        .query(PINS, &[&hide, &(hide && !languages.is_empty())])
        .await
        .map_err(db_error)?;
    drop(db);
    for row in rows {
        let rule = policy(
            &languages,
            hide,
            row.get(3),
            row.get(4),
            row.get(5),
            row.get(6),
            &row.get::<_, Vec<String>>(7),
        );
        let path = pin_path(row.get(0), row.get(1));
        xml.add(&path, "weekly", 8, &rule.languages, Some(row.get(2)));
    }
    Ok(xml.finish())
}
struct Cache {
    origin: String,
    settings: Value,
    at: Instant,
    parts: Vec<Bytes>,
}
static CACHE: Mutex<Option<Cache>> = Mutex::const_new(None);
pub(super) async fn document(
    State(app): State<App>,
    Query(params): Query<Params>,
) -> Result<Response> {
    let part = params
        .get("part")
        .map(|v| v.parse::<usize>().map_err(|_| MISSING))
        .transpose()?
        .unwrap_or(0);
    let db = app.db().await?;
    let settings:Value=db.query_one(r#"SELECT coalesce(jsonb_object_agg(key,value),'{}'::jsonb) FROM "AppSetting" WHERE key IN ('hideThinPins','multilingual')"#,&[]).await.map_err(db_error)?.get(0);
    drop(db);
    let mut cache = CACHE.lock().await;
    if cache.as_ref().is_none_or(|entry| {
        entry.origin != app.origin.as_ref()
            || entry.settings != settings
            || entry.at.elapsed() > Duration::from_secs(300)
    }) {
        let parts = build(&app, &settings).await?;
        *cache = Some(Cache {
            origin: app.origin.to_string(),
            settings,
            at: Instant::now(),
            parts,
        });
    }
    let bytes = cache
        .as_ref()
        .and_then(|v| v.parts.get(part))
        .cloned()
        .ok_or(MISSING)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        bytes,
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_music_catalog_has_backing_pins() {
        let catalog: Value = serde_json::from_reader(flate2::read::GzDecoder::new(
            &include_bytes!("../extra/music.json.gz")[..],
        ))
        .unwrap();
        assert!(
            items(&catalog, "rankings")
                .iter()
                .filter(|row| row["pinId"].is_number())
                .count()
                >= 8
        );
    }
    #[test]
    fn language_gates_and_english_floor() {
        let offered = offered(&json!({"locales":["es","ja","ko","en","es","unknown"]}));
        assert_eq!(offered, ["es", "ja", "ko"]);
        let translated = ["es".to_owned(), "ja".to_owned(), "ko".to_owned()];
        let check = |chars, sources, views, favorite| {
            policy(&offered, true, chars, sources, views, favorite, &translated)
        };
        assert!(!check(899, 3, 90, true).index);
        assert!(!check(1200, 2, 90, true).index);
        assert!(check(900, 3, 0, false).index);
        assert!(check(1199, 3, 90, true).languages.is_empty());
        assert_eq!(check(1200, 3, 35, false).languages, ["es"]);
        assert_eq!(check(1200, 3, 45, false).languages, ["es", "ja"]);
        assert_eq!(check(1200, 3, 60, false).languages, offered);
        assert_eq!(check(1200, 3, 0, true).languages, offered);
        assert_eq!(
            policy(&offered, true, 1200, 3, 60, true, &[])
                .languages
                .len(),
            0
        );
        assert_eq!(
            policy(&offered, false, 0, 0, 0, false, &[]).languages,
            offered
        );
    }
    #[test]
    fn chunks_and_alternates() {
        let mut xml = Builder::new("https://example.invalid");
        xml.add("/", "hourly", 10, &["zh", "pt"], None);
        assert_eq!(xml.len, 3);
        assert!(
            xml.current
                .contains("<loc>https://example.invalid/pt</loc>")
        );
        assert_eq!(xml.current.matches("hreflang=\"zh-CN\"").count(), 3);
        xml.len = 50_000;
        xml.add("/search?q=a&b", "daily", 4, &[], None);
        let docs = xml.finish();
        assert_eq!(docs.len(), 3);
        let text = |n: usize| std::str::from_utf8(&docs[n]).unwrap();
        assert!(text(0).contains("sitemap.xml?part=2"));
        assert!(text(1).contains(r#"hreflang="zh-CN" href="https://example.invalid/zh""#));
        assert!(text(1).contains(r#"hreflang="pt-BR""#));
        assert!(text(1).contains(r#"hreflang="x-default""#));
        assert!(text(1).ends_with("</urlset>"));
        assert!(text(2).contains("search?q=a&amp;b"));
        assert!(!text(2).contains("hreflang"));
    }
}
