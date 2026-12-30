// Compose the same public projections as the profile, campaign, disclosure
// and holdings endpoints. Premium positions are intentionally separate.
use super::*;
use crate::api::public::{CYCLES, PACS, RIVALS, TRADES};
use std::sync::LazyLock;

const TRADE_PAGE: i64 = 25;

async fn load(app: &App, slug: &str, viewer: i32, offset: i64) -> Result<Value> {
    let db = app.db().await?;
    let id: i32 = db
        .query_opt(r#"SELECT id FROM "Person" WHERE slug=$1::text"#, &[&slug])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0);
    let base = include_str!("../../bin/jobs/person_profile.sql");
    let sql = format!(
        r#"SELECT jsonb_build_object(
        'id',$1::int,
        'traderSlug',CASE WHEN EXISTS(SELECT FROM "TraderPosition" WHERE "traderSlug"=$5::text) THEN $5::text END,
        'profile',coalesce((SELECT profile FROM "PersonWiki" WHERE "personId"=$1),({base})),
        'watching',EXISTS(SELECT FROM "PersonTradeWatch" WHERE "personId"=$1 AND "userId"=$4::int AND "utcDeletedDateTime" IS NULL),
        'total',(SELECT count(*) FROM "PersonTrade" WHERE "personId"=$1),
        'trades',ARRAY(SELECT to_jsonb(t) FROM ({TRADES}) t),
        'campaigns',ARRAY(SELECT to_jsonb(c) FROM ({CYCLES}) c),
        'rivals',ARRAY(SELECT to_jsonb(r) FROM ({RIVALS}) r),
        'pacs',ARRAY(SELECT to_jsonb(x) FROM ({PACS}) x),
        'committees',ARRAY(SELECT jsonb_build_object('name',name,'title',title,'chamber',chamber,'sourceUrl',"sourceUrl")
             FROM "PersonCommittee" WHERE "personId"=$1 ORDER BY rank,name),
        'district',(SELECT jsonb_build_object('label',label,'vintage',vintage,'sourceUrl',"sourceUrl")
             FROM "PersonDistrict" WHERE "personId"=$1)
    )"#
    );
    let statement = db.prepare_cached(&sql).await.map_err(db_error)?;
    let data = db
        .query_one(&statement, &[&id, &TRADE_PAGE, &offset, &viewer, &slug])
        .await
        .map_err(db_error)?;
    Ok(data.get(0))
}

fn link(raw: &str, label: &str) -> String {
    if !safe_url(raw) {
        return String::new();
    }
    format!(
        r#"<a href="{}" target="_blank" rel="noopener noreferrer">{}</a>"#,
        esc(raw),
        esc(label)
    )
}
fn source(row: &Value) -> String {
    link(field(row, "sourceUrl"), "Source")
}
fn joined(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .filter_map(|k| match &row[*k] {
            Value::String(s) if !s.is_empty() => Some(esc(s)),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) fn facts(out: &mut String, profile: &Value) {
    let mut list = String::new();
    for (key, label, source_key) in [
        ("inOfficeSince", "In office since", ""),
        ("leftOfficeDate", "Left office", ""),
        ("birthDate", "Born", ""),
        ("deathDate", "Died", ""),
        ("educationNote", "Education", "educationSourceUrl"),
        ("religion", "Religion", "religionSourceUrl"),
        ("politics", "Politics", "politicsSourceUrl"),
        ("health", "Health", "healthSourceUrl"),
        ("weightKg", "Weight", "weightSourceUrl"),
    ] {
        let mut value = joined(profile, &[key]);
        if value.is_empty() {
            continue;
        }
        let reference = link(field(profile, source_key), "Source");
        if matches!(key, "religion" | "politics" | "health" | "weightKg") && reference.is_empty() {
            continue;
        }
        if key == "weightKg" {
            value.push_str(" kg");
        }
        if let Some(date) = match key {
            "health" => profile["healthAsOf"].as_str(),
            "weightKg" => profile["weightAsOf"].as_str(),
            _ => None,
        } {
            let _ = write!(value, " · {}", esc(date));
        }
        let _ = write!(
            list,
            "<div><dt>{label}</dt><dd>{value} {reference}</dd></div>"
        );
    }
    if !list.is_empty() {
        let _ = write!(out, "<dl>{list}</dl>");
    }
}

const AXES: [(&str, &str); 8] = [
    ("education", "Education"),
    ("wealth", "Wealth"),
    ("position", "Position"),
    ("standing", "Public standing"),
    ("health", "Health"),
    ("misconduct", "Misconduct"),
    ("social", "Social good"),
    ("economic", "Economic good"),
];
fn radar(phase: &Value) -> String {
    let mut points = Vec::new();
    let mut list = String::new();
    let mut drawing = String::from(
        r#"<svg viewBox="-170 -35 590 320" role="img" aria-label="Life phase scores out of five">"#,
    );
    let point = |i: usize, n: f64| {
        let angle = std::f64::consts::FRAC_PI_4 * i as f64;
        (125. + n * 19. * angle.sin(), 125. - n * 19. * angle.cos())
    };
    for level in 1..=5 {
        let ring = (0..8)
            .map(|i| {
                let (x, y) = point(i, level as f64);
                format!("{x:.1},{y:.1}")
            })
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(drawing, r#"<polygon points="{ring}"/>"#);
    }
    for (i, (axis, label)) in AXES.iter().enumerate() {
        let (x, y) = point(i, 5.);
        let (tx, ty) = point(i, 5.9);
        let n = i + 1;
        let (lx, ly) = point(i, 7.1);
        let anchor = match i {
            0 | 4 => "middle",
            1..=3 => "start",
            _ => "end",
        };
        let _ = write!(
            drawing,
            r#"<path d="M125 125 L{x:.1} {y:.1}"/><circle class="phase-index" cx="{tx:.1}" cy="{ty:.1}" r="9"/><text x="{tx:.1}" y="{ty:.1}">{n:02}</text><text class="phase-label" text-anchor="{anchor}" x="{lx:.1}" y="{ly:.1}">{label}</text>"#
        );
        let entry = &phase["axes"][*axis];
        let _ = write!(list, "<li><span>{label}</span>");
        if let Some(score) = entry["score"].as_f64().filter(|s| (0.0..=5.0).contains(s)) {
            let (x, y) = point(i, score);
            points.push(format!("{x:.1},{y:.1}"));
            let _ = write!(
                drawing,
                r#"<circle cx="{x:.1}" cy="{y:.1}" r="3"><title>{label} {score}/5</title></circle>"#
            );
            let _ = write!(list, "<b>{score}/5</b> {}", source(entry));
            let basis = joined(entry, &["basis", "note", "confidence"]);
            if !basis.is_empty() {
                let _ = write!(list, "<small>{basis}</small>");
            }
        } else {
            list.push_str("<small>No evidence</small>");
        }
        list.push_str("</li>");
    }
    if points.len() >= 3 {
        let _ = write!(
            drawing,
            r#"<polygon class="phase-fill" points="{}"/>"#,
            points.join(" ")
        );
    }
    format!(r#"<div class="phase-chart">{drawing}</svg><ol>{list}</ol></div>"#)
}

fn phases(profile: &Value) -> String {
    let mut out = String::from(
        "<p>Each octagon shows a life phase. The eight axes use documented evidence and a scale from 0 to 5. When evidence is missing, the chart leaves a gap. A higher misconduct score means more documented misconduct. Each axis stands on its own, with no combined score.</p>",
    );
    let rows = items(profile, "phases");
    if rows.is_empty() {
        out.push_str(r#"<details name="life-phase" open><summary>Overview</summary>"#);
        out.push_str(&radar(&Value::Null));
        out.push_str("</details>");
    }
    for (i, row) in rows.iter().enumerate() {
        let label = joined(row, &["label", "startYear", "endYear"]);
        let opened = if i == 0 { " open" } else { "" };
        let _ = write!(
            out,
            r#"<details name="life-phase"{opened}><summary>{label}</summary><p>{}</p>{}</details>"#,
            esc(field(row, "summary")),
            radar(row)
        );
    }
    out
}

fn money(amount: f64, currency: &str) -> String {
    let sign = if amount < 0. { "−" } else { "" };
    let unit = if currency == "USD" || currency.is_empty() {
        "$".into()
    } else {
        format!("{} ", esc(currency))
    };
    let numeric = format!("{:.2}", amount.abs());
    let (whole, decimals) = numeric.split_once('.').unwrap_or((&numeric, "00"));
    let mut result = format!("{sign}{unit}");
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(c);
    }
    if decimals != "00" {
        let _ = write!(result, ".{decimals}");
    }
    result
}
fn amount(row: &Value, key: &str) -> String {
    let currency = field(row, "currency");
    if let Some(value) = row[key].as_f64() {
        return money(value, currency);
    }
    match (
        row[format!("{key}Low")].as_f64(),
        row[format!("{key}High")].as_f64(),
    ) {
        (Some(low), Some(high)) => format!("{} – {}", money(low, currency), money(high, currency)),
        (Some(low), None) => format!("{}+", money(low, currency)),
        (None, Some(high)) => format!("Up to {}", money(high, currency)),
        _ => String::new(),
    }
}

fn earnings(profile: &Value) -> String {
    let mut years = BTreeMap::new();
    for row in items(profile, "earnings") {
        if let Some(year) = row["year"].as_i64() {
            years
                .entry((year, field(row, "currency")))
                .or_insert_with(Vec::new)
                .push(row);
        }
    }
    if years.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        r#"<div class="person-years" tabindex="0" role="region" aria-label="Earnings by year">"#,
    );
    for ((year, currency), lines) in years.iter().rev() {
        let _ = write!(out, "<article><h3>{year}</h3>");
        let bounds = |key: &str| {
            lines
                .iter()
                .map(|r| r["amount"].as_f64().or_else(|| r[key].as_f64()))
                .sum::<Option<f64>>()
        };
        if let (Some(low), Some(high)) = (bounds("amountLow"), bounds("amountHigh")) {
            let mut total = money(low, currency);
            if low != high {
                let _ = write!(total, " – {}", money(high, currency));
            }
            let _ = write!(out, "<strong>{total}</strong><small>Total</small>");
        }
        for row in lines {
            let _ = write!(
                out,
                "<p>{} · <b>{}</b> {}</p>",
                joined(row, &["label", "kind"]),
                amount(row, "amount"),
                source(row)
            );
        }
        out.push_str("</article>");
    }
    out.push_str("</div>");
    out
}

fn ticker(symbol: &str) -> String {
    if symbol.is_empty() {
        return String::new();
    }
    format!(
        r#"<a href="/search?q=ticker%3A{}">{}</a>"#,
        component(symbol),
        esc(symbol)
    )
}

fn position_change(row: &Value) -> Option<String> {
    let cost = row["costBasis"].as_f64().filter(|n| *n > 0.)?;
    let value = row["marketValue"].as_f64().filter(|n| *n >= 0.)?;
    let date = field(row, "valuationDate").parse::<NaiveDate>().ok()?;
    let cost_link = link(field(row, "costSourceUrl"), "Cost basis");
    let price_link = link(field(row, "valueSourceUrl"), "Valuation");
    if cost_link.is_empty() || price_link.is_empty() {
        return None;
    }
    let pnl = if row["side"] == "short" {
        cost - value
    } else {
        value - cost
    };
    Some(format!(
        "Unrealized change on {date} · {} ({:.2}%) · {cost_link} · {price_link}",
        money(pnl, field(row, "currency")),
        100. * pnl / cost
    ))
}

fn holdings(portfolios: &Value, personal: bool) -> String {
    let mut out = String::new();
    for row in portfolios
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| (p["scope"] == "personal") == personal)
    {
        let lines = items(row, "holdings");
        let label = joined(row, &["name", "asOf"]);
        let opened = if out.is_empty() && lines.len() < 20 {
            " open"
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<details{opened}><summary>{label} · {}</summary><p>{} {}</p><ul class="person-records">"#,
            lines.len(),
            esc(field(row, "coverageNote")),
            source(row)
        );
        for line in lines {
            let tick = if line["identifierType"] == "cusip" {
                esc(field(line, "symbol"))
            } else {
                ticker(field(line, "symbol"))
            };
            let _ = write!(
                out,
                "<li><b>{tick} {}</b><small>{}</small>",
                esc(field(line, "name")),
                joined(line, &["owner", "side"])
            );
            if let Some(shares) = line["shares"].as_f64() {
                let _ = write!(out, "<span>{shares} shares</span>");
            }
            if let Some(weight) = line["weightPercent"].as_f64() {
                let _ = write!(out, "<span>{weight}%</span>");
            }
            let value = amount(line, "marketValue");
            if !value.is_empty() {
                let _ = write!(out, "<span>Market value {value}</span>");
            }
            if let Some(change) = position_change(line) {
                let _ = write!(out, "<small>{change}</small>");
            }
            out.push_str("</li>");
        }
        out.push_str("</ul></details>");
    }
    if out.is_empty() && personal {
        out.push_str(match portfolios {
            Value::Array(_) => "<p>No personal holdings disclosed.</p>",
            _ => "<p>Holdings are temporarily unavailable.</p>",
        });
    }
    out
}

fn trades(data: &Value, viewer: i32, p: &Params, offset: i64) -> String {
    let total = data["total"].as_i64().unwrap_or_default();
    let mut out = String::from(r#"<div class="person-watch">"#);
    if viewer > 0 {
        let (method, label) = if data["watching"] == true {
            ("DELETE", "Stop watching trades")
        } else {
            ("POST", "Notify me of trades")
        };
        let _ = write!(
            out,
            r#"<form method="post" data-request="trade-watch" action="/api/people/{}/trade-watch" data-method="{method}"><button disabled>{label}</button><span role="status"></span></form><script defer src="/assets/forms.js"></script>"#,
            id(data)
        );
    } else {
        out.push_str(r#"<a href="/login">Sign in to watch trades</a>"#);
    }
    out.push_str(r#"<a href="/trades">All recent trades</a></div>"#);
    if total == 0 {
        out.push_str("<p>No stock trades disclosed.</p>");
        return out;
    }
    let _ = write!(
        out,
        r#"<p>Disclosed transactions · {total}. Values are reported ranges. Realized profit requires matching purchase and sale information.</p><ul class="person-records">"#
    );
    for row in items(data, "trades") {
        let _ = write!(
            out,
            r#"<li><b>{} {}</b><strong>{}</strong><span>{}</span><small>Traded {} · Filed {} · {} {}</small>"#,
            esc(field(row, "txType")),
            ticker(field(row, "ticker")),
            esc(field(row, "asset")),
            amount(row, "amount"),
            esc(field(row, "txDate")),
            esc(field(row, "filedDate")),
            joined(row, &["owner", "note"]),
            source(row)
        );
        for item in items(row, "conflicts") {
            let _ = write!(
                out,
                "<small>Committee sector overlap · {}</small>",
                joined(item, &["committee", "sector"])
            );
        }
        out.push_str("</li>");
    }
    out.push_str(r#"</ul><nav aria-label="Trade pages">"#);
    for (next, label) in [
        (offset - TRADE_PAGE, "← Newer trades"),
        (offset + TRADE_PAGE, "Older trades →"),
    ] {
        if next < 0 || (next > offset && next >= total) {
            continue;
        }
        let mut q = p.clone();
        q.insert("tradeOffset".into(), next.to_string());
        let _ = write!(out, r#"<a href="?{}#trades">{label}</a>"#, esc(&query(&q)));
    }
    out.push_str("</nav>");
    out
}

fn campaigns(data: &Value) -> String {
    let mut out = String::new();
    for cycle in items(data, "campaigns") {
        let year = cycle["cycle"].as_i64().unwrap_or_default();
        let label = joined(cycle, &["office", "state", "district", "party", "status"]);
        let opened = if out.is_empty() { " open" } else { "" };
        let _ = write!(
            out,
            r#"<details{opened}><summary>{year} · {label}</summary><p>{} {}</p><dl class="person-numbers">"#,
            esc(field(cycle, "coverageEnd")),
            source(cycle)
        );
        for (key, label) in [
            ("receipts", "Receipts"),
            ("disbursements", "Spending"),
            ("cashOnHand", "Cash on hand"),
            ("individual", "Individual donors"),
            ("pac", "PAC contributions"),
            ("partyCommittee", "Party committees"),
            ("selfFunded", "Self-funded"),
            ("debts", "Debts"),
        ] {
            if let Some(number) = cycle[key].as_f64() {
                let _ = write!(
                    out,
                    "<div><dt>{label}</dt><dd>{}</dd></div>",
                    money(number, "USD")
                );
            }
        }
        out.push_str("</dl>");
        for (key, label) in [
            ("rivals", "Other candidates"),
            ("pacs", "PAC contributions"),
        ] {
            let mut list = String::new();
            for row in items(data, key)
                .iter()
                .filter(|v| v["cycle"] == cycle["cycle"])
            {
                let _ = write!(
                    list,
                    "<li><b>{}</b> {} {}",
                    joined(row, &["name", "party"]),
                    amount(
                        row,
                        if key == "rivals" {
                            "receipts"
                        } else {
                            "amount"
                        }
                    ),
                    source(row)
                );
                if let Some(n) = row["votePct"].as_f64() {
                    let _ = write!(list, "<small>Vote share {n}%</small>");
                }
                list.push_str("</li>");
            }
            if !list.is_empty() {
                let _ = write!(
                    out,
                    r#"<details><summary>{label}</summary><ul class="person-records">{list}</ul></details>"#
                );
            }
        }
        out.push_str("</details>");
    }
    out
}

fn records(data: &Value, key: &str, title: &str, keys: &[&str]) -> String {
    let mut out = String::new();
    for row in items(data, key) {
        let label = esc(field(row, title));
        let mut metadata = joined(row, keys);
        if key == "properties" {
            let value = amount(row, "value");
            if !value.is_empty() {
                let _ = write!(metadata, " · {value}");
            }
        }
        let _ = write!(out, "<li><b>{label}</b><small>{metadata}</small>");
        let summary = joined(row, &["summary", "note"]);
        if !summary.is_empty() {
            let _ = write!(out, "<p>{summary}</p>");
        }
        out.push_str(&source(row));
        out.push_str("</li>");
    }
    if out.is_empty() {
        out
    } else {
        format!(r#"<ul class="person-records">{out}</ul>"#)
    }
}

fn sources(profile: &Value) -> String {
    let mut out = String::new();
    for row in items(profile, "references") {
        let label = row["title"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| field(row, "host"));
        let a = link(field(row, "url"), label);
        if !a.is_empty() {
            let _ = write!(out, "<li>{a} {}</li>", esc(field(row, "recorded")));
        }
    }
    if out.is_empty() {
        out
    } else {
        format!("<ol>{out}</ol>")
    }
}

static PREMIUM: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/person_premium.json")).expect("portfolio labels")
});

// Only the presence of tracked moves is public. Prices, summaries and
// performance are returned by the per-viewer, no-store trader endpoint.
fn premium(data: &Value, lang: &str) -> String {
    let slug = field(data, "traderSlug");
    if matches!(slug, "" | "." | ".." | "recent") || slug.contains(['/', '\\']) {
        return String::new();
    }
    let copy = PREMIUM.get(lang).unwrap_or(&PREMIUM["en"]);
    let name = field(&data["profile"], "name");
    let labels = esc(&copy.to_string());
    let prefix = if lang == "en" {
        String::new()
    } else {
        format!("/{}", component(lang))
    };
    let slug = component(slug);
    format!(
        r#"<div class="portfolio-heading"><h2 id="premium-trades-heading">{} <small>{}</small></h2><p>{}</p></div>
           <div data-portfolio="{slug}" data-labels="{labels}" data-person="{}" data-premium-url="{prefix}/premium">
           <div role="status" aria-busy="true">{}</div></div>
           <noscript><a href="/premium">{}</a></noscript>
           <script defer src="/assets/person-premium.js"></script>"#,
        esc(&field(copy, "tradesHeading").replace("{name}", name)),
        esc(field(copy, "title")),
        esc(field(copy, "tradesIntro")),
        esc(name),
        esc(field(copy, "loading")),
        esc(field(copy, "goPremium"))
    )
}

fn body(
    data: &Value,
    portfolios: &Value,
    viewer: i32,
    p: &Params,
    offset: i64,
    pins: &str,
) -> String {
    let profile = &data["profile"];
    let mut nav = String::from(r#"<nav class="person-jump" aria-label="Jump to a section">"#);
    let mut out = String::new();
    let mut section = |key: &str, title: &str, html: String| {
        if html.is_empty() {
            return;
        }
        let _ = write!(nav, r##"<a href="#{key}">{title}</a>"##);
        if key == "premium-trades" {
            let _ = write!(
                out,
                r#"<section id="premium-trades" class="person-section" aria-labelledby="premium-trades-heading">{html}</section>"#
            );
            return;
        }
        let count = if key == "phases" {
            format!("<small>{}</small>", items(profile, "phases").len().max(1))
        } else {
            String::new()
        };
        let _ = write!(
            out,
            r#"<section id="{key}" class="person-section" aria-labelledby="{key}-heading"><h2 id="{key}-heading">{title}{count}</h2>{html}</section>"#
        );
    };
    section("phases", "Life phases", phases(profile));
    section("earnings", "Earnings by year", earnings(profile));
    section(
        "holdings",
        "Personal holdings &amp; P&amp;L",
        holdings(portfolios, true),
    );
    section(
        "trades",
        "Personal trades &amp; P&amp;L",
        trades(data, viewer, p, offset),
    );
    let lang = locale::current().unwrap_or("en");
    section(
        "premium-trades",
        &esc(field(&PREMIUM[lang], "nav")),
        premium(data, lang),
    );
    section(
        "related-holdings",
        "Fund holdings and tracked strategies",
        holdings(portfolios, false),
    );
    section(
        "committees",
        "Committee seats",
        records(data, "committees", "name", &["chamber", "title"]),
    );
    let district = &data["district"];
    if district.is_object() {
        section(
            "district",
            "District",
            format!(
                "<p>{} {}</p>",
                joined(district, &["label", "vintage"]),
                source(district)
            ),
        );
    }
    section("campaign", "Campaign finance", campaigns(data));
    section(
        "laws",
        "Work and contributions",
        records(
            profile,
            "contributions",
            "title",
            &["kind", "date", "role", "reference"],
        ),
    );
    section(
        "record",
        "Legal and ethics record",
        records(
            profile,
            "matters",
            "title",
            &[
                "status",
                "authority",
                "filedDate",
                "resolvedDate",
                "penalty",
                "asOf",
            ],
        ),
    );
    section(
        "property",
        "Property",
        records(
            profile,
            "properties",
            "name",
            &["kind", "location", "acquiredYear", "asOf"],
        ),
    );
    section(
        "trips",
        "Trips",
        records(
            profile,
            "trips",
            "destination",
            &["kind", "startDate", "endDate"],
        ),
    );
    section("pins", "Pins", pins.to_owned());
    section("sources", "Sources", sources(profile));
    format!("{nav}</nav>{out}")
}

pub(super) async fn page(
    app: &App,
    viewer: i32,
    tz: Tz,
    slug: &str,
    p: &Params,
    path: &str,
) -> Result<Html<String>> {
    let offset = p
        .get("tradeOffset")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or_default()
        .clamp(0, 1_000_000);
    let data = load(app, slug, viewer, offset).await?;
    let profile = &data["profile"];
    let name = field(profile, "name");
    let portfolios = crate::extra::holdings::profiles(app, slug)
        .await
        .map(|(_, v)| v)
        .unwrap_or_default();
    let dates = Dates::load(app, "person", slug, viewer).await?;
    let (_, pins) = dates.page(app, viewer, tz, p, path, false).await?;
    let mut out = String::from(r#"<div class="results topic-page person-topic">"#);
    out.push_str(&topic_intro(
        "person",
        name,
        profile,
        "",
        &calendar::menu(&app.origin, path),
    ));
    out.push_str(&body(&data, &portfolios, viewer, p, offset, &pins));
    out.push_str("</div>");
    Ok(doc(name, "", &out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_moves_render_only_the_public_shell() {
        let data = json!({"traderSlug":"page-person","profile":{"name":"Page <Person>"},"positions":[{"summary":"private report","ticker":"PRIVATE"}]});
        for &(lang, _) in locale::LANGUAGES {
            let html = premium(&data, lang);
            assert!(
                html.contains("Page &lt;Person&gt;")
                    && html.contains("data-portfolio=\"page-person\"")
            );
            assert!(!html.contains("private report") && !html.contains("PRIVATE"));
            for key in ["sortNewest", "lockedTitle", "statAvg", "disclaimer", "nav"] {
                assert!(!field(&PREMIUM[lang], key).is_empty(), "{lang} {key}");
            }
        }
        assert!(premium(&json!({}), "en").is_empty());
        assert!(premium(&json!({"traderSlug":"../other"}), "en").is_empty());
        let html = body(&data, &json!([]), 0, &Params::new(), 0, "");
        assert!(
            html.contains(r##"href="#premium-trades""##) && html.contains(r#"id="premium-trades""#)
        );
    }

    #[test]
    fn profile_omits_unsourced_sensitive_details_and_unavailable_records() {
        let mut html = String::new();
        facts(
            &mut html,
            &json!({"birthDate":"1970-01-01","politics":"uncited","politicsSourceUrl":"javascript:fake","religion":"<Unsafe>","religionSourceUrl":"https://example.org/page"}),
        );
        assert!(
            html.contains("1970-01-01")
                && html.contains("&lt;Unsafe&gt;")
                && html.contains("https://example.org/page")
        );
        assert!(!html.contains("uncited") && !html.contains("javascript:"));
        let page = body(
            &json!({"profile":{},"total":0}),
            &json!([]),
            0,
            &Params::new(),
            0,
            "",
        );
        assert!(
            page.contains("No personal holdings disclosed.")
                && page.contains("No stock trades disclosed.")
        );
        assert!(
            !page.contains("Campaign finance")
                && !page.contains("data-method=")
                && !page.contains("phase-fill")
        );
    }

    #[test]
    fn sourced_positions_and_public_disclosures_retain_dates_ranges_and_watch_state() {
        let mut position = json!({"side":"short","currency":"USD","marketValue":1300,"costBasis":1500,"costSourceUrl":"https://example.org/cost","valueSourceUrl":"https://example.org/price"});
        assert!(position_change(&position).is_none());
        position["valuationDate"] = json!("2026-01-31");
        assert!(
            position_change(&position)
                .unwrap()
                .contains("$200 (13.33%)")
        );
        let data = json!({"id":12,"total":26,"watching":true,"trades":[{"asset":"X & Y","amountLow":1001,"amountHigh":15000,"filedDate":"2026-03-02","txDate":"2026-02-03"}],"profile":{"earnings":[{"year":2024,"amount":2000,"currency":"USD"},{"year":2024,"amountLow":500,"amountHigh":1000,"currency":"USD"}],"phases":[{"label":"Research","axes":{"education":{"score":4},"position":{"score":2},"social":{"score":0}}}] }});
        let html = body(&data, &json!([]), 7, &Params::new(), 0, "");
        for text in [
            "X &amp; Y",
            "$1,001 – $15,000",
            "2026-03-02",
            "2026-02-03",
            "$2,500 – $3,000",
            "phase-fill",
            "0/5",
            "/api/people/12/trade-watch",
            "DELETE",
            "tradeOffset=25#trades",
        ] {
            assert!(html.contains(text), "{text}");
        }
    }
}
