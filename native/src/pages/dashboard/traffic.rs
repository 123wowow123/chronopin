//! Traffic charts count the full selected period, independently of the
//! searchable, paginated records below them. Only aggregate data leaves SQL.
use super::*;
use chrono::{Datelike, Days, Months};
use deadpool_postgres::Transaction;

pub(super) const PERIODS: [(i32, &str); 4] = [
    (30, "30 days"),
    (90, "90 days"),
    (365, "12 months"),
    (0, "All time"),
];

struct ReportChart {
    intro: &'static str,
    metric: &'static str,
    series: &'static [&'static str],
    tables: &'static [(&'static str, &'static [&'static str])],
    sql: &'static str,
}

fn chart(path: &str) -> Option<ReportChart> {
    Some(match path {
        "bots" => ReportChart {
            intro: "Pages requested by crawlers and other bots, which Views leaves out, named from the user agent each one sends. A user agent can be faked, so a name here is what the bot claims to be.",
            metric: "Requests",
            series: &["Search engines", "AI crawlers", "Link previews", "Other"],
            tables: &[
                ("By bot", &["Bot", "Requests", "Pages", "Last seen"]),
                ("Most crawled pages", &["Page", "Requests", "Bots"]),
            ],
            sql: r#"WITH visits AS (
              SELECT day,bot,kind,path,hits,"utcLastDateTime" FROM "BotVisit" WHERE ($1::date IS NULL OR day >= $1)
            ), daily AS (
              SELECT day,sum(hits) FILTER(WHERE kind='search') a,sum(hits) FILTER(WHERE kind='ai') b,
                sum(hits) FILTER(WHERE kind='social') c,sum(hits) FILTER(WHERE kind NOT IN ('ai','search','social')) d
              FROM visits GROUP BY day
            ), pairs AS (
              SELECT bot,path,min(kind) kind,sum(hits) hits,max("utcLastDateTime") latest FROM visits GROUP BY bot,path
            ), bots AS (
              SELECT bot,min(kind) kind,sum(hits) hits,count(*) pages,
                round(extract(epoch FROM now()-max(latest))/60) minutes
              FROM pairs GROUP BY bot
            )
            SELECT json_build_object(
              'daily',(SELECT json_agg(json_build_array(day,a,b,c,d) ORDER BY day) FROM daily),
              'people',(SELECT count(*) FROM bots),
              'rows',(SELECT json_agg(json_build_array(bot,hits,pages,minutes,kind)) FROM
                (SELECT * FROM bots ORDER BY hits DESC,bot LIMIT 25) top_bots),
              'extra',(SELECT json_agg(json_build_array(path,hits,bots)) FROM
                (SELECT path,sum(hits) hits,count(*) bots FROM pairs GROUP BY path ORDER BY hits DESC,bots DESC,path LIMIT 10) top_paths))"#,
        },
        "views" => ReportChart {
            intro: "Pin page visits, counted once per viewer per pin per UTC day. Crawlers, card impressions and outbound clicks are not counted.",
            metric: "Views",
            series: &["Signed in", "Guests"],
            tables: &[
                ("Most viewed pins", &["Pin", "Views", "Viewers"]),
                ("Languages", &["Language", "Views"]),
            ],
            sql: r#"WITH visits AS (
              SELECT day,"pinId" pin,viewer,"userId" IS NOT NULL signed,locale FROM "PinView" WHERE ($1::date IS NULL OR day >= $1)
            ), daily AS (
              SELECT day,count(*) FILTER (WHERE signed) a,count(*) FILTER (WHERE NOT signed) b FROM visits GROUP BY day
            )
            SELECT json_build_object(
              'daily',(SELECT json_agg(json_build_array(day,a,b) ORDER BY day) FROM daily),
              'people',(SELECT count(DISTINCT viewer) FROM visits),
              'rows',(SELECT json_agg(json_build_array(p.title,views,viewers,p.id) ORDER BY views DESC,p.id DESC) FROM
                (SELECT pin,count(*) views,count(DISTINCT viewer) viewers FROM visits GROUP BY pin ORDER BY views DESC,pin DESC LIMIT 25) v
                JOIN "Pin" p ON p.id=v.pin),
              'extra',(SELECT json_agg(json_build_array(locale,views)) FROM
                (SELECT locale,count(*) views FROM visits GROUP BY locale ORDER BY views DESC,locale LIMIT 25) langs))"#,
        },
        "clicks" => ReportChart {
            intro: "Clicks on shop buttons, grouped by signed-in user or guest network address. Repeated clicks on the same button within 30 seconds count once.",
            metric: "Clicks",
            series: &["To a listing", "To a search"],
            tables: &[
                (
                    "By store",
                    &["Store", "Clicks", "To a listing", "To a search"],
                ),
                ("Most clicked pins", &["Pin", "Clicks"]),
            ],
            sql: r#"WITH clicks AS (
              SELECT ("utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS day,"pinId" pin,store,search,
                "userId" IS NOT NULL signed,coalesce("userId"::text,host(ip)) visitor
              FROM "ShopClick" WHERE ($1::date IS NULL OR "utcCreatedDateTime" >= ($1::date::timestamp AT TIME ZONE 'UTC'))
            ), daily AS (
              SELECT day,count(*) FILTER (WHERE NOT search) a,count(*) FILTER (WHERE search) b FROM clicks GROUP BY day
            )
            SELECT json_build_object(
              'daily',(SELECT json_agg(json_build_array(day,a,b) ORDER BY day) FROM daily),
              'people',(SELECT count(DISTINCT visitor) FROM clicks),
              'signed',(SELECT count(*) FROM clicks WHERE signed),
              'rows',(SELECT json_agg(json_build_array(store,n,n-searches,searches)) FROM
                (SELECT store,count(*) n,count(*) FILTER(WHERE search) searches FROM clicks GROUP BY store ORDER BY n DESC,store LIMIT 25) stores),
              'extra',(SELECT json_agg(json_build_array(p.title,n,p.id) ORDER BY n DESC,p.id DESC) FROM
                (SELECT pin,count(*) n FROM clicks GROUP BY pin ORDER BY n DESC,pin DESC LIMIT 25) c JOIN "Pin" p ON p.id=c.pin))"#,
        },
        "ads" => ReportChart {
            intro: "Ad blocks on the timeline and pin pages. An ad counts as shown when its block comes near the screen and loads. Repeated clicks on the same ad within 30 seconds count once.",
            metric: "Clicks",
            series: &["Program ads", "Product ads"],
            tables: &[
                ("Where on the site", &["Placement", "Clicks"]),
                ("Top pages", &["Page", "Clicks"]),
            ],
            sql: r#"WITH clicks AS (
              SELECT ("utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS day,kind,slot,regexp_replace(page,'[?#].*$','') AS page,coalesce("userId"::text,host(ip)) visitor
              FROM "AdClick" WHERE ($1::date IS NULL OR "utcCreatedDateTime" >= ($1::date::timestamp AT TIME ZONE 'UTC'))
            ), daily AS (
              SELECT day,count(*) FILTER(WHERE kind<>'product') a,count(*) FILTER(WHERE kind='product') b FROM clicks GROUP BY day
            )
            SELECT json_build_object(
              'daily',(SELECT json_agg(json_build_array(day,a,b) ORDER BY day) FROM daily),
              'people',(SELECT count(DISTINCT visitor) FROM clicks),
              'shown',(SELECT sum(count) FROM "AdImpression" WHERE ($1::date IS NULL OR day >= $1)),
              'rows',(SELECT json_agg(json_build_array(slot,n)) FROM
                (SELECT slot,count(*) n FROM clicks GROUP BY slot ORDER BY n DESC,slot LIMIT 25) slots),
              'extra',(SELECT json_agg(json_build_array(page,n)) FROM
                (SELECT page,count(*) n FROM clicks GROUP BY page ORDER BY n DESC,page LIMIT 10) pages))"#,
        },
        "landing" => ReportChart {
            intro: "Visits to restaurant guides by page and source. Each viewer counts once a day. Internal visits start on another page of the site.",
            metric: "Visits",
            series: &["External", "Internal"],
            tables: &[
                ("By page", &["Page", "Visits"]),
                ("By source", &["Source", "Visits"]),
                ("Restaurants opened", &["Pin", "Clicks"]),
            ],
            sql: r#"WITH visits AS (
              SELECT day,path,source,hits FROM "LandingVisit" WHERE ($1::date IS NULL OR day >= $1)
            ), daily AS (
              SELECT day,sum(hits) FILTER(WHERE source<>'internal') a,sum(hits) FILTER(WHERE source='internal') b FROM visits GROUP BY day
            )
            SELECT json_build_object(
              'daily',(SELECT json_agg(json_build_array(day,a,b) ORDER BY day) FROM daily),
              'restaurants',(SELECT json_agg(json_build_array(coalesce(p.title,'Deleted pin (#'||c.id||')'),c.n,p.id) ORDER BY c.n DESC,c.id) FROM
                (SELECT "pinId" id,sum(hits) n FROM "LandingClick" WHERE ($1::date IS NULL OR day >= $1)
                 GROUP BY "pinId" ORDER BY n DESC,id LIMIT 25) c
                LEFT JOIN "Pin" p ON p.id=c.id AND p."utcDeletedDateTime" IS NULL),
              'clicks',(SELECT sum(hits) FROM "LandingClick" WHERE ($1::date IS NULL OR day >= $1)),
              'rows',(SELECT json_agg(json_build_array(path,n)) FROM
                (SELECT path,sum(hits) n FROM visits GROUP BY path ORDER BY n DESC,path LIMIT 25) pages),
              'extra',(SELECT json_agg(json_build_array(source,n)) FROM
                (SELECT source,sum(hits) n FROM visits GROUP BY source ORDER BY n DESC,source LIMIT 25) sources))"#,
        },
        _ => return None,
    })
}

pub(super) fn unit(days: i64) -> &'static str {
    match days {
        ..=62 => "day",
        63..=731 => "week",
        _ => "month",
    }
}

pub(super) fn floor(d: NaiveDate, unit: &str) -> NaiveDate {
    match unit {
        "month" => d.with_day(1).unwrap(),
        "week" => d - Days::new(d.weekday().num_days_from_monday().into()),
        _ => d,
    }
}

pub(super) fn start(now: NaiveDate, days: i32) -> Option<NaiveDate> {
    (days > 0).then(|| floor(now - Days::new((days - 1) as u64), unit(days.into())))
}

// Browse records must include the start of the first UTC chart bucket.
pub(super) fn record_days(today: NaiveDate, days: i32) -> i32 {
    start(today, days)
        .map(|since| (today - since).num_days() as i32 + 1)
        .unwrap_or_default()
}

pub(super) async fn report(tx: &Transaction<'_>, path: &str, days: i32) -> Result<Option<String>> {
    let Some(chart) = chart(path) else {
        return Ok(None);
    };
    let now = Utc::now().date_naive();
    let from = start(now, days);
    let mut data: Value = tx
        .query_one(chart.sql, &[&from])
        .await
        .map_err(db_error)?
        .get(0);
    let geography = places::load(tx, path, from, &data).await?;
    data["geography"] = geography;
    Ok(Some(render(&chart, path, days, now, &data)))
}

fn count(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}

pub(super) fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.char_indices() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn pct(part: u64, whole: u64) -> String {
    if whole == 0 {
        "0%".into()
    } else {
        format!("{:.0}%", part as f64 * 100. / whole as f64)
    }
}

fn summary(
    path: &str,
    data: &Value,
    days: i32,
    unit: &str,
    buckets: &BTreeMap<NaiveDate, [u64; 4]>,
    out: &mut String,
) {
    let range = match days {
        0 => "all time".into(),
        365 => "in the last 12 months".into(),
        _ => format!("in the last {days} days"),
    };
    let total = buckets.values().flatten().sum::<u64>();
    let first = buckets.values().map(|v| v[0]).sum::<u64>();
    let second = total - first;
    let people = number(count(&data["people"]));
    let average = total as f64 / buckets.len().max(1) as f64;
    let rate = if average >= 10. {
        number(average.round() as u64)
    } else {
        format!("{average:.1}").trim_end_matches(".0").to_owned()
    };
    out.push_str(r#"<div class="traffic-stats">"#);
    let mut tile = |label: &str, value: String, note: String| {
        let dot = if label == "AI crawlers" {
            r#"<i class="traffic-dot c1"></i>"#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<section>{dot}{label}<strong>{value}</strong><small>{note}</small></section>"#
        );
    };
    match path {
        "bots" => {
            tile(
                "Bot requests",
                number(total),
                format!("{range}, {rate} per {unit}"),
            );
            tile("Distinct bots", people, range);
            let ai = buckets.values().map(|v| v[1]).sum();
            tile(
                "AI crawlers",
                pct(ai, total),
                format!("of requests, {} in all", number(ai)),
            );
        }
        "views" => {
            tile(
                "Views",
                number(total),
                format!("{range}, {} signed in", pct(first, total)),
            );
            tile("Unique viewers", people, range);
            tile("View rate", rate, format!("per {unit}"));
        }
        "clicks" => {
            tile(
                "Clicks",
                number(total),
                format!("{range}, {} signed in", pct(count(&data["signed"]), total)),
            );
            tile(
                "People",
                people,
                "signed-in users, and guests by address".into(),
            );
            tile(
                "To a listing",
                pct(first, total),
                format!("{} to a search", number(second)),
            );
        }
        "ads" => {
            let shown = count(&data["shown"]);
            tile("Shown", number(shown), format!("ads served {range}"));
            tile("Clicks", number(total), format!("by {people} people"));
            tile(
                "Click-through",
                if shown == 0 {
                    "—".into()
                } else {
                    format!("{:.2}%", total as f64 * 100. / shown as f64)
                },
                "clicks per ad shown".into(),
            );
        }
        _ => {
            tile("Visits", number(total), range);
            tile(
                "From this site",
                pct(second, total),
                format!("{} internal visits", number(second)),
            );
            tile(
                "Restaurant clicks",
                number(count(&data["clicks"])),
                "from the guides".into(),
            );
        }
    }
    out.push_str("</div>");
}

pub(super) fn plot(
    out: &mut String,
    metric: &str,
    series: &[&str],
    unit: &str,
    buckets: &BTreeMap<NaiveDate, [u64; 4]>,
) {
    let title = format!("{} per {unit}", metric);
    let _ = write!(
        out,
        r#"<section class="traffic-panel traffic-plot"><header><h2>{title}</h2><div><ul>"#
    );
    for (i, name) in series.iter().enumerate() {
        let _ = write!(out, r#"<li><i class="traffic-dot c{i}"></i>{name}</li>"#);
    }
    out.push_str(r#"</ul><div class="traffic-switch" role="group" aria-label="Display">
    <label><input type="radio" name="traffic-view" value="chart" checked>Chart</label>
    <label><input type="radio" name="traffic-view" value="table">Table</label></div></div></header>"#);
    let max = buckets
        .values()
        .map(|b| b.iter().sum::<u64>())
        .max()
        .unwrap_or(0)
        .max(1);
    let step = 10_f64.powf((max as f64).log10().floor());
    let scale = [1., 2., 5., 10.]
        .into_iter()
        .map(|k| k * step)
        .find(|v| *v >= max as f64)
        .unwrap_or(max as f64)
        .max(2.);
    let _ = write!(
        out,
        r#"<div class="traffic-bars"><div class="traffic-axis"><span>{}</span><span>{}</span><span>0</span></div><div class="traffic-canvas">
    <svg role="img" aria-label="{title}" data-scale="{scale}" width="100%" height="176" xmlns="http://www.w3.org/2000/svg">"#,
        number(scale as u64),
        number(scale as u64 / 2)
    );
    let width = 100. / buckets.len() as f64;
    let date_format = if unit == "month" { "%b %Y" } else { "%b %-d" };
    let mut table =
        format!(r#"<div class="traffic-periods"><table><thead><tr><th>{unit}</th><th>All</th>"#);
    for name in series {
        let _ = write!(table, "<th>{name}</th>");
    }
    table.push_str("</tr></thead><tbody>");
    for (index, (day, counts)) in buckets.iter().rev().enumerate() {
        let x = width * (buckets.len() - 1 - index) as f64;
        let total = counts.iter().sum::<u64>();
        let label = if unit == "week" {
            format!("Week of {}", day.format(date_format))
        } else {
            day.format(date_format).to_string()
        };
        let _ = write!(table, "<tr><td>{label}</td><td>{}</td>", number(total));
        let mut tip = format!("{label} · {} {}", number(total), metric.to_lowercase());
        let mut y = 100. - total as f64 / scale * 100.;
        let _ = write!(
            out,
            r#"<g><rect x="{x:.3}%" width="{width:.3}%" height="100%" fill="transparent"/>"#
        );
        for (i, name) in series.iter().enumerate() {
            let count = counts[i];
            let _ = write!(table, "<td>{}</td>", number(count));
            let _ = write!(tip, " · {name} {}", number(count));
            if count > 0 || metric == "Pins added" {
                let height = count as f64 / scale * 100.;
                let _ = write!(
                    out,
                    r#"<rect x="{:.3}%" y="{y:.3}%" width="{:.3}%" height="{height:.3}%" class="c{i}" rx="2"/>"#,
                    x + width * 0.07,
                    width * 0.86
                );
                y += height;
            }
        }
        let _ = write!(out, "<title>{tip}</title></g>");
        table.push_str("</tr>");
    }
    out.push_str("</svg><div class=\"traffic-labels\">");
    let stride = buckets.len().div_ceil(6);
    for (i, day) in buckets.keys().enumerate() {
        if (buckets.len() - 1 - i).is_multiple_of(stride) {
            let _ = write!(out, "<span>{}</span>", day.format(date_format));
        }
    }
    out.push_str("</div></div></div>");
    out.push_str(&table);
    out.push_str("</tbody></table></div></section>");
}

fn details(out: &mut String, chart: &ReportChart, data: &Value) {
    for ((title, headers), key) in chart.tables.iter().zip(["rows", "extra", "restaurants"]) {
        let _ = write!(out, r#"<section class="traffic-panel"><h2>{title}</h2>"#);
        let Some(rows) = data[key].as_array().filter(|r| !r.is_empty()) else {
            out.push_str("<p>No records in this period.</p></section>");
            continue;
        };
        out.push_str(r#"<div class="traffic-table"><table><thead><tr>"#);
        for name in *headers {
            let _ = write!(out, "<th>{name}</th>");
        }
        out.push_str("</tr></thead><tbody>");
        for row in rows {
            out.push_str("<tr>");
            for (i, col) in headers.iter().enumerate() {
                out.push_str("<td>");
                let value = &row[i];
                match *col {
                    "Last seen" => {
                        let mins = value.as_i64().unwrap_or_default().max(0);
                        let hours = (mins + 30) / 60;
                        let time = if mins < 1 {
                            "just now".into()
                        } else if mins < 60 {
                            format!("{mins}m ago")
                        } else if hours < 48 {
                            format!("{hours}h ago")
                        } else {
                            format!("{}d ago", (hours + 12) / 24)
                        };
                        out.push_str(&time);
                    }
                    "Bot" => {
                        let kind = match row[4].as_str() {
                            Some("search") => 0,
                            Some("ai") => 1,
                            Some("social") => 2,
                            _ => 3,
                        };
                        let _ = write!(
                            out,
                            r#"<i class="traffic-dot c{kind}"></i>{} <small>{}</small>"#,
                            esc(value.as_str().unwrap_or_default()),
                            chart.series[kind]
                        );
                    }
                    "Pin" if let Some(id) = row[headers.len()].as_i64() => {
                        let _ = write!(
                            out,
                            r#"<a href="/pin/{id}">{}</a>"#,
                            esc(value.as_str().unwrap_or("Untitled"))
                        );
                        places::drilldown(out, &data["geography"], id);
                    }
                    "Page"
                        if let Some(path) = value.as_str().filter(|s| {
                            s.starts_with('/')
                                && !s.starts_with("//")
                                && !s.contains(['\\', '\r', '\n', '\t'])
                        }) =>
                    {
                        let path = esc(path);
                        let _ = write!(out, r#"<a href="{path}">{path}</a>"#);
                    }
                    _ => {
                        if let Some(s) = value.as_str() {
                            out.push_str(&esc(s))
                        } else if let Some(n) = value.as_u64() {
                            out.push_str(&number(n))
                        } else {
                            out.push('—')
                        }
                    }
                }
                out.push_str("</td>");
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></div></section>");
    }
}

fn render(chart: &ReportChart, path: &str, days: i32, today: NaiveDate, data: &Value) -> String {
    let daily = data["daily"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let date = |row: &Value| row[0].as_str()?.parse::<NaiveDate>().ok();
    let first = start(today, days)
        .or_else(|| daily.first().and_then(date))
        .unwrap_or(today)
        .min(today);
    let unit = unit((today - first).num_days() + 1);
    let mut buckets = BTreeMap::new();
    let mut day = floor(first, unit);
    while day <= today {
        buckets.insert(day, [0u64; 4]);
        day = match unit {
            "month" => day + Months::new(1),
            "week" => day + Days::new(7),
            _ => day + Days::new(1),
        };
    }
    for row in daily {
        if let Some(day) = date(row)
            && let Some(values) = buckets.get_mut(&floor(day, unit))
        {
            for (i, n) in values.iter_mut().enumerate() {
                *n += count(&row[i + 1]);
            }
        }
    }
    let mut out = format!(
        r#"<p class="traffic-intro">{}</p><div class="traffic-report"><nav class="traffic-switch" aria-label="Time range">"#,
        chart.intro
    );
    for (n, label) in PERIODS {
        let current = if n == days {
            r#" aria-current="page""#
        } else {
            ""
        };
        let value = if n == 0 {
            "all".to_owned()
        } else {
            n.to_string()
        };
        let _ = write!(out, r#"<a href="?days={value}"{current}>{label}</a>"#);
    }
    out.push_str("</nav>");
    summary(path, data, days, unit, &buckets, &mut out);
    plot(&mut out, chart.metric, chart.series, unit, &buckets);
    details(&mut out, chart, data);
    places::render(&mut out, path, &data["geography"]);
    out.push_str(r#"</div><script defer src="/assets/dashboard.js"></script>"#);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods_use_utc_monday_boundaries_and_all_time_has_no_cutoff() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        assert_eq!(start(today, 30), NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(start(today, 90).unwrap().weekday(), chrono::Weekday::Mon);
        assert_eq!(start(today, 365).unwrap().weekday(), chrono::Weekday::Mon);
        assert_eq!(start(today, 0), None);
        assert_eq!(record_days(today, 30), 30);
        assert_eq!(record_days(today, 90), 94);
        assert_eq!(record_days(today, 365), 367);
        assert_eq!(record_days(today, 0), 0);
        assert_eq!(unit(732), "month");
    }

    #[test]
    fn aggregate_accounts_for_empty_days_and_escapes_visitor_input() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let data = json!({"daily":[["2026-12-29",2,3,null,5],["2026-12-30",6,2,null,2]],"people":2,
            "rows":[["<bad>",20,3,4,"ai"]],"extra":[["//external.test/page",7,2],["/example",13,2]]});
        let html = render(&chart("bots").unwrap(), "bots", 30, now, &data);
        assert!(html.contains("Bot requests<strong>20</strong>"));
        assert!(html.contains("25%</strong>"));
        assert!(html.contains("&lt;bad&gt;"));
        assert!(!html.contains(r#"href="//external.test"#));
        assert!(html.contains(r#"href="/example""#));
        assert_eq!(html.matches("<g>").count(), 30);
        assert_eq!(html.matches("aria-current=").count(), 1);
    }

    #[test]
    fn empty_reports_are_navigable_and_have_a_chart_and_table() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        for path in ["bots", "views", "ads", "clicks", "landing"] {
            let chart = chart(path).unwrap();
            for (days, _) in PERIODS {
                let html = render(&chart, path, days, now, &json!({}));
                assert_eq!(html.matches("aria-current=").count(), 1);
                assert!(html.contains("No records in this period."));
                assert!(html.contains("traffic-bars") && html.contains("traffic-periods"));
                assert!(!html.contains("NaN"));
            }
        }
    }
}
