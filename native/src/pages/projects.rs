use super::*;
use chrono::Datelike;

// Keep the dated bars and the count of undated builds in the same
// viewer, time and country scope. A default one-day span has no known end.
const BUILDS: &str = r#"WITH spans AS (
    SELECT p.id,p.title,p."utcStartDateTime",p."utcEndDateTime",p.price,p."priceCurrency",
      pp.city,pp.country,bt.name::text AS status,
      COALESCE(p."utcEndDateTime" - p."utcStartDateTime" > interval '1 day',false) AS dated
    FROM "Pin" p
    JOIN "PinTag" bt ON bt."pinId" = p.id AND bt.name IN ('Proposed', 'In Progress', 'Completed')
    JOIN "PinAddressPlace" pp ON pp."pinId" = p.id
    WHERE p."utcDeletedDateTime" IS NULL
      AND p."utcStartDateTime" < make_timestamptz($2::int + 20, 1, 1, 0, 0, 0, 'UTC')
      AND COALESCE(p."utcEndDateTime",p."utcStartDateTime") >= make_timestamptz($2::int, 1, 1, 0, 0, 0, 'UTC')
      AND ($3::text IS NULL OR pp.country = $3)
      AND ($1::int=0 OR (NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,p."userId"),(p."userId",$1)))
        AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=p."companyId")))
    )
    SELECT p.id, p.title, p."utcStartDateTime" AS start, p."utcEndDateTime" AS "end", p.status,
            p.price::float8 AS price, p."priceCurrency", p.city, p.country,
            (SELECT count(*) FROM spans WHERE NOT dated AND status IN ('Proposed','In Progress')) AS undated,
            CASE WHEN EXISTS (SELECT 1 FROM "PinDatacenter" d WHERE d."pinId" = p.id) OR fp.sector ~* 'data cent' THEN 'datacenter'
                 WHEN EXISTS (SELECT 1 FROM "PinPower" w WHERE w."pinId" = p.id) OR p.title ~* '((^|[^a-z])wind([^a-z]|$)|offshore wind|wind farm|solar|battery storage|nuclear|reactor)' OR EXISTS (SELECT 1 FROM "PinTag" c WHERE c."pinId" = p.id AND c.name IN ('Solar', 'BESS', 'EnergyStorage')) THEN 'power'
                 WHEN fp.sector ~* '(^|[^a-z])(rail|road|roads|transit|aviation|ports?|transport|highway|airport|subway|tunnel)([^a-z]|$)' OR EXISTS (SELECT 1 FROM "PinTag" c WHERE c."pinId" = p.id AND c.name IN ('Transport', 'Marine')) THEN 'transport'
                 WHEN fp.sector ~* '(residential|housing|apartment)' OR p.title ~* '(apartment|housing|homes|residen|affordable|senior living)' OR EXISTS (SELECT 1 FROM "PinTag" c WHERE c."pinId" = p.id AND c.name = 'Property') THEN 'housing'
                 WHEN fp.sector ~* '(manufactur|semiconductor|fab|factory|assembly)' OR EXISTS (SELECT 1 FROM "PinTag" c WHERE c."pinId" = p.id AND c.name IN ('Semiconductors', 'Manufacturing')) THEN 'factory'
                 WHEN fp.sector IS NOT NULL OR EXISTS (SELECT 1 FROM "PinTag" c WHERE c."pinId" = p.id AND c.name = 'Architecture') THEN 'buildings'
                 ELSE 'other' END AS sector,
            (SELECT c.name::text FROM "PinTag" c WHERE c."pinId" = p.id AND c.kind = 'category'
               AND c.name NOT IN ('Infrastructure', 'Architecture', 'Business', 'Labour', 'Policy', 'Climate') ORDER BY c.name LIMIT 1) AS category,
            (SELECT w.megawatts::float8 FROM "PinPower" w WHERE w."pinId" = p.id) AS megawatts,
            (SELECT w.kind FROM "PinPower" w WHERE w."pinId" = p.id) AS "powerKind", count(*) OVER () AS total
     FROM spans p
     LEFT JOIN LATERAL (SELECT f.profile->>'sector' AS sector FROM "PinFactory" f WHERE f."pinId" = p.id) fp ON true
     WHERE p.dated
     ORDER BY p."utcStartDateTime", p.id LIMIT 150"#;
const DAMS: &str = include_str!("../api/dams.sql");

async fn rows(
    app: &App,
    viewer: i32,
    year: Option<i32>,
    country: Option<&str>,
) -> Result<Vec<Value>> {
    let select = if year.is_some() { BUILDS } else { DAMS };
    let sql = format!(
        r#"SELECT row_to_json(r) FROM (
    SELECT b.*, (SELECT m."thumbName" FROM "PinMedium" x JOIN "Medium" m ON m.id=x."mediumId"
    WHERE x."pinId"=b.id AND x."utcDeletedDateTime" IS NULL AND m."thumbName" IS NOT NULL
    ORDER BY x.weight DESC,m.id LIMIT 1) AS "thumbName"
    FROM ({select}) b JOIN "Pin" p ON p.id=b.id
    WHERE $1::int=0 OR (
      NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,p."userId"),(p."userId",$1)))
      AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=p."companyId"))
    ORDER BY p."utcStartDateTime",b.id) r"#
    );
    let db = app.db().await?;
    let data = if let Some(y) = year {
        db.query(&sql, &[&viewer, &y, &country]).await
    } else {
        db.query(&sql, &[&viewer]).await
    }
    .map_err(crate::db_error)?;
    let mut pins = data
        .iter()
        .map(|r| r.get::<_, Value>(0))
        .collect::<Vec<_>>();
    let ids = pins.iter().map(|p| id(p) as i32).collect::<Vec<_>>();
    timeline::translate(&db, &mut pins, &ids, locale::current()).await?;
    Ok(pins)
}
fn filtered(p: &Params) -> bool {
    [
        "q",
        "f",
        "sort",
        "offset",
        "created_within",
        "created_since",
        "predicted",
    ]
    .iter()
    .any(|k| p.contains_key(*k))
}
fn n(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_default()
}
fn short(v: f64, unit: &str) -> String {
    if v <= 0. {
        return "–".into();
    }
    let (scale, suffix) = if v >= 1e9 {
        (1e9, "B")
    } else if v >= 1e6 {
        (1e6, "M")
    } else if v >= 1e3 {
        (1e3, "K")
    } else {
        (1., "")
    };
    let num = format!("{:.2}", v / scale);
    let num = num.trim_end_matches('0').trim_end_matches('.');
    if unit == "$" {
        format!("${num}{suffix}")
    } else {
        format!("{num}{suffix}{unit}")
    }
}
fn thumb(p: &Value) -> String {
    image_url(p)
        .map(|src| format!(r#"<img loading="lazy" alt="" src="{}">"#, esc(&src)))
        .unwrap_or_else(|| r#"<img alt="" src="/assets/logo.svg" class="project-fallback">"#.into())
}
fn cost(p: &Value) -> f64 {
    if p["priceCurrency"] == "USD" {
        n(p, "price")
    } else {
        0.
    }
}
fn storage(p: &Value) -> f64 {
    n(p, "storageAcreFt") + n(p, "addedStorageAcreFt")
}

pub(super) async fn construction(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if filtered(&p) {
        return search::listing(&app,&p,zone(&headers),viewer,"Construction","/construction",r#"EXISTS(SELECT FROM "PinProject" x WHERE x."pinId"=p.id) OR EXISTS(SELECT FROM "PinTag" x WHERE x."pinId"=p.id AND x.name='Construction')"#).await;
    }
    let now = Utc::now();
    let year = p
        .get("year")
        .and_then(|s| s.parse().ok())
        .filter(|y| (1900..=now.year() + 50).contains(y))
        .unwrap_or(now.year());
    let all = p.get("country").is_some_and(|s| s == "all");
    let pins = rows(
        &app,
        viewer,
        Some(year - 5),
        (!all).then_some("United States"),
    )
    .await?;
    Ok(doc(
        "Construction timeline",
        "",
        &chart(&pins, year, now, all),
    ))
}
pub(super) async fn dams(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if filtered(&p) {
        return search::listing(
            &app,
            &p,
            zone(&headers),
            viewer,
            "Dams",
            "/dams",
            r#"EXISTS(SELECT FROM "PinDam" x WHERE x."pinId"=p.id)"#,
        )
        .await;
    }
    let pins = rows(&app, viewer, None, None).await?;
    Ok(doc("US dam construction", "", &dam_page(&pins)))
}
fn chart(pins: &[Value], year: i32, now: DateTime<Utc>, all: bool) -> String {
    let range = format!("{year}–{}", year + 9);
    let place = if all { "Worldwide" } else { "USA" };
    let mut out = format!(
        r#"<section class="projects builds"><h1>{place} construction in {range}</h1><p>Explore construction projects from groundbreaking to completion, using the dates and sources on each pin.</p>
    <nav class="project-pills"><a href="/construction?year={year}" aria-current="{}">USA</a><a href="/construction?year={year}&amp;country=all" aria-current="{all}">Worldwide</a></nav>"#,
        !all
    );
    if pins.is_empty() {
        return format!(
            r#"{out}<p class="project-empty">No dated builds are under way in {range}.</p></section>"#
        );
    }
    let start = |y| {
        NaiveDate::from_ymd_opt(y, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    };
    let from = start(year - 5);
    let span = (start(year + 15) - from) as f64;
    let pct = |t: i64| ((t - from) as f64 * 100. / span).clamp(0., 100.);
    let today = pct(now.timestamp());
    let power = |pin: &Value| {
        if matches!(field(pin, "powerKind"), "generation" | "storage") {
            n(pin, "megawatts")
        } else {
            0.
        }
    };
    let finishing = |pin: &Value| {
        pin["status"] != "Completed" && field(pin, "end").starts_with(&now.year().to_string())
    };
    out.push_str(r#"<div class="project-stats" aria-live="polite">"#);
    for (label, value) in [
        ("Builds".into(), pins.len().to_string()),
        (
            "Published cost (USD)".into(),
            short(pins.iter().map(cost).sum(), "$"),
        ),
        (
            "Power and storage".into(),
            short(pins.iter().map(power).sum(), " MW"),
        ),
        (
            format!("Finishing in {}", now.year()),
            pins.iter().filter(|p| finishing(p)).count().to_string(),
        ),
    ] {
        let _ = write!(out, "<div><strong>{value}</strong>{label}</div>");
    }
    out.push_str(r#"</div><div class="project-controls" hidden><div class="project-pills">"#);
    for (key, label) in [
        ("", "All sectors"),
        ("power", "Power"),
        ("datacenter", "Data centres"),
        ("factory", "Factories"),
        ("transport", "Transport"),
        ("housing", "Housing"),
        ("buildings", "Buildings"),
        ("other", "Other"),
    ] {
        if key == "other" {
            let mut categories = BTreeMap::new();
            for pin in pins.iter().filter(|pin| pin["sector"] == "other") {
                if let Some(name) = pin["category"].as_str().filter(|s| !s.is_empty()) {
                    *categories.entry(name).or_insert(0usize) += 1;
                }
            }
            let mut groups = categories.into_iter().collect::<Vec<_>>();
            groups.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            for (name, _) in groups {
                let name = esc(name);
                let _ = write!(
                    out,
                    r#"<button type="button" data-sector="other" data-category="{name}" aria-pressed="false">{name}</button>"#
                );
            }
        }
        let _ = write!(
            out,
            r#"<button type="button" data-sector="{key}" aria-pressed="{}">{label}</button>"#,
            key.is_empty()
        );
    }
    out.push_str(r#"</div><div class="project-pills">"#);
    for status in ["Proposed", "In Progress", "Completed"] {
        let _ = write!(
            out,
            r#"<button type="button" data-status="{status}" aria-pressed="true">{status}</button>"#
        );
    }
    out.push_str(r#"<a href="/map" data-map-projects>Map</a>"#);
    if today > 0. && today < 100. {
        out.push_str(r#"<button type="button" data-project-today>Today</button>"#);
    }
    let _ = write!(
        out,
        r#"<label>Sort by <select><option value="started">Groundbreaking</option><option value="end">Completion</option><option value="cost">Cost</option><option value="size">Size (MW)</option></select></label></div></div>
    <p class="project-empty" hidden>No builds match these filters.</p>
    <div class="build-scroll" tabindex="0" role="region" aria-label="Construction timeline" dir="ltr" style="--today:{today:.4}%"><div class="build-years"><span></span><div>"#
    );
    for y in year - 5..year + 15 {
        let _ = write!(out, "<span>{y}</span>");
    }
    out.push_str("</div></div><ul>");
    for p in pins {
        let (Ok(a), Ok(b)) = (
            field(p, "start").parse::<DateTime<Utc>>(),
            field(p, "end").parse::<DateTime<Utc>>(),
        ) else {
            continue;
        };
        let left = pct(a.timestamp());
        let width = (pct(b.timestamp()) - left).max(0.6).min(100. - left);
        let status = esc(field(p, "status"));
        let name = esc(field(p, "title"));
        let label = format!(
            "{name} · {} → {} ({status})",
            a.date_naive(),
            b.date_naive()
        );
        let link = href(p);
        let mut facts = [field(p, "city"), field(p, "country")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        if n(p, "price") > 0. {
            facts.push_str(" · ");
            facts.push_str(&short(n(p, "price"), if cost(p) > 0. { "$" } else { "" }));
            if cost(p) == 0. {
                let _ = write!(facts, " {}", field(p, "priceCurrency"));
            }
        }
        if n(p, "megawatts") > 0. {
            let _ = write!(facts, " · {} MW", n(p, "megawatts"));
        }
        let _ = write!(
            out,
            r#"<li data-id="{}" data-sector="{}" data-category="{}" data-status="{status}" data-started="{}" data-end="{}" data-cost="{}" data-size="{}" data-power="{}" data-finishing="{}">
        <a href="{link}" title="{label}">{}<span dir="auto">{name}<small>{}</small></span></a><div><a href="{link}" title="{label}" aria-label="{label}" style="left:{left:.4}%;width:{width:.4}%"></a></div></li>"#,
            id(p),
            esc(field(p, "sector")),
            esc(field(p, "category")),
            a.timestamp(),
            b.timestamp(),
            cost(p),
            n(p, "megawatts"),
            power(p),
            u8::from(finishing(p)),
            thumb(p),
            esc(&facts)
        );
    }
    out.push_str("</ul></div>");
    let total = pins[0]["total"].as_u64().unwrap_or(pins.len() as u64);
    if total > pins.len() as u64 {
        let _ = write!(
            out,
            "<small>Showing {} of {total} builds under way</small>",
            pins.len()
        );
    } else {
        let _ = write!(out, "<small>{total} builds under way</small>");
    }
    if let Some(n) = pins[0]["undated"].as_u64().filter(|n| *n > 0) {
        let _ = write!(
            out,
            "<br><small>{n} more projects have no published completion date.</small>"
        );
    }
    out.push_str("</section>");
    out
}

fn dam_page(pins: &[Value]) -> String {
    let mut out = String::from(
        r#"<section class="projects dams" data-dams-page><h1>US dam construction</h1><p>Explore dams being built, raised or made safer across the United States. See where projects are located, what they cost and how much water and power they can provide.</p>"#,
    );
    if pins.is_empty() {
        return format!(
            r#"{out}<p class="project-empty">No dam projects are pinned yet.</p></section>"#
        );
    }
    let data = crate::api::maps::aggregate(pins);
    let totals = &data["totals"];
    let tallest = pins
        .iter()
        .find(|p| p["id"] == totals["tallestId"])
        .map(|p| field(p, "title"))
        .unwrap_or_default();
    out.push_str(r#"<div data-dams-stats><div class="project-stats">"#);
    for (name, value, sub) in [
        (
            "Projects",
            pins.len().to_string(),
            format!("{} states", totals["states"]),
        ),
        (
            "Published cost",
            short(n(totals, "costUsd"), "$"),
            format!("{} priced, USD only", totals["pricedCount"]),
        ),
        (
            "Storage",
            short(storage(totals), " ac-ft"),
            if n(totals, "addedStorageAcreFt") > 0. {
                format!(
                    "{} newly added",
                    short(n(totals, "addedStorageAcreFt"), " ac-ft")
                )
            } else {
                String::new()
            },
        ),
        (
            "Capacity",
            short(n(totals, "capacityMw"), " MW"),
            "Pumped storage / hydro".into(),
        ),
        (
            "Tallest",
            short(n(totals, "tallestFt"), " ft"),
            esc(tallest),
        ),
    ] {
        let _ = write!(out, "<div><b>{name}</b><strong>{value}</strong>{sub}</div>");
    }
    out.push_str("</div>");
    if let Some(by_status) = totals["byStatus"].as_object() {
        for (k, v) in by_status {
            let status = esc(k);
            let _ = write!(out, r#"<span data-status="{status}">{v} {status}</span>"#);
        }
    }
    if let Some(scopes) = totals["byScope"].as_object() {
        let labels = scopes
            .iter()
            .filter_map(|(key, value)| {
                let text = match key.as_str() {
                    "new" => "new dam",
                    "raise" => "dam raise",
                    "safety" => "dam safety retrofit",
                    "outlet" => "outlet or fish passage",
                    "storage" => "pumped storage",
                    _ => return None,
                };
                Some(format!("{value} {text}"))
            })
            .collect::<Vec<_>>();
        let _ = write!(out, " <small>{}</small>", labels.join(" · "));
    }
    out.push_str(r#"<p>Totals include published figures only. Storage combines reservoir capacity and added storage. Costs include USD prices only.</p></div>
    <link rel="stylesheet" href="/assets/leaflet.css"><script defer src="/assets/leaflet.js"></script><script defer src="/assets/map-tools.js"></script>
    <div class="dam-map" hidden><div class="project-pills" role="group" aria-label="Map metric">"#);
    for (metric, label) in [
        ("count", "Projects"),
        ("cost", "Cost (USD)"),
        ("storage", "Storage"),
        ("mw", "Capacity (MW)"),
    ] {
        let _ = write!(
            out,
            r#"<button type="button" data-metric="{metric}" aria-pressed="{}">{label}</button>"#,
            metric == "cost"
        );
    }
    out.push_str(r#"</div><div data-dams-map></div><small>Blue circles show state totals. Red dots mark individual dams.</small></div>
    <h2>By state</h2><div class="project-table"><table><thead><tr><th>State</th><th>Projects</th><th>Cost</th><th>Storage</th><th>MW</th></tr></thead><tbody>"#);
    for s in items(&data, "byState") {
        let _ = write!(
            out,
            r#"<tr data-lat="{}" data-lon="{}" data-count="{}" data-cost="{}" data-storage="{}" data-mw="{}"><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            s["lat"],
            s["lon"],
            s["count"],
            s["costUsd"],
            storage(s),
            s["capacityMw"],
            esc(field(s, "state")),
            s["count"],
            short(n(s, "costUsd"), "$"),
            short(storage(s), " ac-ft"),
            n(s, "capacityMw")
        );
    }
    out.push_str(r#"</tbody></table></div><h2>Projects</h2><ul class="dam-projects">"#);
    for p in pins {
        let status = esc(field(p, "status"));
        let _ = write!(
            out,
            r#"<li data-lat="{}" data-lon="{}"><a href="{}">{}<div><strong>{}</strong><small><span data-status="{status}">{status}</span> {} {}</small></div></a></li>"#,
            p["lat"],
            p["lon"],
            href(p),
            thumb(p),
            esc(field(p, "title")),
            esc(field(p, "state")),
            short(cost(p), "$")
        );
    }
    out.push_str("</ul></section>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn construction_keeps_native_links_and_power_classification() {
        let now = "2030-06-01T00:00:00Z".parse().unwrap();
        let mut p = json!({"id":7,"title":"<Factory>","sector":"factory","status":"In Progress","total":1,
            "start":"2028-12-03T15:00:00Z","end":"2030-09-01T12:00:00Z","powerKind":"usage","megawatts":300});
        let chart1 = chart(std::slice::from_ref(&p), 2030, now, true);
        assert!(chart1.contains("Worldwide construction in 2030–2039"));
        assert!(chart1.contains("/pin/7/factory") && !chart1.contains("<Factory>"));
        assert!(chart1.contains(r#"data-power="0" data-finishing="1""#));
        p["powerKind"] = json!("storage");
        let chart2 = chart(&[p], 2030, now, false);
        assert!(chart2.contains(r#"data-power="300""#));
        assert!(chart2.contains("USA construction"));
        assert!(chart(&[], 2030, now, true).contains("No dated builds"));
    }
    #[test]
    fn dams_use_only_published_usd_prices_and_keep_a_link_without_coordinates() {
        let html = dam_page(&[
            json!({"id":7,"title":"First","state":"CA","lat":35,"lon":-121,"priceCurrency":"USD","price":2300000,"storageAcreFt":230,"addedStorageAcreFt":10}),
            json!({"id":9,"title":"Other","priceCurrency":"EUR","price":45,"lat":null,"lon":null}),
        ]);
        assert!(html.contains(r#"data-storage="240""#));
        assert!(html.contains("1 priced, USD only"));
        assert!(html.contains("/pin/9/other"));
        assert!(dam_page(&[]).contains("No dam projects"));
    }
}
