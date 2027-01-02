//! Public landing metadata. Keep route selection independent of the viewer and
//! never copy a search string, login redirect or checkout marker into the head.
use super::*;
use axum::{extract::Request, http::Uri, middleware::Next};
use std::sync::LazyLock;

tokio::task_local! { static ROUTE: Uri; }
tokio::task_local! { pub(super) static MAP_LISTING: Option<Value>; }
pub(super) async fn scope(req: Request, next: Next) -> Response {
    ROUTE.scope(req.uri().clone(), next.run(req)).await
}

static COPY: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/seo.json")).expect("landing metadata")
});

pub(crate) async fn preview_subject(
    app: &App,
    kind: &str,
    slug: &str,
) -> Result<(String, Vec<i32>, Option<String>)> {
    match kind {
        "company" | "tag" | "person" => {
            let entry = browse::entries(app, kind)
                .await?
                .into_iter()
                .find(|item| item.slug == slug)
                .ok_or(MISSING)?;
            let name = entry.name;
            let key = if kind == "person" { slug } else { &name };
            let dates = browse::Dates::load(app, kind, key, 0).await?;
            Ok((name, dates.preview_ids(), entry.image))
        }
        "restaurants" | "activities" => guides::preview_ids(app, kind, slug)
            .await
            .map(|(name, ids)| (name, ids, None)),
        _ => Err(MISSING),
    }
}

pub(crate) fn preview_sections() -> impl Iterator<Item = &'static str> {
    sitemap::BASE.iter().map(|entry| &entry.0[1..])
}

pub(crate) fn caption(section: &str, lang: &str) -> String {
    if let Some(text) = COPY[lang][format!("/{section}")][0].as_str() {
        return text.replace("{year}", &Utc::now().format("%Y").to_string());
    }
    let label = match section {
        "about" => "About",
        "contact" => "Contact",
        "privacy" => "Privacy policy",
        "terms" => "Terms of use",
        "search-guide" => "Search guide",
        "embed" => "Embed",
        "forecasts" => "Forecasts",
        "music" => "Music",
        "advertise" => "Advertise",
        "restaurants" => "Restaurants",
        "tags" => "Tags",
        "companies" => "Companies",
        "people" => "People",
        "trades" => "Notable trades",
        "dams" => {
            return match lang {
                "es" => "Presas de EE. UU.",
                "fr" => "Barrages américains",
                "de" => "Staudämme in den USA",
                "ja" => "米国のダム",
                "zh" => "美国水坝",
                "ko" => "미국의 댐",
                "hi" => "अमेरिका के बाँध",
                "ar" => "السدود الأمريكية",
                "th" => "เขื่อนในสหรัฐฯ",
                "it" => "Dighe negli Stati Uniti",
                "ru" => "Плотины США",
                "pt" => "Barragens dos EUA",
                "ms" => "Empangan di AS",
                "vi" => "Đập ở Hoa Kỳ",
                "id" => "Bendungan di AS",
                _ => "US dams",
            }
            .into();
        }
        _ => "Chronopin",
    };
    locale::label(lang, label).to_owned()
}

pub(super) fn translated(path: &str, lang: &str) -> bool {
    COPY[lang].get(path).is_some()
}

pub(super) struct Page {
    pub title: String,
    pub description: String,
    pub path: String,
    pub image: String,
    pub listing_revision: Option<String>,
    pub entity: Value,
    pub related: &'static [&'static str],
    pub lang: &'static str,
    pub noindex: bool,
}

pub(super) fn current(title: &str) -> Option<Page> {
    ROUTE
        .try_with(|uri| Page::new(uri, title, locale::current().unwrap_or("en")))
        .ok()
        .flatten()
}

fn offers(path: &str, title: &str) -> Value {
    let prices: &[(&str, f64)] = match path {
        "/premium" => &[
            ("Premium / month", 20.),
            ("Premium + Ad-free / month", 21.),
            ("Ad-free / month", 3.),
        ],
        "/heavy-use" => &[("30 days", 5.), ("Monthly", 4.)],
        "/advertise" => &[
            ("1,000 views", 5.),
            ("5,000 views", 10.),
            ("15,000 views / month", 20.),
        ],
        _ => return Value::Null,
    };
    let offers:Vec<_>=prices.iter().map(|(name,amount)|json!({"@type":"Offer","name":name,"price":amount,"priceCurrency":"USD"})).collect();
    json!({"@type":"Service","name":title,"provider":{"@type":"Organization","name":"Chronopin"},"offers":offers})
}

impl Page {
    fn new(uri: &Uri, heading: &str, lang: &'static str) -> Option<Self> {
        let path = uri.path();
        let mut parts = path.trim_start_matches('/').split('/');
        let root = parts.next()?;
        let key = format!("/{root}");
        let detail = parts.next();
        let is_base = detail.is_none() && sitemap::BASE.iter().any(|x| x.0 == path);
        let mut entity = Value::Null;
        let mut canonical = path.to_owned();
        let mut locale = lang;
        let mut image = if root.is_empty() {
            "/og/site".to_owned()
        } else {
            format!("/og/site/{root}")
        };
        let mut text = |k: &str, token: &str, value: &str| {
            let row = if let Some(v) = COPY[lang].get(k) {
                v
            } else {
                locale = "en";
                &COPY["en"][k]
            };
            let fill = |index: usize| {
                row[index]
                    .as_str()
                    .unwrap_or_default()
                    .replace(token, value)
            };
            (fill(0), fill(1))
        };
        let (mut title, mut description) = if is_base {
            let year = heading.strip_prefix("Products of ").unwrap_or("");
            if root == "products"
                && year.len() == 4
                && year.bytes().all(|b| b.is_ascii_digit())
                && form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                    .any(|(k, v)| k == "year" && v == year)
            {
                canonical = format!("/products?year={year}");
            }
            text(path, "{year}", year)
        } else {
            let slug = detail?;
            if slug.is_empty() {
                return None;
            }
            match root {
                "company" if parts.next().is_some() => {
                    image = "/og/site/products".into();
                    let (name, brand) = heading.rsplit_once(" · ")?;
                    entity = json!({"@type":"Product","name":name,"brand":{"@type":"Brand","name":brand}});
                    locale = "en";
                    (
                        heading.into(),
                        format!(
                            "Explore the {name} timeline from {brand}, with product milestones, release dates and sources."
                        ),
                    )
                }
                "company" | "tag" => {
                    let name = heading.strip_suffix(": upcoming dates").unwrap_or(heading);
                    if root == "company" {
                        entity = json!({"@type":"Organization","name":name});
                    }
                    image = if root == "company" {
                        "/og/site/companies"
                    } else {
                        "/og/site/tags"
                    }
                    .into();
                    text(&key, "{name}", name)
                }
                "on-this-day" => {
                    image = "/og/site".into();
                    text(&key, "{date}", heading.trim_start_matches("On this day, "))
                }
                "restaurants" => {
                    let city = heading.strip_prefix("New & Upcoming Restaurants in ")?;
                    locale = "en";
                    (
                        heading.to_owned(),
                        format!(
                            "Find new and upcoming restaurants in {city}. Explore menus, neighborhoods, opening dates and the sources behind each listing."
                        ),
                    )
                }
                "activities" => {
                    let city = heading.strip_prefix("Seasonal things to do in ")?;
                    locale = "en";
                    (
                        heading.to_owned(),
                        format!(
                            "Find activities in and around {city}, from seasonal festivals to day trips. Filter by season and check dates with the organizer."
                        ),
                    )
                }
                "person" => {
                    entity = json!({"@type":"Person","name":heading});
                    image = "/og/site/people".into();
                    locale = "en";
                    (
                        heading.to_owned(),
                        format!(
                            "Explore dates, events and sourced updates related to {heading} on Chronopin."
                        ),
                    )
                }
                "forecasts" => {
                    locale = "en";
                    (
                        heading.to_owned(),
                        format!(
                            "Explore {heading} data, historical trends and projections. Compare forecasts and review their sources."
                        ),
                    )
                }
                _ => return None,
            }
        };
        // Keep the canonical language of the full page copy. A shared link
        // can still use the translated section label below its thumbnail.
        if lang != "en" && locale == "en" {
            if is_base {
                title = caption(root, lang);
            } else if let Some(city) = heading.strip_prefix("New & Upcoming Restaurants in ") {
                title = format!("{} · {city}", locale::label(lang, "Restaurants"));
            } else if let Some(city) = heading.strip_prefix("Seasonal things to do in ") {
                title = format!("{} · {city}", locale::label(lang, "Activities"));
            }
        }
        if title.is_empty() || description.is_empty() {
            return None;
        }
        if locale != "en" {
            canonical = if canonical == "/" {
                format!("/{locale}")
            } else {
                format!("/{locale}{canonical}")
            };
        }
        if matches!(
            root,
            "restaurants" | "companies" | "tags" | "people" | "company" | "tag" | "person"
        ) && let Some(n) = form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
            .find_map(|(k, v)| (k == "offset").then(|| v.parse::<u32>().ok()).flatten())
            .filter(|n| *n > 0)
        {
            let _ = write!(canonical, "?offset={n}");
            let _ = write!(title, " · {}+", n.saturating_add(1));
        }
        if entity.is_null() {
            entity = offers(path, &title);
        }
        let related: &'static [&str] = match root {
            "premium" => &["/trades", "/people", "/heavy-use"],
            "heavy-use" => &["/premium", "/search-guide", "/map"],
            "advertise" => &["/products", "/restaurants", "/map"],
            "company" | "companies" => &["/products", "/trades", "/forecasts"],
            "products" | "cars" => &["/companies", "/forecasts", "/construction"],
            "activities" | "travel" | "restaurants" => &["/activities", "/travel", "/restaurants"],
            "trades" | "people" | "person" => &["/premium", "/companies", "/predictions"],
            "forecasts" | "predictions" => &["/trades", "/construction", "/companies"],
            "dams" | "construction" => &["/dams", "/construction", "/map"],
            "tags" | "tag" | "music" | "on-this-day" => &["/products", "/tags", "/people"],
            _ => &[],
        };
        let noindex = root == "map"
            && form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()).any(|(key, _)| {
                matches!(
                    key.as_ref(),
                    "q" | "show"
                        | "specials"
                        | "bounds"
                        | "returnTo"
                        | "fit"
                        | "at"
                        | "pin"
                        | "from"
                        | "f"
                        | "past"
                        | "future"
                        | "posted"
                        | "listings"
                        | "listing"
                        | "view"
                )
            });
        if matches!(
            root,
            "company" | "tag" | "person" | "restaurants" | "activities"
        ) && detail.is_some()
            && path.matches('/').count() == 2
        {
            image = format!("/og/topic{path}");
        }
        let mut listing_revision = None;
        if root == "map"
            && let Ok(Some(item)) = MAP_LISTING.try_with(Clone::clone)
        {
            let n = id(&item);
            title = field(&item, "title").to_owned();
            let text = metadata::plain(field(&item, "description"), 160);
            if !text.is_empty() {
                description = text;
            }
            canonical.push_str(&format!("?show=market&listing={n}"));
            if item["photo"].as_str().is_some_and(|v| !v.is_empty()) {
                image = format!("/og/listing/{n}");
                listing_revision = Some(crate::cards::revision(&item));
            }
        }
        description = metadata::plain(&description, 190);
        Some(Self {
            noindex,
            title,
            description,
            path: canonical,
            image,
            listing_revision,
            entity,
            related,
            lang: locale,
        })
    }
    pub fn links(&self) -> String {
        let mut links = String::new();
        for &path in self.related {
            if self.path == path || self.path == format!("/{}{path}", self.lang) {
                continue;
            }
            let label = match path {
                "/products" => "Products",
                "/trades" => "Notable trades",
                "/search-guide" => "Search guide",
                "/companies" => "All companies",
                "/heavy-use" => "Heavy use",
                "/forecasts" => "Forecasts",
                "/tags" => "All tags",
                "/map" => "Map",
                "/people" => "People",
                "/construction" => "Construction",
                "/activities" => "Activities",
                "/restaurants" => "Restaurants",
                "/travel" => "Travel",
                "/dams" => "US dams",
                "/predictions" => "Predictions",
                "/premium" => "Premium",
                _ => continue,
            };
            let _ = write!(
                links,
                r#"<a href="{path}">{}</a>"#,
                esc(locale::label(self.lang, label))
            );
        }
        if links.is_empty() {
            return links;
        }
        format!(r#"<nav class="related-guides" aria-label="Related guides">{links}</nav>"#)
    }
}

pub(super) fn schema(out: &mut String, value: &Value) {
    // application/ld+json is raw text in HTML. Escaping markup as JSON also
    // prevents a user-supplied title from closing the script element.
    let json = value
        .to_string()
        .replace('<', r"\u003c")
        .replace('>', r"\u003e")
        .replace('&', r"\u0026");
    let _ = write!(out, r#"<script type="application/ld+json">{json}</script>"#);
}

pub(super) fn listing<'a>(
    out: &mut String,
    kind: &str,
    rows: impl Iterator<Item = (&'a str, String)>,
) {
    let entries: Vec<_> = rows
        .filter(|(name, link)| !name.is_empty() && link.starts_with("/pin/"))
        .take(25)
        .enumerate()
        .map(|(i, (name, link))| {
            let url = format!("{}{link}", *metadata::ORIGIN);
            json!({"@type":"ListItem","position":i+1,"item":{"@type":kind,"name":name,"url":url}})
        })
        .collect();
    if !entries.is_empty() {
        schema(
            out,
            &json!({"@context":"https://schema.org","@type":"ItemList","itemListElement":entries}),
        );
    }
}

pub(super) fn pin_entity(pin: &Value) -> Value {
    let product = field(pin, "productName").trim();
    if !product.is_empty() {
        return json!({"@type":"Product","name":product});
    }
    let place = field(pin, "address").trim();
    let event = items(pin, "tags").iter().any(|t| {
        matches!(
            field(t, "name"),
            "Concert" | "Festival" | "Conference" | "Convention" | "Exhibition"
        )
    });
    let at = field(pin, "utcStartDateTime");
    if event
        && !place.is_empty()
        && !place.to_ascii_lowercase().starts_with("estimated")
        && matches!(field(pin, "dateConfidence"), "confirmed" | "scheduled")
        && DateTime::parse_from_rfc3339(at).is_ok()
    {
        let date = if pin["allDay"] == true { &at[..10] } else { at };
        return json!({"@type":"Event","name":field(pin,"title"),"startDate":date,"location":{"@type":"Place","address":place}});
    }
    Value::Null
}

pub(super) fn head(out: &mut String, page: &Page) {
    let url = format!("{}{}", *metadata::ORIGIN, page.path);
    let (href, desc) = (esc(&url), esc(&page.description));
    if page.noindex {
        out.push_str(r#"<meta name="robots" content="noindex, follow">"#);
    } else {
        let _ = write!(out, r#"<link rel="canonical" href="{href}">"#);
    }
    let _ = write!(
        out,
        r#"<meta property="og:url" content="{href}"><meta name="description" content="{desc}"><meta property="og:description" content="{desc}"><meta name="twitter:description" content="{desc}">"#
    );
    let mut graph = json!({"@context":"https://schema.org","@type":"WebPage","name":page.title,"description":page.description,"inLanguage":page.lang,"url":url,"isPartOf":{"@type":"WebSite","name":"Chronopin","url":format!("{}/",*metadata::ORIGIN)}});
    if !page.entity.is_null() {
        graph["mainEntity"] = page.entity.clone();
    }
    schema(out, &graph);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn public_catalog_has_specific_head_and_previews() {
        let mut titles = HashSet::new();
        let mut descriptions = HashSet::new();
        for &(path, _, _, _) in sitemap::BASE {
            let uri = format!("{path}?paid=1&ref=private").parse().unwrap();
            let p = Page::new(&uri, "Products of 2026", "en").unwrap();
            assert_eq!(p.path, path);
            assert!(
                titles.insert(p.title.clone()) && descriptions.insert(p.description.clone()),
                "{path}"
            );
            if path != "/" {
                assert!(preview_sections().any(|section| section == &path[1..]));
            }
            let html = metadata::social(&esc(&p.title), None, Some(&p));
            assert!(!html.contains("ref=private"));
            for token in [
                "rel=\"canonical\"",
                "name=\"description\"",
                "property=\"og:image\"",
                "property=\"og:url\"",
                "application/ld+json",
            ] {
                assert_eq!(html.matches(token).count(), 1, "{path} {token}");
            }
            let graph = html
                .split_once("ld+json\">")
                .unwrap()
                .1
                .split_once("</script>")
                .unwrap()
                .0;
            let v: Value = serde_json::from_str(graph).unwrap();
            assert_eq!(v["name"], p.title);
            assert_eq!(v["description"], p.description);
        }
        assert!(!preview_sections().any(|section| section == "arbitrary-user-text"));
        for path in [
            "/profile/ads",
            "/login",
            "/admin/users",
            "/search?q=private",
        ] {
            assert!(Page::new(&path.parse().unwrap(), "Private", "en").is_none());
        }
    }
    #[test]
    fn localized_image_caption_and_link_title_agree() {
        for &(lang, _) in locale::LANGUAGES {
            for key in preview_sections() {
                let label = caption(key, lang);
                assert!(
                    !label.is_empty() && !label.contains('{') && label != "Chronopin",
                    "{key} {lang}"
                );
            }
        }
        let spanish = Page::new(&"/advertise".parse().unwrap(), "Advertise", "es").unwrap();
        assert_eq!(spanish.title, caption("advertise", "es"));
        let city = Page::new(
            &"/restaurants/san-diego".parse().unwrap(),
            "New & Upcoming Restaurants in San Diego",
            "ja",
        )
        .unwrap();
        assert_eq!(city.title, "レストラン · San Diego");
        assert_eq!(city.image, "/og/topic/restaurants/san-diego");
    }
    #[tokio::test]
    async fn listing_url_and_preview_revision_follow_edits() {
        let mut versions = std::collections::HashSet::new();
        for (title, photo) in [("Camera", "a.jpg"), ("Lens", "a.jpg"), ("Lens", "b.jpg")] {
            let item = json!({"id":18,"title":title,"photo":photo});
            let p = MAP_LISTING
                .scope(Some(item), async {
                    Page::new(&"/map?show=market&listing=18".parse().unwrap(), "Map", "en").unwrap()
                })
                .await;
            assert!(versions.insert(p.listing_revision.unwrap()));
            assert_eq!(p.path, "/map?show=market&listing=18");
        }
    }
    #[test]
    fn localizations_and_distinct_pages() {
        for &(language, _) in locale::LANGUAGES {
            for path in ["/premium", "/heavy-use", "/", "/products"] {
                let p = Page::new(&path.parse().unwrap(), "Products of 2026", language).unwrap();
                assert_eq!(p.lang, language);
                assert!(!p.title.contains('{') && !p.description.contains('{'));
                assert!(!p.title.is_empty() && !p.description.is_empty());
            }
        }
        let canonical = |uri: &str| {
            Page::new(&uri.parse().unwrap(), "Products of 2025", "fr")
                .unwrap()
                .path
        };
        assert_eq!(canonical("/advertise?plan=custom"), "/advertise");
        assert_eq!(canonical("/premium?paid=bundle"), "/fr/premium");
        assert_eq!(
            canonical("/products?year=2025&shelf=audio"),
            "/fr/products?year=2025"
        );
        assert_eq!(
            canonical("/companies?offset=25&q=test"),
            "/companies?offset=25"
        );
    }
    #[test]
    fn markup_is_inert_and_events_need_a_known_time_and_place() {
        let payload = "</script><script>bad()</script>&";
        let mut html = String::new();
        listing(
            &mut html,
            "Restaurant",
            [
                (payload, "/pin/1/a".into()),
                ("Missing", "/restaurants".into()),
            ]
            .into_iter(),
        );
        assert_eq!(html.matches("</script>").count(), 1);
        assert!(!html.contains("Missing"));
        let raw = html
            .split_once("ld+json\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        assert_eq!(
            serde_json::from_str::<Value>(raw).unwrap()["itemListElement"][0]["item"]["name"],
            payload
        );
        let mut pin = json!({"title":"Concert","tags":[{"name":"Concert"}],"address":"Main Hall","utcStartDateTime":"2026-12-01T20:00:00Z","dateConfidence":"estimated"});
        assert!(pin_entity(&pin).is_null());
        pin["dateConfidence"] = json!("confirmed");
        assert_eq!(pin_entity(&pin)["@type"], "Event");
        pin["address"] = Value::Null;
        assert!(pin_entity(&pin).is_null());
    }
}
