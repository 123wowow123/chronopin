use super::*;
use crate::db_error;

mod person;

pub(super) fn routes() -> Router<App> {
    let mut routes = Router::new()
        .route("/map", get(map_page))
        .route(
            "/assets/person-premium.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/person-premium.js"),
                )
            }),
        )
        .route(
            "/assets/leaflet.css",
            get(|| async {
                asset(
                    "text/css; charset=utf-8",
                    include_str!("../../static/vendor/leaflet.css"),
                )
            }),
        )
        .route(
            "/assets/leaflet.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/vendor/leaflet.js"),
                )
            }),
        )
        .route(
            "/assets/leaflet-license.txt",
            get(|| async {
                asset(
                    "text/plain; charset=utf-8",
                    include_str!("../../static/vendor/LICENSE"),
                )
            }),
        )
        .route(
            "/assets/map.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/map.js"),
                )
            }),
        )
        .route("/tags", get(directory))
        .route("/companies", get(directory))
        .route("/people", get(people::page))
        .route("/person", get(|| async { Redirect::temporary("/people") }))
        .route("/person/{slug}", get(topic))
        .route("/company/{slug}", get(topic))
        .route("/tag/{slug}", get(topic))
        .route("/forecasts", get(forecasts::page))
        .route("/forecasts/{slug}", get(forecasts::detail))
        .route(
            "/on-this-day",
            get(|headers: HeaderMap| async move {
                Redirect::temporary(&format!(
                    "/on-this-day/{}",
                    Utc::now().with_timezone(&zone(&headers)).format("%m-%d")
                ))
            }),
        )
        .route("/on-this-day/{day}", get(history))
        .route("/login", get(signin::login));
    for (path, title, content) in [
        ("/about", "About", include_str!("../../static/about.html")),
        (
            "/terms",
            "Terms of use",
            include_str!("../../static/terms.html"),
        ),
        (
            "/privacy",
            "Privacy policy",
            include_str!("../../static/privacy.html"),
        ),
        (
            "/contact",
            "Contact",
            r#"<p>Questions, press enquiries, partnerships or a problem with your account? Email us and we usually reply within two working days.</p>
            <dl class="contact-details">
              <dt>Email</dt><dd><a href="mailto:contact@chronopin.com">contact@chronopin.com</a></dd>
              <dt>Based in</dt><dd>California, United States</dd>
            </dl>
            <p>To suggest a correction, email us the pin link, the detail to change and a source we can check.</p>
            <p class="about-start"><a class="btn" href="/about">About</a><a class="btn" href="/privacy">Privacy policy</a><a class="btn" href="/terms">Terms of use</a></p>"#,
        ),
        (
            "/search-guide",
            "Search guide",
            include_str!("../../static/search-guide.html"),
        ),
    ] {
        routes = routes.route(
            path,
            get(move || async move {
                doc(
                    title,
                    "",
                    &format!(
                        r#"<section class="prose document"><h1>{title}</h1>{content}</section>"#
                    ),
                )
            }),
        );
    }
    routes
        .route("/cars", get(explore::cars))
        .route("/travel", get(explore::travel))
        .route("/construction", get(projects::construction))
        .route("/dams", get(projects::dams))
        .route("/products", get(catalog::products))
        .route("/music", get(catalog::music))
        .route("/predictions", get(predictions::page))
}
fn panel_icon(path: &'static str) -> String {
    format!(
        r#"<svg viewBox="0 0 24 24" aria-hidden="true" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
    )
}

pub(super) fn timeline_panels(status: &str, form: &str, active: bool) -> String {
    let label = |key: &str| esc(locale::label(locale::current().unwrap_or("en"), key));
    let all = label("All");
    let tags = label("Tags");
    let filter = label("Filter");
    let filters = label("Filters");
    let today = label("Today");
    let countries = label("Countries");
    let distance = label("Distance within");
    let sliders = panel_icon("M4 7h10M18 7h2M4 17h2M10 17h10M14 5v4M6 15v4");
    let chevron = panel_icon("m6 9 6 6 6-6");
    let hash = panel_icon("M3 3h9l9 9-9 9-9-9zM7 7h.01");
    let close = panel_icon("M6 6l12 12M18 6 6 18");
    let reset = panel_icon("M3 3l18 18M6 4h15l-7 8m0 4v4l-4 1v-8L3 5V4");
    let city = label("Cities");
    let categories = label("Categories");
    let reset_label = label("Reset");
    let close_label = label("Close");
    let target = panel_icon(
        "M4 12a8 8 0 1 0 16 0 8 8 0 1 0-16 0M10 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0M12 2v3M12 19v3M2 12h3M19 12h3",
    );
    let (watched_filter, week) = if signin::has_credentials() {
        let title = label("Week");
        let watched = label("Watched pins");
        let eye = panel_icon(
            "M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
        );
        let filter_label = if locale::current().is_none_or(|lang| lang == "en") {
            "Watched pins only"
        } else {
            &watched
        };
        let switch = format!(
            r#"<div><a class="panel-switch" href="/search?f=watch" data-member data-watched role="switch" aria-checked="false">{eye}{filter_label}</a></div>"#
        );
        let button = format!(
            r#"<button type="button" data-week-ahead data-watched-label="{watched}" hidden><span>{title}</span>{eye}<span></span></button>"#
        );
        (switch, button)
    } else {
        (String::new(), String::new())
    };
    format!(
        r#"<details class="timeline-controls" id="timeline-controls">
<summary>{sliders}<b>{filters}</b> <span data-active="{active}">{status}</span>{chevron}</summary>
<div class="panel-body" data-distance="{distance}">
<a href="/tags" data-cloud="tags"><b>{tags}</b> <span>{all}</span>{chevron}</a>
<a href="/map" data-cloud="country"><b>{countries}</b> <span>{all}</span>{chevron}</a>
{watched_filter}{form}
</div></details>
<div data-today-bar>
<a href="/tags" data-cloud="tags">{hash}<span>{tags} {all}</span></a>
<button type="button" aria-controls="timeline-controls" aria-expanded="false">{sliders}<span>{filter} {status}</span></button>
{week}<a href="/" data-go-today>{target}{today}</a>
</div>
<dialog class="panel-cloud" aria-labelledby="cloud-title">
<div class="cloud-heading">{hash}<h2 id="cloud-title">{tags}</h2><span data-cloud-count></span>
<input type="search" aria-label="{filter}" placeholder="{filter}">
<nav><button data-kind="tags">{tags}</button><button data-kind="categories">{categories}</button>
<button data-kind="country">{countries}</button><button data-kind="city">{city}</button></nav>
<a data-cloud-clear href="/" aria-label="{reset_label}" title="{reset_label}" hidden>{reset}</a>
<form method="dialog"><button aria-label="{close_label}">{close}</button></form></div>
<div class="cloud-scroll">
<div class="cloud-terms" data-cloud-special hidden></div><div data-cloud-saved hidden></div>
<p role="status"></p><div class="cloud-terms" data-cloud-main></div></div>
<div class="cloud-caption" aria-live="polite"></div>
</dialog>"#
    )
}

// Use the highlight feed's ranking, translation, confidence threshold and thumbnail
// selection here too. No client request or additional image lookup per row.
pub(super) async fn sidebar(app: &App) -> Result<String> {
    let mut params = Params::new();
    if let Some(lang) = locale::current() {
        params.insert("lang".into(), lang.into());
    }
    let Json(data) =
        crate::extra::pins::highlights(State(app.clone()), HeaderMap::new(), Query(params)).await?;
    Ok(highlight_panels(&data))
}

fn highlight_panels(data: &Value) -> String {
    let mut out = String::from(r#"<div class="panel-highlights">"#);
    let days = data["trending"]["days"].as_u64().unwrap_or(3);
    let trending = format!("Last {days} days");
    for (name, title, subtitle, icon, pins) in [
        (
            "trending",
            "Trending",
            trending.as_str(),
            "m3 17 6-6 4 4 8-8M15 7h6v6",
            items(&data["trending"], "pins"),
        ),
        (
            "new-pins",
            "New pins",
            "Latest",
            "M12 3.5 13.9 9 19.5 11l-5.6 2L12 18.5 10.1 13 4.5 11l5.6-2z",
            items(data, "newPins"),
        ),
    ] {
        if pins.is_empty() {
            continue;
        }
        let lang = locale::current().unwrap_or("en");
        let title = esc(locale::label(lang, title));
        let subtitle = esc(locale::label(lang, subtitle));
        let _ = write!(
            out,
            r#"<section aria-labelledby="{name}-heading"><h2 id="{name}-heading">{}{title}<small>{subtitle}</small></h2><ol>"#,
            panel_icon(icon)
        );
        for pin in pins {
            highlight_row(&mut out, pin);
        }
        out.push_str("</ol></section>");
    }
    out.push_str(r#"</div><div data-placement="timeline-side"></div>"#);
    out
}

fn highlight_row(out: &mut String, p: &Value) {
    let title = field(p, "title");
    let category = field(p, "category");
    let city = field(p, "city");
    let seed = if category.is_empty() { title } else { category };
    let hue = seed
        .chars()
        .fold(0i32, |n, c| n.wrapping_mul(31).wrapping_add(c as i32))
        .unsigned_abs()
        % 360;
    let letter = title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let _ = write!(
        out,
        r#"<li><a href="{}"><span class="panel-thumb" aria-hidden="true" style="--hue:{hue}">{letter}"#,
        href(p)
    );

    let thumb = field(p, "thumbName");
    let small = (!thumb.is_empty() && !thumb.starts_with('/') && !safe_url(thumb))
        .then(|| image_url(&json!({"thumbName":format!("s/{thumb}")})))
        .flatten();
    let full = image_url(p);
    let original = field(p, "originalUrl");
    let mut choices = [
        small.as_deref(),
        full.as_deref(),
        safe_url(original).then_some(original),
    ]
    .into_iter()
    .flatten();
    if let Some(first) = choices.next() {
        let _ = write!(
            out,
            r#"<img src="{}" loading="lazy" alt="" width="160" height="108" referrerpolicy="no-referrer""#,
            esc(first)
        );
        if p["logo"] == true {
            out.push_str(r#" class="panel-logo""#);
        }
        for (i, fallback) in choices.enumerate() {
            let _ = write!(out, r#" data-fallback{i}="{}""#, esc(fallback));
        }
        out.push('>');
    }
    let title = esc(title);
    let _ = write!(
        out,
        r#"</span><span class="panel-info"><span dir="auto" title="{title}">{title}</span><span class="panel-time">"#
    );
    if let Some(views) = p["viewCount"].as_u64() {
        let _ = write!(
            out,
            r#"<span data-views="{}">{views} views</span> · "#,
            id(p)
        );
        if let (Some(now), Some(before)) = (p["views"].as_u64(), p["previousViews"].as_u64())
            && before > 0
            && now > before
        {
            let percent = ((now - before) as f64 / before as f64 * 100.).round();
            let _ = write!(out, r#"<b>+{percent}%</b> · "#);
        }
    } else if p["hasMarket"] == true {
        let label = esc(locale::label(
            locale::current().unwrap_or("en"),
            "Live market odds",
        ));
        let _ = write!(out, r#"<span class="panel-live" title="{label}"></span>"#);
    }
    let date = field(p, "utcStartDateTime");
    let _ = write!(
        out,
        r#"<time datetime="{}" data-all-day="{}">{}</time></span>"#,
        esc(date),
        p["allDay"] == true,
        esc(date.get(..10).unwrap_or_default())
    );
    if !category.is_empty() || !city.is_empty() {
        out.push_str(r#"<span class="panel-places">"#);
        if !category.is_empty() {
            let _ = write!(out, "<span>{}</span>", esc(category));
        }
        if !city.is_empty() {
            let pin = panel_icon(
                "M12 21s-7-6.2-7-11a7 7 0 1 1 14 0c0 4.8-7 11-7 11zM9.5 10a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0",
            );
            let _ = write!(out, "<span>{pin}<span>{}</span></span>", esc(city));
        }
        out.push_str("</span>");
    }
    out.push_str("</span></a></li>");
}

#[cfg(test)]
mod marker_tests {
    use super::*;

    #[test]
    fn standalone_today_keeps_its_calendar_row_between_dated_pins() {
        let pins = [
            json!({"id":41,"title":"Past","utcStartDateTime":"2001-01-01T00:00:00Z"}),
            json!({"id":42,"title":"Future","utcStartDateTime":"2099-01-01T00:00:00Z"}),
        ];
        let html = groups(&pins, &[], chrono_tz::UTC, true);
        let (before, after) = html.split_once(r#"class="today-dot""#).unwrap();
        assert!(before.contains(r#"id="pin-41""#));
        assert!(after.starts_with(r#"></div><div class="day-tags"><a class="day-chip date""#));
        assert!(after.contains(r#"id="pin-42""#));
        assert_eq!(html.matches(r#"class="day-chip countdown""#).count(), 2);
        assert!(!groups(&pins, &[], chrono_tz::UTC, false).contains("today-dot"));
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn highlights_share_the_feed_and_escape_untrusted_content() {
        let html = highlight_panels(&json!({
            "trending":{"days":3,"pins":[{
                "id":42,"title":"A <word>","originalTitle":"The old name","category":"Demo",
                "city":"A & B","thumbName":"p.png","views":9,"previousViews":2,"viewCount":26,
                "utcStartDateTime":"2027-03-01T00:00:00Z","allDay":true
            }]},
            "newPins":[{"id":7,"title":"\"><script>","originalUrl":"javascript:bad()","hasMarket":true}]
        }));
        for fragment in [
            "Last 3 days",
            "26 views",
            "+350%",
            "/pin/42/the-old-name",
            "/s/p.png",
            "A &amp; B",
            "A &lt;word&gt;",
            "panel-live",
            "new-pins-heading",
        ] {
            assert!(html.contains(fragment), "missing {fragment}");
        }
        assert!(!html.contains("<script>"));
        assert!(!html.contains("javascript:"));
    }

    #[test]
    fn empty_highlights_do_not_leave_blank_panels() {
        let html = highlight_panels(&json!({"trending":{"pins":[]},"newPins":[]}));
        assert!(!html.contains("<section"));
        assert!(html.contains("data-placement"));
        let controls = timeline_controls(&Params::new());
        assert!(controls.contains("data-today-bar"));
        assert!(controls.contains("value=\"\" selected"));
        assert!(!controls.contains("data-week-ahead"));
    }
}

pub(super) struct Entry {
    pub(super) slug: String,
    pub(super) name: String,
    pub(super) count: i32,
    pub(super) image: Option<String>,
    category: bool,
}
pub(super) async fn entries(app: &App, kind: &str) -> Result<Vec<Entry>> {
    let sql = match kind {
        "tag" => {
            r#"SELECT t.name::text,count(*)::int,NULL::text,NULL::text,bool_or(t.kind='category') FROM "PinTagView" t JOIN "Pin" p ON p.id=t."pinId" WHERE t.kind<>'reserved' AND p."utcDeletedDateTime" IS NULL GROUP BY t.name ORDER BY 2 DESC,1"#
        }
        "company" => {
            r#"SELECT c.name::text,count(*)::int,NULL::text,max(c."logoUrl")::text,false FROM "Company" c JOIN "Pin" p ON c.id=p."companyId" WHERE p."utcDeletedDateTime" IS NULL GROUP BY c.name ORDER BY 2 DESC,1"#
        }
        "person" => {
            r#"SELECT pe.name::text,count(p.id)::int,pe.slug::text,pe."photoUrl", false FROM "Person" pe LEFT JOIN "PinPerson" l ON l."personId"=pe.id LEFT JOIN "Pin" p ON p.id=l."pinId" AND p."utcDeletedDateTime" IS NULL GROUP BY pe.id ORDER BY 2 DESC,1"#
        }
        "forecasts" => {
            r#"SELECT industry::text,count(*)::int,NULL::text,NULL::text,false FROM "IndustryForecast" GROUP BY industry ORDER BY industry"#
        }
        _ => return Err(MISSING),
    };
    let db = app.db().await?;
    let mut names = std::collections::HashSet::new();
    Ok(db
        .query(sql, &[])
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|row| {
            let name: String = row.try_get(0).ok()?;
            let slug = row
                .get::<_, Option<String>>(2)
                .unwrap_or_else(|| topic_slug(&name));
            if slug.is_empty() || !names.insert(slug.clone()) {
                return None;
            }
            Some(Entry {
                slug,
                name,
                count: row.get(1),
                image: row.get(3),
                category: row.get(4),
            })
        })
        .collect())
}
fn fold(name: &str) -> String {
    name.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

// A single batched thumbnail lookup for the first twelve category tiles.
// A missing image never removes a link from the directory.
async fn category_images(app: &App, entries: &mut [Entry]) -> Result<()> {
    let names: Vec<_> = entries
        .iter()
        .take(12)
        .filter(|e| e.category)
        .map(|e| e.name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    let db = app.db().await?;
    let pictures: HashMap<String, String> = db
        .query(
            r#"
        SELECT DISTINCT ON (t.name) t.name::text, b."Media.thumbName"::text
        FROM "PinTagView" t JOIN "PinBaseCache" b ON b.id=t."pinId"
        JOIN "Pin" p ON p.id=b.id
        WHERE t.kind='category' AND t.name=ANY($1::text[]::citext[])
          AND p."utcDeletedDateTime" IS NULL AND b."Media.thumbName" IS NOT NULL
        ORDER BY t.name,p."utcStartDateTime" DESC NULLS LAST,b.id,b."Media.id"
    "#,
            &[&names],
        )
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    for item in entries.iter_mut().take(12) {
        if let Some(key) = pictures.get(&item.name) {
            item.image = image_url(&json!({"thumbName":key}));
        }
    }
    Ok(())
}

fn directory_list(out: &mut String, kind: &str, items: &[Entry], featured: bool) {
    if items.is_empty() {
        let message = if kind == "company" {
            "No company matches that name."
        } else {
            "No tag matches."
        };
        let _ = write!(
            out,
            r#"<p role="status">{}</p>"#,
            esc(locale::label(locale::current().unwrap_or("en"), message))
        );
        return;
    }
    let mut section = "";
    for (i, e) in items.iter().enumerate() {
        let (variant, heading) = match kind {
            "company" if featured && i >= 36 => ("rows", "More"),
            "company" => ("logos", ""),
            "tag" if e.category && featured && i < 12 => ("categories", "Categories"),
            "tag" if e.category => ("pills", if i == 0 { "Categories" } else { "" }),
            "tag" => ("topics", "Tags"),
            _ => ("rows", ""),
        };
        if section != variant {
            if !section.is_empty() {
                out.push_str("</ul>")
            }
            section = variant;
            if !heading.is_empty() {
                let _ = write!(out, "<h2>{heading}</h2>");
            }
            let _ = write!(out, r#"<ul class="directory-{variant}">"#);
        }
        let _ = write!(out, r#"<li><a href="/{kind}/{}">"#, component(&e.slug));
        if !matches!(variant, "pills" | "topics") {
            let initial = e
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            let _ = write!(
                out,
                r#"<span class="directory-art" aria-hidden="true">{}"#,
                esc(&initial)
            );
            if let Some(url) = e
                .image
                .as_deref()
                .filter(|s| s.starts_with("https://") && safe_url(s))
            {
                let _ = write!(
                    out,
                    r#"<img src="{}" loading="lazy" alt="" referrerpolicy="no-referrer">"#,
                    esc(url)
                );
            }
            out.push_str("</span>");
        }
        let _ = write!(
            out,
            r#"<span class="directory-name">{}</span>"#,
            esc(&e.name)
        );
        if e.count > 0 {
            let number = e.count.to_string();
            let text = if matches!(variant, "categories" | "logos") {
                let pattern = if e.count == 1 {
                    "{count} pin"
                } else {
                    "{count} pins"
                };
                locale::label(locale::current().unwrap_or("en"), pattern)
                    .replace("{count}", &number)
            } else {
                number.clone()
            };
            let _ = write!(
                out,
                r#"<small data-pin-count="{number}">{}</small>"#,
                esc(&text)
            );
        }
        out.push_str("</a></li>");
    }
    out.push_str("</ul>");
}

#[test]
fn directory_groups_featured_links_and_escapes_text() {
    let items: Vec<_> = (0..37)
        .map(|i| Entry {
            slug: i.to_string(),
            name: "Café <Co>".into(),
            count: 9,
            image: Some("javascript:alert(1)".into()),
            category: i < 15,
        })
        .collect();
    assert_eq!(fold("Café"), "cafe");
    let mut out = String::new();
    directory_list(&mut out, "company", &items, true);
    assert_eq!(out.matches("<li>").count(), 37);
    assert!(
        out.contains("directory-rows")
            && out.contains("&lt;Co&gt;")
            && !out.contains("javascript:")
    );
    out.clear();
    directory_list(&mut out, "tag", &items, true);
    assert_eq!(out.matches("directory-art").count(), 12);
    assert!(out.contains("directory-topics") && out.contains("directory-pills"));
}

async fn directory(
    State(app): State<App>,
    OriginalUri(uri): OriginalUri,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let (kind, title, intro, hint) = if uri.path() == "/companies" {
        (
            "company",
            "All companies",
            "Every company on Chronopin with upcoming launches, releases, earnings and events, by how many pins it has.",
            "Filter by name",
        )
    } else {
        (
            "tag",
            "All tags",
            "Every subject on Chronopin with upcoming release dates, events and deadlines, by how many pins it has.",
            "Find a tag",
        )
    };
    let lang = locale::current().unwrap_or("en");
    let title = locale::label(lang, title);
    let intro = esc(locale::label(lang, intro));
    let hint = esc(locale::label(lang, hint));
    let start = p
        .get("offset")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let filter = p.get("q").map(|v| v.trim()).unwrap_or_default();
    let needle = fold(filter);
    let mut items = entries(&app, kind).await?;
    items.retain(|e| fold(&e.name).contains(&needle));
    if kind == "tag" {
        items.sort_by_key(|e| !e.category);
        if filter.is_empty() && start == 0 {
            category_images(&app, &mut items).await?;
        }
    }
    let mut out = format!(
        r#"<div class="results directory" data-directory="{kind}"><h1>{}</h1><p class="directory-intro">{intro}</p><form class="filter" role="search"><input type="search" name="q" autocomplete="off" value="{}" aria-label="{hint}" placeholder="{hint}"><button>Filter</button></form><div data-directory-results aria-live="polite">"#,
        esc(title),
        esc(filter)
    );
    let shown = items.get(start..).unwrap_or_default();
    directory_list(
        &mut out,
        kind,
        &shown[..shown.len().min(180)],
        filter.is_empty() && start == 0,
    );
    out.push_str("<nav>");
    for (rel, n, label) in [
        ("prev", start.saturating_sub(180), "← Previous"),
        ("next", start.saturating_add(180), "Next →"),
    ] {
        if n != start && n < items.len() {
            out.push_str(&paging(
                rel,
                &format!("?q={}&offset={n}", component(filter)),
                label,
            ));
        }
    }
    out.push_str("</nav></div></div>");
    Ok(doc(title, "", &out))
}
pub(crate) async fn topic_name(app: &App, kind: &str, slug: &str) -> Result<String> {
    entries(app, kind)
        .await?
        .into_iter()
        .find(|e| e.slug == slug)
        .map(|e| e.name)
        .ok_or(MISSING)
}
// Keep the two lists in opposite chronological order. Counts and first-date
// summaries use the same visibility rules as the cards, even on later pages.
pub(super) struct Dates {
    upcoming: Vec<i32>,
    recent: Vec<i32>,
}
impl Dates {
    pub(super) fn preview_ids(self) -> Vec<i32> {
        self.upcoming
            .into_iter()
            .take(40)
            .chain(self.recent.into_iter().take(40))
            .collect()
    }
    pub(super) fn contains(&self, pin: i32) -> bool {
        self.recent.contains(&pin) || self.upcoming.contains(&pin)
    }

    pub(super) async fn load(app: &App, kind: &str, key: &str, viewer: i32) -> Result<Self> {
        let predicate = match kind {
            "company" => r#"p."companyId"=(SELECT id FROM "Company" WHERE name=$1::text::citext)"#,
            "tag" => {
                r#"EXISTS(SELECT FROM "PinTagView" t WHERE t."pinId"=p.id AND t.name=$1::text::citext)"#
            }
            "person" => {
                r#"EXISTS(SELECT FROM "PinPerson" l JOIN "Person" pe ON pe.id=l."personId" WHERE l."pinId"=p.id AND pe.slug=$1::text)"#
            }
            "product" => {
                r#"p.id IN (WITH RECURSIVE branch AS (
                SELECT id,"companyId" FROM "CompanyProduct" WHERE id=$1::text::int
                UNION SELECT c.id,c."companyId" FROM "CompanyProduct" c JOIN branch b ON c."parentId"=b.id AND c."companyId"=b."companyId")
                SELECT l."pinId" FROM "CompanyProductPin" l JOIN branch ON branch.id=l."productId")"#
            }
            _ => return Err(MISSING),
        };
        let sql = format!(
            r#"SELECT p.id,p."utcStartDateTime">=now() AS upcoming
            FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id
            WHERE p."utcDeletedDateTime" IS NULL AND {predicate}
            AND (coalesce(c.score,100)>=coalesce((SELECT CASE WHEN value->>'enabled'='false' THEN 0 ELSE (value->>'threshold')::int END
                FROM "AppSetting" WHERE key='timelineConfidence'),70)
                OR EXISTS(SELECT FROM "PinTagView" t WHERE t."pinId"=p.id AND (t.name='Predicted' OR (p."dateConfidence"='estimated' AND t.name='Prediction Market'))))
            AND ($2::int=0 OR (
                NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,p."userId"),(p."userId",$2)))
                AND NOT EXISTS(SELECT FROM "PinNotInterested" WHERE "userId"=$2 AND "pinId"=p.id)
                AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p."companyId")))
            ORDER BY p."utcStartDateTime",p.id"#
        );
        let db = app.db().await?;
        let mut upcoming = vec![];
        let mut recent = vec![];
        for row in db.query(&sql, &[&key, &viewer]).await.map_err(db_error)? {
            if row.get("upcoming") {
                upcoming.push(row.get(0))
            } else {
                recent.push(row.get(0))
            }
        }
        recent.reverse();
        Ok(Self { upcoming, recent })
    }

    pub(super) async fn page(
        &self,
        app: &App,
        viewer: i32,
        tz: Tz,
        p: &Params,
        path: &str,
        tiles: bool,
    ) -> Result<(Option<Value>, String)> {
        const SIZE: usize = 24;
        let offset = p
            .get("offset")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
            .min(1_000_000);
        let first = self.upcoming.first().or(self.recent.first());
        let sections = [("Upcoming", &self.upcoming), ("Recent", &self.recent)];
        let mut ids = Vec::new();
        if offset > 0 && !tiles {
            ids.extend(first.copied());
        }
        for (_, list) in sections {
            ids.extend(list.iter().skip(offset).take(SIZE).copied());
        }
        let pins = search::cards(app, &ids, viewer, p.get("lang").map(String::as_str)).await?;
        let mut by_id: HashMap<_, _> = pins.into_iter().map(|pin| (id(&pin) as i32, pin)).collect();
        let lead = first.and_then(|key| by_id.get(key)).cloned();
        let mut out = String::new();
        for (heading, list) in sections {
            let mut cards = String::new();
            for key in list.iter().skip(offset).take(SIZE) {
                if let Some(pin) = by_id.remove(key) {
                    if tiles {
                        guides::product_tile(&mut cards, &pin, tz)
                    } else {
                        cards.push_str(&card(&pin, tz, false))
                    }
                }
            }
            if !cards.is_empty() {
                let class = if tiles {
                    "product-tiles"
                } else {
                    "results-grid"
                };
                let _ = write!(
                    out,
                    r#"<section class="topic-section"><h2>{heading}</h2><div class="{class}">{cards}</div></section>"#
                );
            }
        }
        let count = self.upcoming.len().max(self.recent.len());
        if count > SIZE || offset > 0 {
            out.push_str(&dashboard::pager(
                p,
                path,
                offset as i64,
                SIZE as i64,
                count as i64,
            ));
        }
        Ok((lead, out))
    }

    fn summary(&self, pin: Option<&Value>, tz: Tz) -> String {
        let mut out = format!(
            r#"<p class="topic-counts">Upcoming dates: {} · All pins: {}</p>"#,
            self.upcoming.len(),
            self.upcoming.len() + self.recent.len()
        );
        if let Some(pin) = pin
            && let Some(date) = day(pin, tz)
        {
            let label = if self.upcoming.is_empty() {
                "Nothing upcoming yet. Latest"
            } else {
                "Next"
            };
            let _ = write!(
                out,
                r#"<p class="topic-next">{label}: <a href="{}">{}</a>, <time datetime="{date}">{}</time>.</p>"#,
                href(pin),
                esc(field(pin, "title")),
                date.format("%B %-d, %Y")
            );
        }
        out
    }
}

fn topic_intro(kind: &str, name: &str, profile: &Value, summary: &str, calendar: &str) -> String {
    let (directory, label) = match kind {
        "company" => ("companies", "Companies"),
        "tag" => ("tags", "Tags"),
        _ => ("people", "People"),
    };
    let query = component(&format!("{kind}:\"{}\"", name.replace('"', "")));
    let name = esc(name);
    let mut out = format!(
        r#"<nav aria-label="Breadcrumb"><a href="/">Chronopin</a><span aria-hidden="true">/</span><a href="/{directory}">{label}</a><span aria-hidden="true">/</span><span aria-current="page">{name}</span></nav>"#
    );
    let photo = field(
        profile,
        if kind == "person" {
            "photoUrl"
        } else {
            "image"
        },
    );
    let image = if safe_url(photo) {
        format!(
            r#"<img src="{}" alt="" referrerpolicy="no-referrer">"#,
            esc(photo)
        )
    } else {
        String::new()
    };
    if kind == "person" {
        let credit = field(profile, "photoCredit");
        let portrait = if !image.is_empty() && !credit.is_empty() {
            format!("{image}<small>{}</small>", esc(credit))
        } else {
            image
        };
        let _ = write!(
            out,
            r#"<header class="topic-profile"><div>{portrait}</div><div class="topic-intro"><h1>{name}</h1>"#
        );
        let office = profile["office"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| match field(profile, "role") {
                "other" => "Other notable people",
                "vice-president" => "Vice president",
                "arts" => "Arts and letters",
                "science" => "Science and technology",
                "media" => "Media and public life",
                role => role,
            });
        let job = [
            office,
            field(profile, "jurisdiction"),
            field(profile, "party"),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        if !job.is_empty() {
            let _ = write!(out, r#"<p class="topic-job">{}</p>"#, esc(&job));
        }
    } else {
        let _ = write!(
            out,
            r#"<header class="topic-intro"><h1>{image}{name}: upcoming dates</h1>{summary}"#
        );
    }
    if let Some(text) = profile["description"].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(out, r#"<p class="topic-description">{}</p>"#, esc(text));
    }
    let search = if kind == "person" {
        format!("All pins mentioning {name}")
    } else {
        format!("All {name} pins in search")
    };
    let _ = write!(
        out,
        r#"<div class="topic-links">{calendar}<a href="/search?q={query}">{search}</a>"#
    );
    for (key, label) in [("wikiUrl", "Wikipedia"), ("websiteUrl", "Website")] {
        let url = field(profile, key);
        if safe_url(url) {
            let _ = write!(
                out,
                r#"<a href="{}" target="_blank" rel="noopener noreferrer">{label}</a>"#,
                esc(url)
            );
        }
    }
    out.push_str("</div>");
    if kind == "person" {
        out.push_str("</div>");
        person::facts(&mut out, profile);
    }
    out.push_str("</header>");
    out
}

async fn topic(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(slug): Path<String>,
    Query(p): Query<Params>,
) -> Result<Response> {
    let kind = uri.path().split('/').nth(1).ok_or(MISSING)?;
    let canonical = crate::traders::canonical(&slug);
    if kind == "person" && canonical != slug {
        // A fragment-free Location lets the browser carry #premium-trades
        // (or any other original section) across the profile rename.
        let mut target = format!("/person/{canonical}");
        if let Some(query) = uri.query() {
            target.push('?');
            target.push_str(query);
        }
        return Ok(Redirect::permanent(&target).into_response());
    }
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let tz = zone(&headers);
    if kind == "person" {
        return Ok(person::page(&app, viewer, tz, &slug, &p, uri.path())
            .await?
            .into_response());
    }
    let name = super::topic_name(&app, kind, &slug).await?;
    let profile = if kind == "company" {
        let db = app.db().await?;
        db.query_opt(r#"SELECT row_to_json(x) FROM (SELECT "logoUrl" AS image,description,"wikiUrl","websiteUrl" FROM "Company" WHERE name=$1::text::citext AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"="Company".id))x"#,&[&name,&viewer])
            .await.map_err(db_error)?.map(|row|row.get(0)).unwrap_or_default()
    } else {
        Value::Null
    };
    let dates = Dates::load(&app, kind, &name, viewer).await?;
    let (lead, sections) = dates.page(&app, viewer, tz, &p, uri.path(), false).await?;
    let summary = dates.summary(lead.as_ref(), tz);
    let mut out = String::from(r#"<div class="results topic-page">"#);
    out.push_str(&topic_intro(
        kind,
        &name,
        &profile,
        &summary,
        &calendar::menu(&app.origin, uri.path()),
    ));
    out.push_str(&sections);
    if kind == "company" && !profile.is_null() {
        let links = guides::product_links(&app, &name).await?;
        if !links.is_empty() {
            let _ = write!(
                out,
                r#"<nav class="topic-links" aria-label="Company and products">{links}</nav>"#
            );
        }
    }
    out.push_str("</div>");
    let title = format!("{name}: upcoming dates");
    Ok(doc(&title, "", &out).into_response())
}

#[test]
fn topic_intro_preserves_dates_and_safe_links() {
    let dates = Dates {
        upcoming: vec![],
        recent: vec![12],
    };
    let pin = json!({"id":12,"title":"Launch <A>","utcStartDateTime":"2026-01-01T02:00:00Z"});
    let summary = dates.summary(Some(&pin), chrono_tz::America::New_York);
    let html = topic_intro(
        "company",
        "A & B",
        &json!({"image":"javascript:unsafe","websiteUrl":"https://example.org/"}),
        &summary,
        "Calendar",
    );
    assert!(
        html.contains("A &amp; B: upcoming dates")
            && html.contains("Upcoming dates: 0 · All pins: 1")
    );
    assert!(
        html.contains("Latest:")
            && html.contains("Launch &lt;A&gt;")
            && html.contains("December 31, 2025")
    );
    assert!(
        html.contains("company%3A%22A%20%26%20B%22")
            && html.contains("Website")
            && !html.contains("javascript:")
    );
    let person = topic_intro(
        "person",
        "Sample",
        &json!({"office":"Governor","party":"Independent"}),
        "",
        "Calendar",
    );
    assert!(
        person.contains("/people")
            && person.contains("Governor · Independent")
            && !person.contains("upcoming dates")
    );
}
async fn history(
    State(app): State<App>,
    headers: HeaderMap,
    Path(day): Path<String>,
) -> Result<Html<String>> {
    let date: NaiveDate = format!("2024-{day}").parse().map_err(|_| MISSING)?;
    let tz = zone(&headers);
    let label = date.format("%B %-d");
    let title = format!("On this day, {label}");
    let prev = date.pred_opt().ok_or(MISSING)?;
    let next = date.succ_opt().ok_or(MISSING)?;
    let mut out = format!(
        r#"<div class="results history">
        <nav aria-label="Breadcrumb"><a href="/">Chronopin</a><span aria-hidden="true">/</span><a href="/on-this-day">On this day</a><span aria-hidden="true">/</span><span aria-current="page">{label}</span></nav>
        <div class="history-intro"><h1>{title}</h1>"#,
    );
    let db = app.db().await?;
    let rows = db.query(
        r#"WITH dates AS (
            SELECT id, "utcStartDateTime", extract(year FROM "utcStartDateTime" AT TIME ZONE 'UTC')::integer AS yr
            FROM "Pin" WHERE "utcDeletedDateTime" IS NULL
            AND to_char("utcStartDateTime" AT TIME ZONE 'UTC','MM-DD')=$1
            AND "utcStartDateTime"<date_trunc('year',now())
        ), ranked AS (
            SELECT *, row_number() OVER (PARTITION BY yr ORDER BY id) AS n,
                count(*) OVER () AS total, min(yr) OVER () AS first_year
            FROM dates
        )
        SELECT id,total,first_year FROM ranked WHERE n<=4 ORDER BY "utcStartDateTime" DESC,id LIMIT 60"#,
        &[&day],
    ).await.map_err(db_error)?;
    drop(db);
    if let Some(row) = rows.first() {
        let count: i64 = row.get("total");
        let year: i32 = row.get("first_year");
        let noun = if count == 1 { "pin" } else { "pins" };
        let _ = write!(
            out,
            "<p>Chronopin has {count} {noun} for {label} going back to {year}.</p>"
        );
    } else {
        let _ = write!(
            out,
            "<p>No pins from earlier years fall on {label} yet.</p>"
        );
    }
    let _ = write!(
        out,
        r#"<p><a href="/on-this-day/{}">← {}</a><a href="/on-this-day/{}">{} →</a></p></div>"#,
        prev.format("%m-%d"),
        prev.format("%B %-d"),
        next.format("%m-%d"),
        next.format("%B %-d")
    );
    let ids = rows.into_iter().map(|row| row.get(0)).collect::<Vec<_>>();
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let pins = search::cards(&app, &ids, viewer, None).await?;
    let year = |pin: &Value| {
        field(pin, "utcStartDateTime")
            .get(..4)
            .and_then(|year| year.parse::<i32>().ok())
    };
    for group in pins.chunk_by(|a, b| year(a) == year(b)) {
        if let Some(year) = year(&group[0]) {
            let _ = write!(out, r#"<h2 id="y{year}">{year}</h2>"#);
        }
        out.push_str(r#"<div class="results-grid">"#);
        for pin in group {
            out.push_str(&card(pin, tz, false));
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
    Ok(doc(&title, "", &out))
}
fn map_filters(p: &Params, now: DateTime<Utc>, viewer: i32) -> String {
    let show = p.get("show").map(String::as_str).unwrap_or("");
    let market = show == "market" || p.contains_key("listing") || p.contains_key("listings");
    let layer = match (market, show) {
        (true, _) => "market",
        (_, "restaurants") => "restaurants",
        _ => "",
    };
    // Bookmarks can supply exact dates instead of a relative slider window.
    let mut spans = Params::new();
    let mut date = |name: &str, side: &str| {
        if let Some(raw) = p.get(name) {
            let day = raw
                .get(..10)
                .and_then(|s| s.parse::<NaiveDate>().ok())
                .map(|v| v.to_string())
                .unwrap_or_default();
            return (day, String::from("data-absolute"));
        }
        let default = if p.contains_key("pin") { "all" } else { "1y" };
        let value = p
            .get(side)
            .map(String::as_str)
            .filter(|raw| !raw.is_empty())
            .unwrap_or(default);
        let relative = if value == "all" { "" } else { value };
        let Ok(bound) = search::event_bound(relative, now, side == "future") else {
            return (String::new(), String::new());
        };
        spans.insert(side.to_owned(), relative.to_owned());
        match bound {
            Some(t) => (
                t.date_naive().to_string(),
                format!(r#"data-boundary="{}""#, t.to_rfc3339()),
            ),
            None => (String::new(), String::new()),
        }
    };
    let (from, start) = date("from", "past");
    let (to, end) = date("to", "future");
    let windows = search::event_controls(&spans, true);
    let q = esc(p.get("q").map(String::as_str).unwrap_or(""));
    let watch = if viewer == 0 {
        ""
    } else if p.get("f").is_some_and(|s| s == "watch") {
        r#"<input type="hidden" name="f" value="watch">"#
    } else {
        r#"<input type="hidden" name="f" value="watch" disabled>"#
    };
    let media = image_url(&json!({"thumbName":"listing/"})).unwrap_or_default();
    let lang = locale::current().unwrap_or("en");
    let span = p.get("created_within").map(String::as_str).unwrap_or("");
    let status = if span.is_empty() {
        locale::label(lang, "All")
    } else {
        span
    };
    let form = format!(
        r#"<form id="map-filter" action="/map" data-map-filters>
<label class="panel-range">Refreshed within <select name="created_within">{}</select></label>
<div data-map-span hidden>{windows}</div>
<input type="hidden" name="show" value="{layer}">
<input type="hidden" name="q" value="{q}">
<input type="hidden" name="from" value="{from}" {start}>
<input type="hidden" name="to" value="{to}" {end}>{watch}
</form>"#,
        refresh_options(span),
    );
    let controls = timeline_panels(&esc(status), &form, !span.is_empty() || !q.is_empty());
    let pin = panel_icon(
        "M12 21s-7-6.2-7-11a7 7 0 1 1 14 0c0 4.8-7 11-7 11zM9.5 10a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0",
    );
    let cart = panel_icon(
        "M3 4h2l2.5 11h10L20 7H6.2M7.7 19a1.3 1.3 0 1 0 2.6 0 1.3 1.3 0 1 0-2.6 0M15.7 19a1.3 1.3 0 1 0 2.6 0 1.3 1.3 0 1 0-2.6 0",
    );
    let mut layers = String::new();
    let mut scope = p.clone();
    scope.retain(|k, _| {
        matches!(
            k.as_str(),
            "q" | "from" | "to" | "past" | "future" | "f" | "created_within" | "lang"
        )
    });
    for (value, label, icon) in [
        ("", "Pins", &pin),
        ("market", "Marketplace", &cart),
        ("restaurants", "Restaurants", &pin),
    ] {
        let mut scope = scope.clone();
        scope.insert("show".into(), value.into());
        if value == "restaurants" && layer != value {
            scope.remove("from");
            scope.remove("to");
            scope.insert("past".into(), "all".into());
            scope.insert("future".into(), "all".into());
        }
        let selected = if value == layer {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            layers,
            r#"<a href="/map?{}"{selected}>{icon}{}</a>"#,
            esc(&query(&scope)),
            esc(locale::label(lang, label))
        );
    }

    // No script or failed map library: keep the requested pin scope in a
    // normal paginated HTML listing, with accessible links to the full pins.
    let mut fallback = p.clone();
    fallback.insert("view".into(), "list".into());
    fallback.remove("past");
    fallback.remove("future");
    fallback.insert("from".into(), from);
    fallback.insert("to".into(), to);
    if market {
        fallback.insert("show".into(), "market".into());
    }
    let list_url = format!("/map?{}", query(&fallback));
    // Preserve the originating detail page on a numbered thread map.
    let back = p
        .get("returnTo")
        .and_then(|url| url.strip_prefix("/pin/"))
        .and_then(|tail| tail.split('/').next())
        .or_else(|| p.get("pin").map(String::as_str))
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|id| *id > 0 && !market)
        .map(|id| format!(r#"<a class="map-return" href="/pin/{id}">← Back to pin</a>"#))
        .unwrap_or_default();
    let version = asset_version();
    let list_icon = panel_icon("M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01");
    format!(
        r#"<h1 class="sr">Map</h1><link rel="stylesheet" href="/assets/leaflet.css"><script src="/assets/leaflet.js" defer></script><script src="/assets/map-tools.js?v={version}" defer></script><script src="/assets/map.js?v={version}" defer></script>
<div class="map-screen" data-fullscreen>
<div id="map" class="pins-map" aria-label="Map of pins" data-media="{}"></div>
{back}<aside class="timeline-side map-side">{controls}</aside>
<nav class="map-layers" aria-label="Map layer">{layers}</nav>
<div data-map-tools></div>
<details class="map-list"><summary>{list_icon}<span class="sr">Show results as a list</span><span id="map-status" role="status">Loading pins…</span></summary>
<ol></ol><button type="button" hidden>Load more</button></details>
<a class="map-fallback" href="{}">Show results as a list</a>
</div>"#,
        esc(&media),
        esc(&list_url)
    )
}

async fn map_page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let listing = match p
        .get("listing")
        .and_then(|x| x.parse::<i32>().ok())
        .filter(|n| *n > 0)
    {
        Some(n) => crate::cards::listing(&app, n).await?,
        None => None,
    };
    seo::MAP_LISTING
        .scope(listing, map_view(app, headers, p))
        .await
}
async fn map_view(app: App, headers: HeaderMap, mut p: Params) -> Result<Response> {
    search::posted_span(&mut p);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer == 0 && p.get("f").is_some_and(|s| s == "watch") {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let tz = zone(&headers);
    if p.get("view").is_some_and(|v| v == "list") {
        if p.get("show").is_some_and(|v| v == "market") {
            if let Some(pin) = p.remove("listings") {
                p.insert("pin".into(), pin);
            }
            let selected = p.get("listing").and_then(|s| s.parse::<i64>().ok());
            let text = p.get("q").map(String::as_str).unwrap_or("");
            let needle = if text.contains(':') {
                String::new()
            } else {
                text.to_lowercase()
            };
            let rows = crate::listings::read(&app, viewer, "map", 0, p.clone()).await?;
            let mut body = String::from(r#"<section class="prose"><h1>Marketplace</h1><ol>"#);
            let mut shown = 0;
            for row in rows {
                let title = field(&row, "title");
                let place = field(&row["location"], "name");
                let desc = field(&row, "description");
                if selected.is_some_and(|n| n != id(&row))
                    || ![title, place, desc, field(&row, "kind")]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&needle))
                {
                    continue;
                }
                let _ = write!(
                    body,
                    r#"<li><strong>{}</strong> · {}<p>{}</p>"#,
                    esc(title),
                    esc(place),
                    esc(desc)
                );
                if let Some(n) = row["pinId"].as_i64() {
                    let _ = write!(body, r#"<a href="/pin/{n}">View pin</a>"#);
                }
                body.push_str("</li>");
                shown += 1;
            }
            body.push_str("</ol>");
            if shown == 0 {
                body.push_str("<p>No matching results.</p>");
            }
            body.push_str("</section>");
            return Ok(doc("Marketplace", text, &body).into_response());
        }
        let mut terms = p.remove("q").unwrap_or_default();
        if let Some(id) = p.remove("pin").and_then(|s| s.parse::<u32>().ok()) {
            terms = format!("pin:{id}");
        }
        for (key, op) in [("from", ">="), ("to", "<=")] {
            if let Some(date) = p.remove(key).and_then(|s| s.parse::<NaiveDate>().ok()) {
                let _ = write!(terms, " date:{op}{date}");
            }
        }
        p.insert("q".into(), terms.trim().into());
        let extra = if p.get("show").is_some_and(|v| v == "restaurants") {
            r#"p.location IS NOT NULL AND EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name IN ('Restaurant','Restaurants','Restaurant Opening'))"#
        } else {
            "p.location IS NOT NULL"
        };
        return Ok(search::listing(&app, &p, tz, viewer, "Map", "/map", extra)
            .await?
            .into_response());
    }
    let html = map_filters(&p, Utc::now(), viewer);
    Ok(doc("Map", p.get("q").map(String::as_str).unwrap_or(""), &html).into_response())
}
#[cfg(test)]
mod map_tests {
    use super::*;
    #[test]
    fn map_links_preserve_scope() {
        let today = "2028-02-29T11:30:00Z".parse::<DateTime<Utc>>().unwrap();
        let form = map_filters(
            &Params::from([
                ("listing".into(), "123".into()),
                ("q".into(), "\"><script>".into()),
            ]),
            today,
            0,
        );
        assert!(form.contains(r#"type="hidden" name="show" value="market""#));
        assert!(!form.contains("\"><script>"));
        assert!(!form.contains("name=\"f\""));
        let form = map_filters(
            &Params::from([
                ("future".into(), "all".into()),
                ("f".into(), "watch".into()),
            ]),
            today,
            123,
        );
        assert!(form.contains("name=\"from\" value=\"2027-03-01\""));
        assert!(form.contains(r#"data-event-span"#));
        assert!(form.contains(r#"value="1y" selected"#));
        let exact = map_filters(
            &Params::from([
                ("past".into(), "12h".into()),
                ("future".into(), "3d".into()),
            ]),
            today,
            0,
        );
        assert!(exact.contains("data-boundary=\"2028-02-28T23:30:00+00:00\""));
        assert!(exact.contains("data-boundary=\"2028-03-03T11:30:00+00:00\""));
        let manual = map_filters(
            &Params::from([("from".into(), "2026-01-10".into())]),
            today,
            0,
        );
        assert!(manual.contains(r#"name="from" value="2026-01-10" data-absolute"#));
        assert!(form.contains("name=\"to\" value=\"\""));
        assert!(form.contains(r#"type="hidden" name="f" value="watch">"#));
        assert!(form.contains("data-map-filters"));
        assert!(!form.contains("panel-options"));
        let filter = form
            .split_once(r#"<form id="map-filter""#)
            .unwrap()
            .1
            .split_once("</form>")
            .unwrap()
            .0;
        assert!(!filter.contains(r#"type="date""#));
        assert!(!filter.contains(r#"type="search""#));
        assert!(!filter.contains(r#"<select name="show""#));
        assert!(filter.contains(r#"type="hidden" name="q""#));
        assert!(form.contains("class=\"map-layers\""));
        assert!(form.contains("view=list"));
    }
}
