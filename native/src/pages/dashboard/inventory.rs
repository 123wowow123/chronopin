//! Inventory totals cover every record. A reporting period only changes
//! the chart of new additions. The timeline preview never writes settings.
use super::traffic::{PERIODS, floor, number, pct, plot, start, unit};
use super::*;
use chrono::{Days, Months};
use deadpool_postgres::Transaction;

const PINS: &str = r#"WITH pins AS (
    SELECT (p."utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS day,
           c.score, coalesce(u."userName"::text,'Unknown') author,
           coalesce((SELECT t.name::text FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category'
                      ORDER BY t.id LIMIT 1),'Uncategorized') category
    FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id
    LEFT JOIN "User" u ON u.id=p."userId" WHERE p."utcDeletedDateTime" IS NULL
), grouped AS (
    SELECT g.kind,g.label,p.score,count(*) n
    FROM pins p CROSS JOIN LATERAL (VALUES ('category',category),('author',author)) g(kind,label)
    GROUP BY 1,2,3
), ranked AS (
    SELECT *,dense_rank() OVER (PARTITION BY kind ORDER BY total DESC,label) AS pos
    FROM (SELECT *,sum(n) OVER (PARTITION BY kind,label) total FROM grouped) s
)
SELECT json_build_object(
    'setting',(SELECT value FROM "AppSetting" WHERE key='timelineConfidence'),
    'daily',(SELECT json_agg(json_build_array(day,score,n) ORDER BY day) FROM
        (SELECT day,score,count(*) n FROM pins GROUP BY 1,2) d),
    'groups',(SELECT json_agg(json_build_array(kind,label,score,n) ORDER BY kind,pos,label) FROM
        (SELECT kind,least(pos,15) pos,CASE WHEN pos>=15 THEN 'Other' ELSE label END label,score,sum(n) n
         FROM ranked GROUP BY 1,2,3,4) folded))"#;

const LISTINGS: &str = r#"WITH listings AS (
    SELECT id,"userId" seller,kind,currency,price,("utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS day,
      CASE WHEN "utcDeletedDateTime" IS NOT NULL THEN 3 WHEN status='pending' THEN 1 WHEN status='sold' THEN 2 ELSE 0 END AS state
    FROM "Listing"
), chats AS (
    SELECT "listingId",count(DISTINCT "conversationId") n FROM "Message" m
    JOIN listings l ON l.id=m."listingId" GROUP BY 1
), amounts AS (
    SELECT state=2 sold,currency,sum(price) amount FROM listings WHERE state<>3 AND price>0 GROUP BY 1,2
)
SELECT json_build_object(
    'daily',(SELECT json_agg(json_build_array(day,state,n) ORDER BY day) FROM
      (SELECT day,state,count(*) n FROM listings GROUP BY 1,2) d),
    'sellers',(SELECT count(DISTINCT seller) FROM listings WHERE state<>3),
    'chats',(SELECT coalesce(sum(n),0) FROM chats),
    'asked',(SELECT count(*) FROM chats WHERE n>0),
    'amounts',(SELECT json_agg(json_build_array(sold,currency,amount::text) ORDER BY amount DESC,currency) FROM amounts),
    'kinds',(SELECT json_agg(json_build_array(kind,state,n)) FROM
      (SELECT kind,state,count(*) n FROM listings GROUP BY 1,2) k))"#;

const STATES: [&str; 4] = ["Open", "Pending", "Closed", "Removed"];
const KINDS: [(&str, &str); 4] = [
    ("item", "Items"),
    ("vehicle", "Vehicles"),
    ("home", "Homes"),
    ("job", "Jobs"),
];
type Scores = BTreeMap<Option<i32>, u64>;
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}

fn rate(part: u64, total: u64) -> String {
    if total == 0 {
        "—".into()
    } else {
        pct(part, total)
    }
}

// Keep PostgreSQL's decimal amount exact, and never add different currencies.
fn money(currency: &str, decimal: &str) -> String {
    let (whole, fraction) = decimal.split_once('.').unwrap_or((decimal, ""));
    let amount = whole
        .parse::<u64>()
        .map(number)
        .unwrap_or_else(|_| esc(whole));
    let label = match currency.trim() {
        "USD" => "$".into(),
        "EUR" => "€".into(),
        "GBP" => "£".into(),
        "JPY" => "¥".into(),
        code => format!("{} ", esc(code)),
    };
    if fraction.trim_end_matches('0').is_empty() {
        format!("{label}{amount}")
    } else {
        format!("{label}{amount}.{}", esc(fraction))
    }
}

fn tile(out: &mut String, label: &str, value: String, note: &str, dot: Option<usize>) {
    out.push_str("<section>");
    if let Some(index) = dot {
        let _ = write!(out, r#"<i class="traffic-dot c{index}"></i>"#);
    }
    let _ = write!(
        out,
        "{label}<strong>{value}</strong><small>{note}</small></section>"
    );
}

fn listing_totals(out: &mut String, data: &Value, totals: [u64; 4]) {
    let total = totals.iter().sum();
    let mut sold = Vec::new();
    let mut offered = Vec::new();
    for a in rows(&data["amounts"]) {
        let value = money(
            a[1].as_str().unwrap_or_default(),
            a[2].as_str().unwrap_or_default(),
        );
        if a[0] == true {
            sold.push(value);
        } else {
            offered.push(value);
        }
    }
    if sold.is_empty() {
        sold.push("$0".into());
    }
    if offered.is_empty() {
        offered.push("$0".into());
    }
    out.push_str(r#"<div class="traffic-stats listing-totals">"#);
    tile(out, "Total listings", number(total), "ever posted", None);
    for (i, note) in [
        "available to buyers",
        "on hold for a buyer",
        "marked sold",
        "deleted by the seller",
    ]
    .iter()
    .enumerate()
    {
        tile(
            out,
            STATES[i],
            number(totals[i]),
            &format!("{}, {note}", rate(totals[i], total)),
            Some([0, 3, 2, 1][i]),
        );
    }
    out.push_str(r#"</div><div class="traffic-stats listing-totals">"#);
    tile(
        out,
        "Sellers",
        number(n(&data["sellers"])),
        "with a listing up",
        None,
    );
    tile(
        out,
        "Close rate",
        rate(totals[2], total - totals[3]),
        "of listings not removed",
        None,
    );
    let asked = n(&data["asked"]);
    tile(
        out,
        "Chats",
        number(n(&data["chats"])),
        &format!(
            "about {} {} ({})",
            number(asked),
            if asked == 1 { "listing" } else { "listings" },
            rate(asked, total)
        ),
        None,
    );
    tile(
        out,
        "Sold value",
        sold.join(" · "),
        &format!("{} still on offer", offered.join(" · ")),
        None,
    );
    out.push_str("</div>");
}

fn kinds(out: &mut String, data: &Value) {
    out.push_str(r#"<section class="traffic-panel"><h2>By kind</h2><div class="traffic-table"><table><thead><tr><th>Kind</th><th>Total</th><th>Open</th><th>Pending</th><th>Closed</th><th>Removed</th></tr></thead><tbody>"#);
    for (id, name) in KINDS {
        let mut totals = [0; 4];
        for row in rows(&data["kinds"]).iter().filter(|r| r[0] == id) {
            if let Some(slot) = totals.get_mut(n(&row[1]) as usize) {
                *slot = n(&row[2]);
            }
        }
        let _ = write!(
            out,
            "<tr><td>{name}</td><td>{}</td>",
            number(totals.iter().sum())
        );
        for count in totals {
            let _ = write!(out, "<td>{}</td>", number(count));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div></section>");
}

pub(super) fn filters(out: &mut String, status: &str, kind: &str) {
    for (label, field, selected, options) in [
        (
            "Status",
            "status",
            status,
            [
                ("all", "All"),
                ("open", "Open"),
                ("pending", "Pending"),
                ("closed", "Closed"),
                ("removed", "Removed"),
            ],
        ),
        (
            "Kind",
            "kind",
            kind,
            [("all", "All"), KINDS[0], KINDS[1], KINDS[2], KINDS[3]],
        ),
    ] {
        let _ = write!(out, r#"<label>{label}<select name="{field}">"#);
        for (id, name) in options {
            let chosen = if selected == id { " selected" } else { "" };
            let _ = write!(out, r#"<option value="{id}"{chosen}>{name}</option>"#);
        }
        out.push_str("</select></label>");
    }
}

fn confidence(out: &mut String, scores: &Scores) {
    let dist = esc(&json!(scores.iter().collect::<Vec<_>>()).to_string());
    let _ = write!(
        out,
        r#"<div class="setting-grid pin-confidence"><form data-setting="timeline-confidence" data-scores="{dist}" method="post">
    <fieldset disabled><legend><svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M10 4a2.3 2.3 0 0 1 4 0l8 14a2 2 0 0 1-2 3H4a2 2 0 0 1-2-3zM12 8v5m0 3v1"/></svg> Timeline confidence filter</legend>
    <p>Pins with no score always show. Watched lists, search and the map show every pin either way. The charts below preview your changes before you save.</p>
    <div></div><button disabled>Save</button></fieldset><p role="status">Loading…</p>
    </form></div>"#
    );
}

fn visibility(out: &mut String, data: &Value, scores: &Scores, threshold: i32) {
    let total = scores.values().sum::<u64>();
    let hidden = scores
        .iter()
        .filter(|(s, _)| s.is_some_and(|v| v < threshold))
        .map(|(_, n)| *n)
        .sum::<u64>();
    let unscored = scores.get(&None).copied().unwrap_or_default();
    out.push_str(r#"<div class="traffic-stats" data-visibility>"#);
    tile(
        out,
        "Showing",
        number(total - hidden),
        &format!("{} of {} pins", pct(total - hidden, total), number(total)),
        Some(0),
    );
    tile(
        out,
        "Hidden",
        number(hidden),
        &format!("{} of {} pins", pct(hidden, total), number(total)),
        Some(1),
    );
    tile(
        out,
        "Unscored",
        number(unscored),
        "shown, nothing to score",
        None,
    );
    let groups = esc(&data["groups"].to_string());
    let _ = write!(
        out,
        r#"</div><section class="traffic-panel" data-distribution><h2>Pins by confidence score</h2><div></div></section>
    <section class="traffic-panel" data-score-groups="{groups}"><header><h2>Timeline visibility</h2>
    <select aria-label="Group by"><option value="category">Category</option><option value="author">Author</option></select>
    <div class="traffic-switch" role="group" aria-label="Display"><label><input type="radio" name="groups" value="chart" checked>Chart</label><label><input type="radio" name="groups" value="table">Table</label></div></header>
    <div class="traffic-table"></div></section>"#
    );
}

pub(super) async fn report(tx: &Transaction<'_>, pins: bool, days: i32) -> Result<String> {
    let sql = if pins { PINS } else { LISTINGS };
    let data: Value = tx.query_one(sql, &[]).await.map_err(db_error)?.get(0);
    Ok(render(&data, pins, days, Utc::now().date_naive()))
}

fn render(data: &Value, pins: bool, days: i32, today: NaiveDate) -> String {
    let threshold = if data["setting"]["enabled"] == false {
        0
    } else {
        data["setting"]["threshold"]
            .as_i64()
            .filter(|v| (0..=100).contains(v))
            .unwrap_or(70) as i32
    };
    let mut scores = Scores::new();
    let mut daily = BTreeMap::<NaiveDate, Scores>::new();
    for row in rows(&data["daily"]) {
        let Some(day) = row[0].as_str().and_then(|s| s.parse().ok()) else {
            continue;
        };
        let score = row[1].as_i64().map(|s| s as i32);
        *scores.entry(score).or_default() += n(&row[2]);
        *daily.entry(day).or_default().entry(score).or_default() += n(&row[2]);
    }
    let values = |counts: &Scores| {
        let mut out = [0_u64; 4];
        for (&score, &count) in counts {
            let index = if pins {
                usize::from(score.is_some_and(|s| s < threshold))
            } else {
                score.unwrap_or_default() as usize
            };
            if let Some(value) = out.get_mut(index) {
                *value += count;
            }
        }
        out
    };
    let mut out = String::new();
    if pins {
        confidence(&mut out, &scores);
    } else {
        out.push_str(r#"<p class="traffic-intro">Listings private sellers posted, on a product pin or on their own. Open is still available, pending is on hold for a buyer, closed is marked sold. Listings their sellers deleted count as removed.</p>"#);
    }
    out.push_str(r#"<div class="traffic-report" data-inventory>"#);
    if !pins {
        listing_totals(&mut out, data, values(&scores));
    }
    let active = if PERIODS.iter().any(|r| r.0 == days) {
        days
    } else {
        30
    };
    out.push_str(r#"<nav class="traffic-switch" aria-label="Time range">"#);
    for (period, label) in PERIODS {
        let current = if active == period {
            r#" aria-current="page""#
        } else {
            ""
        };
        let value = if period == 0 {
            "all".to_owned()
        } else {
            period.to_string()
        };
        let _ = write!(
            out,
            r#"<a href="?days={value}" data-period="{period}"{current}>{label}</a>"#
        );
    }
    out.push_str("</nav>");
    for (period, label) in PERIODS {
        let first = start(today, period)
            .or_else(|| daily.keys().next().copied())
            .unwrap_or(today)
            .min(today);
        let unit = unit((today - first).num_days() + 1);
        let mut buckets = BTreeMap::new();
        let mut day = floor(first, unit);
        while day <= today {
            buckets.insert(day, Scores::new());
            day = match unit {
                "month" => day + Months::new(1),
                "week" => day + Days::new(7),
                _ => day + Days::new(1),
            };
        }
        for (day, counts) in daily.range(first..=today) {
            if let Some(target) = buckets.get_mut(&floor(*day, unit)) {
                for (score, count) in counts {
                    *target.entry(*score).or_default() += count;
                }
            }
        }
        let hidden = if period == active { "" } else { " hidden" };
        let _ = write!(out, r#"<form data-period-panel="{period}"{hidden}>"#);
        if pins {
            // Match the newest-first order of the SVG columns and table rows.
            let dist = buckets
                .values()
                .rev()
                .map(|m| m.iter().collect::<Vec<_>>())
                .collect::<Vec<_>>();
            let _ = write!(
                out,
                r#"<div class="traffic-stats" data-buckets="{}">"#,
                esc(&json!(dist).to_string())
            );
        }
        let series = buckets
            .iter()
            .map(|(day, v)| (*day, values(v)))
            .collect::<BTreeMap<_, _>>();
        let added = series.values().flatten().sum::<u64>();
        let average = added as f64 / series.len() as f64;
        let rate = if average >= 10. {
            number(average.round() as u64)
        } else {
            format!("{average:.1}").trim_end_matches(".0").to_owned()
        };
        let range = if period == 0 {
            "all time".to_owned()
        } else {
            format!("in the last {label}")
        };
        if pins {
            let hidden = series.values().map(|v| v[1]).sum::<u64>();
            tile(
                &mut out,
                "Total pins",
                number(scores.values().sum()),
                "not deleted",
                None,
            );
            tile(
                &mut out,
                "Added",
                number(added),
                &format!(
                    "{range}, <span data-hidden>{}</span> hidden now",
                    number(hidden)
                ),
                None,
            );
            tile(&mut out, "Add rate", rate, &format!("per {unit}"), None);
            out.push_str("</div>");
            plot(
                &mut out,
                "Pins added",
                &["Showing", "Hidden"],
                unit,
                &series,
            );
        } else {
            let _ = write!(
                out,
                "<p>{} posted {range}, {rate} per {unit}</p>",
                number(added)
            );
            plot(&mut out, "Listings posted", &STATES, unit, &series);
        }
        out.push_str("</form>");
    }
    if pins {
        visibility(&mut out, data, &scores, threshold);
    } else {
        kinds(&mut out, data);
    }
    out.push_str(r#"</div><script defer src="/assets/dashboard.js"></script>"#);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listings_preserve_currency_and_scope() {
        let data = json!({"daily":[["2025-12-01",2,2],["2026-12-29",1,1],["2026-12-29",3,1]],
            "amounts":[[true,"EUR","1210.50"],[true,"USD","750.00"],[false,"CAD","20.00"]]});
        let out = render(
            &data,
            false,
            30,
            NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
        );
        assert!(out.contains("€1,210.50 · $750"));
        assert!(out.contains("CAD 20 still on offer"));
        assert!(out.contains("Total listings<strong>4"));
        assert!(out.contains("2 posted in the last 30 days"));
        assert!(out.contains("4 posted all time"));
        assert!(out.contains("Close rate<strong>67%"));
    }

    #[test]
    fn pin_totals_include_unscored_and_hide_strictly_below_threshold() {
        let data = json!({"daily":[["2026-12-29",null,4],["2026-12-29",70,3],["2026-12-29",69,2],["2025-11-01",10,5]]});
        let out = render(
            &data,
            true,
            30,
            NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
        );
        assert!(out.contains("Total pins<strong>14"));
        assert!(out.contains("Added<strong>9"));
        assert!(out.contains("<span data-hidden>2</span> hidden now"));
        assert!(out.contains("Hidden<strong>7"));
        assert!(out.contains("Unscored<strong>4"));
    }
}
