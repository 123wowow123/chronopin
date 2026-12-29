use super::*;
use crate::db_error;

pub(super) fn routes() -> Router<App> {
    let mut routes = Router::new()
        .route("/map", get(map_page))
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
        .route("/people", get(directory))
        .route("/person", get(|| async { Redirect::temporary("/people") }))
        .route("/person/{slug}", get(topic))
        .route("/company/{slug}", get(topic))
        .route("/tag/{slug}", get(topic))
        .route("/forecasts", get(directory))
        .route("/forecasts/{slug}", get(forecast))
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
            r#"<p>Questions, press enquiries, partnerships or a problem with your account: email us and we usually reply within two working days.</p><dl><dt>Email</dt><dd><a href="mailto:contact@chronopin.com">contact@chronopin.com</a></dd><dt>Based in</dt><dd>California, United States</dd></dl>"#,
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
                    &format!(r#"<section class="prose"><h1>{title}</h1>{content}</section>"#),
                )
            }),
        );
    }
    for (path, title, condition) in [
        (
            "/cars",
            "Cars",
            r#"EXISTS(SELECT 1 FROM "PinCarPerf" x WHERE x."pinId"=p.id) OR EXISTS(SELECT 1 FROM "PinGasCarPerf" x WHERE x."pinId"=p.id)"#,
        ),
        (
            "/dams",
            "Dams",
            r#"EXISTS(SELECT 1 FROM "PinDam" x WHERE x."pinId"=p.id)"#,
        ),
        (
            "/products",
            "Products",
            r#"EXISTS(SELECT 1 FROM "ProductBlurb" x WHERE x."pinId"=p.id)"#,
        ),
        (
            "/construction",
            "Construction",
            r#"EXISTS(SELECT 1 FROM "PinProject" x WHERE x."pinId"=p.id) OR EXISTS(SELECT 1 FROM "PinTag" x WHERE x."pinId"=p.id AND x.name='Construction')"#,
        ),
        (
            "/predictions",
            "Predictions",
            r#"EXISTS(SELECT 1 FROM "PinTag" x WHERE x."pinId"=p.id AND x.name IN ('Predicted','Prediction Market'))"#,
        ),
        (
            "/music",
            "Music",
            r#"EXISTS(SELECT 1 FROM "PinTag" x WHERE x."pinId"=p.id AND x.name IN ('Music','Concert'))"#,
        ),
        (
            "/travel",
            "Travel",
            r#"EXISTS(SELECT 1 FROM "PinTag" x WHERE x."pinId"=p.id AND x.name IN ('Travel','Tourism'))"#,
        ),
    ] {
        routes =
            routes.route(
                path,
                get(
                    move |State(app): State<App>,
                          headers: HeaderMap,
                          Query(params): Query<Params>| async move {
                        let viewer = crate::auth::viewer(&app, &headers).await?;
                        search::listing(
                            &app,
                            &params,
                            zone(&headers),
                            viewer,
                            title,
                            path,
                            condition,
                        )
                        .await
                    },
                ),
            );
    }
    routes
}
// Keep only short summaries on the home page. Fetch images for the twelve
// selected pins after ranking so the thumbnail join cannot inflate counts.
pub(super) async fn sidebar(app: &App) -> Result<String> {
    let db = app.pool.get().await.map_err(db_error)?;
    let sql = r#"WITH ranked AS (
      (SELECT p.id, 1 AS group_id, count(*) AS hits FROM "PinView" v JOIN "Pin" p ON p.id=v."pinId"
       WHERE p."utcDeletedDateTime" IS NULL AND v.day >= current_date - 2 GROUP BY p.id ORDER BY hits DESC, p.id DESC LIMIT 6)
      UNION ALL
      (SELECT p.id, 2, 0 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL ORDER BY p."utcCreatedDateTime" DESC LIMIT 6))
      SELECT p.id,p.title::text,r.group_id,
        (SELECT m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
         WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL ORDER BY pm.weight DESC,pm.id LIMIT 1)
      FROM ranked r JOIN "Pin" p ON p.id=r.id ORDER BY r.group_id,r.hits DESC,p."utcCreatedDateTime" DESC"#;
    let rows = db.query(sql, &[]).await.map_err(db_error)?;
    let mut out = String::from(
        r#"<aside><form action="/"><label>Refreshed within <select name="created_within"><option value="">All</option><option value="12h">12 hours</option><option value="1d">24 hours</option><option value="3d">3 days</option><option value="1w">1 week</option><option value="1mo">1 month</option></select></label><button>Apply</button><nav><a href="/tags">Tags</a><a href="/companies">Companies</a><a href="/">Today</a></nav></form>"#,
    );
    for (group, title) in [(1, "Trending"), (2, "New pins")] {
        let mut links = String::new();
        for row in rows.iter().filter(|row| row.get::<_, i32>(2) == group) {
            let title = row.get::<_, &str>(1);
            let _ = write!(links, r#"<a href="{}">"#, pin_path(row.get(0), title));
            if let Some(img) = image_url(&json!({"thumbName":row.get::<_,Option<&str>>(3)})) {
                let _ = write!(
                    links,
                    r#"<img loading="lazy" src="{}" width="44" height="44" alt="">"#,
                    esc(&img)
                );
            }
            let _ = write!(links, "<span>{}</span></a>", esc(title));
        }
        if !links.is_empty() {
            let _ = write!(out, "<section><h2>{title}</h2>{links}</section>");
        }
    }
    out.push_str(r#"<div data-placement="timeline-side"></div></aside>"#);
    Ok(out)
}

struct Entry {
    slug: String,
    name: String,
    count: i32,
}
async fn entries(app: &App, kind: &str) -> Result<Vec<Entry>> {
    let sql = match kind {
        "tag" => {
            r#"SELECT t.name::text,count(*)::int,NULL::text FROM "PinTagView" t JOIN "Pin" p ON p.id=t."pinId" WHERE t.kind<>'reserved' AND p."utcDeletedDateTime" IS NULL GROUP BY t.name ORDER BY 2 DESC,1"#
        }
        "company" => {
            r#"SELECT c.name::text,count(*)::int,NULL::text FROM "Company" c JOIN "Pin" p ON c.id=p."companyId" WHERE p."utcDeletedDateTime" IS NULL GROUP BY c.name ORDER BY 2 DESC,1"#
        }
        "person" => {
            r#"SELECT pe.name::text,count(p.id)::int,pe.slug::text FROM "Person" pe LEFT JOIN "PinPerson" l ON l."personId"=pe.id LEFT JOIN "Pin" p ON p.id=l."pinId" AND p."utcDeletedDateTime" IS NULL GROUP BY pe.id ORDER BY 2 DESC,1"#
        }
        "forecasts" => {
            r#"SELECT industry::text,count(*)::int,NULL::text FROM "IndustryForecast" GROUP BY industry ORDER BY industry"#
        }
        _ => return Err(MISSING),
    };
    let db = app.pool.get().await.map_err(db_error)?;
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
            })
        })
        .collect())
}
async fn directory(
    State(app): State<App>,
    OriginalUri(uri): OriginalUri,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let (kind, title) = match uri.path() {
        "/companies" => ("company", "Companies"),
        "/people" => ("person", "People"),
        "/forecasts" => ("forecasts", "Forecasts"),
        _ => ("tag", "All tags"),
    };
    let start = p
        .get("offset")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let filter = p.get("q").cloned().unwrap_or_default().to_lowercase();
    let mut items = entries(&app, kind).await?;
    items.retain(|e| e.name.to_lowercase().contains(&filter));
    let mut out = format!(
        r#"<div class="results"><h1>{title}</h1><form class="filter"><input type="search" name="q" value="{}" aria-label="Filter {title}"><button>Filter</button></form><div class="tiles">"#,
        esc(&filter)
    );
    for e in items.iter().skip(start).take(180) {
        let count = if e.count == 0 {
            String::new()
        } else {
            e.count.to_string()
        };
        let _ = write!(
            out,
            r#"<a class="tile" href="/{kind}/{}">{} <small>{count}</small></a>"#,
            component(&e.slug),
            esc(&e.name)
        );
    }
    out.push_str("</div><nav>");
    for (rel, n, label) in [
        ("prev", start.saturating_sub(180), "← Previous"),
        ("next", start.saturating_add(180), "Next →"),
    ] {
        if n != start && n < items.len() {
            out.push_str(&paging(
                rel,
                &format!("?q={}&offset={n}", component(&filter)),
                label,
            ));
        }
    }
    out.push_str("</nav></div>");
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
async fn topic(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(slug): Path<String>,
    Query(mut p): Query<Params>,
) -> Result<Html<String>> {
    let kind = uri.path().split('/').nth(1).ok_or(MISSING)?;
    let name = super::topic_name(&app, kind, &slug).await?;
    p.insert("q".into(), format!("{kind}:\"{}\"", name.replace('"', "")));
    let viewer = crate::auth::viewer(&app, &headers).await?;
    search::listing(&app, &p, zone(&headers), viewer, &name, uri.path(), "TRUE").await
}
async fn history(
    State(app): State<App>,
    headers: HeaderMap,
    Path(day): Path<String>,
) -> Result<Html<String>> {
    let date: NaiveDate = format!("2024-{day}").parse().map_err(|_| MISSING)?;
    let tz = zone(&headers);
    let title = format!("On this day, {}", date.format("%B %-d"));
    let mut out = format!(
        r#"<div class="results"><h1>{title}</h1><nav><a href="/on-this-day/{}">← Previous day</a><a href="/on-this-day/{}">Next day →</a></nav>"#,
        date.pred_opt().unwrap().format("%m-%d"),
        date.succ_opt().unwrap().format("%m-%d")
    );
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"SELECT id FROM (SELECT id,"utcStartDateTime",row_number() OVER (PARTITION BY extract(year FROM "utcStartDateTime") ORDER BY id) n FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND to_char("utcStartDateTime" AT TIME ZONE 'UTC','MM-DD')=$1 AND "utcStartDateTime"<date_trunc('year',now())) p WHERE n<=4 ORDER BY "utcStartDateTime" DESC LIMIT 60"#,&[&day]).await.map_err(db_error)?;
    drop(db);
    let ids = rows.into_iter().map(|row| row.get(0)).collect::<Vec<_>>();
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let pins = search::cards(&app, &ids, viewer, None).await?;
    if pins.is_empty() {
        out.push_str("<p>No pins from earlier years fall on this date yet.</p>");
    }
    out.push_str(r#"<div class="results-grid">"#);
    for pin in pins {
        out.push_str(&card(&pin, tz, false))
    }
    out.push_str("</div></div>");
    Ok(doc(&title, "", &out))
}
async fn forecast(State(app): State<App>, Path(slug): Path<String>) -> Result<Html<String>> {
    let industry = entries(&app, "forecasts")
        .await?
        .into_iter()
        .find(|e| e.slug == slug)
        .ok_or(MISSING)?
        .name;
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"SELECT row_to_json(f) FROM (SELECT title, note, prefix, suffix, projection, snapshot, earlier, sources FROM "IndustryForecast" WHERE industry=$1 ORDER BY id) f"#,&[&industry]).await.map_err(db_error)?;
    let mut body = format!(
        r#"<section class="prose"><a href="/forecasts">← Forecasts</a><h1>{} forecasts</h1>"#,
        esc(&industry)
    );
    for row in rows {
        let f: Value = row.get(0);
        let _ = write!(
            body,
            "<h2>{}</h2><p>{}</p>",
            esc(field(&f, "title")),
            esc(field(&f, "note"))
        );
        for line in items(&f, "snapshot")
            .iter()
            .chain(std::iter::once(&f["projection"]))
            .chain(items(&f, "earlier"))
        {
            if items(line, "points").is_empty() {
                continue;
            }
            let _ = write!(
                body,
                "<details><summary>{}</summary><table><tbody>",
                esc(field(line, "label"))
            );
            for point in items(line, "points") {
                if let Some(value) = point["value"].as_f64() {
                    let _ = write!(
                        body,
                        "<tr><th>{}</th><td>{}{}{}</td></tr>",
                        esc(field(point, "x")),
                        esc(field(&f, "prefix")),
                        value,
                        esc(field(&f, "suffix"))
                    );
                }
            }
            body.push_str("</tbody></table></details>");
        }
        for source in items(&f, "sources") {
            if safe_url(field(source, "url")) {
                let _ = write!(
                    body,
                    r#"<p><a href="{}" rel="noreferrer">{}</a></p>"#,
                    esc(field(source, "url")),
                    esc(field(source, "label"))
                );
            }
        }
    }
    body.push_str("</section>");
    Ok(doc(&industry, "", &body))
}

fn map_filters(p: &Params, today: NaiveDate, viewer: i32) -> String {
    let show = p.get("show").map(String::as_str).unwrap_or("");
    let market = show == "market" || p.contains_key("listing") || p.contains_key("listings");
    let choice = |v: bool| if v { " selected" } else { "" };
    let date = |name: &str, scope: &str, default: NaiveDate| {
        if p.contains_key("pin") || p.get(scope).is_some_and(|v| v == "all") {
            return String::new();
        }
        match p.get(name) {
            Some(raw) => raw
                .get(..10)
                .and_then(|s| s.parse::<NaiveDate>().ok())
                .map(|v| v.to_string())
                .unwrap_or_default(),
            None => default.to_string(),
        }
    };
    let from = date("from", "past", today);
    let to = date("to", "future", today + chrono::Duration::days(90));
    let q = esc(p.get("q").map(String::as_str).unwrap_or(""));
    let mut watch = String::new();
    if viewer > 0 {
        let checked = if p.get("f").is_some_and(|s| s == "watch") {
            " checked"
        } else {
            ""
        };
        watch = format!(
            r#"<label><input type="checkbox" name="f" value="watch"{checked}> Watching</label>"#
        );
    }
    let media = image_url(&json!({"thumbName":"listing/"})).unwrap_or_default();
    format!(
        r#"<h1 class="sr">Map</h1><link rel="stylesheet" href="/assets/leaflet.css"><script src="/assets/leaflet.js" defer></script><script src="/assets/map.js" defer></script>
<form id="map-filter" class="filter" action="/map"><select name="show" aria-label="Map layer"><option value="">Pins</option><option value="restaurants"{}>Restaurants</option><option value="market"{}>Marketplace</option></select>
<input type="search" name="q" value="{q}" aria-label="Filter map" placeholder="Search pins"><span id="map-dates"><label>From <input type="date" name="from" value="{from}"></label> <label>To <input type="date" name="to" value="{to}"></label> {watch}</span>
<button>Update</button><a href="/map">Reset</a><span id="map-status" role="status">Loading pins…</span></form>
<div id="map" aria-label="Map of pins" data-media="{}"></div>
<details class="map-list"><summary>Show results as a list</summary><ol></ol><button type="button" hidden>Load more</button></details>"#,
        choice(!market && show == "restaurants"),
        choice(market),
        esc(&media)
    )
}
async fn map_page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer == 0 && p.get("f").is_some_and(|s| s == "watch") {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let today = Utc::now().with_timezone(&zone(&headers)).date_naive();
    let html = map_filters(&p, today, viewer);
    Ok(doc("Map", "", &html).into_response())
}
#[cfg(test)]
mod map_tests {
    use super::*;
    #[test]
    fn map_links_preserve_scope() {
        let today = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
        let form = map_filters(
            &Params::from([
                ("listing".into(), "123".into()),
                ("q".into(), "\"><script>".into()),
            ]),
            today,
            0,
        );
        assert!(form.contains("value=\"market\" selected"));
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
        assert!(form.contains("name=\"from\" value=\"2028-02-29\""));
        assert!(form.contains("name=\"to\" value=\"\""));
        assert!(form.contains("value=\"watch\" checked"));
    }
}
