use super::*;
use chrono::{Datelike, Duration};
use regex::Regex;
use std::collections::BTreeMap;
const ERROR: S = S::BAD_GATEWAY;
#[derive(Default)]
struct Series {
    title: Option<String>,
    units: Option<String>,
    url: String,
    monthly: bool,
    release: Option<NaiveDate>,
    next: Option<NaiveDate>,
    points: BTreeMap<NaiveDate, f64>,
}
fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}
fn point(day: &str, raw: &str) -> Option<(NaiveDate, f64)> {
    Some((
        NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?,
        number(raw)?,
    ))
}
fn fred(text: &str, id: &str, trans: &str) -> Option<Series> {
    let units = match trans {
        "LIN" => None,
        "PC1" => Some("Percent Change from Year Ago"),
        "PCH" => Some("Percent Change"),
        "PCA" => Some("Percent Change at Annual Rate"),
        "CHG" => Some("Change"),
        "CH1" => Some("Change from Year Ago"),
        _ => return None,
    };
    let points: BTreeMap<_, _> = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (date, n) = line.split_once(',')?;
            point(date, n)
        })
        .collect();
    let mut iter = points.keys();
    let first = *iter.next()?;
    let monthly = iter.next().is_none_or(|day| (*day - first).num_days() > 10);
    Some(Series {
        points,
        units: units.map(str::to_owned),
        url: format!("https://fred.stlouisfed.org/series/{id}"),
        monthly,
        ..Default::default()
    })
}
fn epoch(text: &str, id: &str) -> Result<Option<Series>> {
    let Some((slug, metric)) = id.split_once(':') else {
        return Ok(None);
    };
    let (column, label, units) = match metric {
        "it" => ("IT power (MW)", "IT power", "MW"),
        "h100e" => ("H100 equivalents", "AI compute", "H100e"),
        "cost" => (
            "Total capital cost (2025 USD billions)",
            "Capital cost",
            "2025 USD bn",
        ),
        _ => return Ok(None),
    };
    let mut csv = csv::Reader::from_reader(text.as_bytes());
    let header = csv.headers().map_err(|_| ERROR)?;
    let index = |s: &str| header.iter().position(|h| h == s).ok_or(ERROR);
    let (name, day, value) = (index("Data center")?, index("Date")?, index(column)?);
    let slugify = Regex::new("[^a-z0-9]+").unwrap();
    let mut series = Series {
        monthly: true,
        url: format!("https://epoch.ai/data/ai-data-centers/directory/{slug}"),
        units: Some(units.into()),
        ..Default::default()
    };
    for row in csv.records() {
        let row = row.map_err(|_| ERROR)?;
        if slugify
            .replace_all(&row[name].to_ascii_lowercase(), "-")
            .trim_matches('-')
            != slug
        {
            continue;
        }
        series.title.get_or_insert_with(|| {
            format!(
                "{}: {label} (Epoch AI estimate, projections included)",
                &row[name]
            )
        });
        if let Some((d, n)) = point(&row[day], &row[value]) {
            series.points.insert(d, n);
        }
    }
    Ok(series.title.is_some().then_some(series))
}
fn ornn(data: V, id: &str) -> Result<Option<Series>> {
    let points: BTreeMap<_, _> = data["data"]
        .as_array()
        .ok_or(ERROR)?
        .iter()
        .filter_map(|v| {
            let day =
                NaiveDate::parse_from_str(v["timestamp"].as_str()?.get(..10)?, "%Y-%m-%d").ok()?;
            Some((day, v["index_value"].as_f64()?))
        })
        .collect();
    Ok((!points.is_empty()).then(|| Series {
        points,
        title: Some(format!("{id} rental price (Ornn Compute Price Index)")),
        units: Some("USD per GPU-hour".into()),
        url: format!(
            "https://data.ornn.com/home/{}",
            id.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        ),
        ..Default::default()
    }))
}
fn eia(html: &str, url: String) -> Option<Series> {
    let tr = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let td = Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").unwrap();
    let tags = Regex::new(r"(?s)<[^>]+>").unwrap();
    let clean = |s: &str| {
        tags.replace_all(s, " ")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ym = Regex::new(r"^(\d{4})[-\s]+([A-Za-z]{3})").unwrap();
    let mut points = BTreeMap::new();
    for row in tr.captures_iter(html) {
        let cells = td
            .captures_iter(&row[1])
            .map(|m| clean(&m[1]))
            .collect::<Vec<_>>();
        let Some(m) = cells.first().and_then(|s| ym.captures(s)) else {
            continue;
        };
        let Ok(base) = NaiveDate::parse_from_str(&format!("{}-{}-01", &m[1], &m[2]), "%Y-%b-%d")
        else {
            continue;
        };
        for pair in cells[1..].chunks_exact(2) {
            let Some((month, day)) = pair[0].split_once('/') else {
                continue;
            };
            let (Ok(mm), Ok(dd), Some(value)) = (
                month.parse::<u32>(),
                day.parse::<u32>(),
                number(&pair[1].replace(',', "")),
            ) else {
                continue;
            };
            let year = base.year()
                + match (base.month(), mm) {
                    (1, 12) => -1,
                    (12, 1) => 1,
                    _ => 0,
                };
            if let Some(d) = NaiveDate::from_ymd_opt(year, mm, dd) {
                points.insert(d, value);
            }
        }
    }
    if points.is_empty() {
        return None;
    }
    let text = clean(html);
    let find = |s: &str| {
        Regex::new(s)
            .unwrap()
            .captures(&text)
            .map(|m| m[1].trim().to_owned())
    };
    let date = |pat: &str| NaiveDate::parse_from_str(&find(pat)?, "%m/%d/%Y").ok();
    Some(Series {
        points,
        url,
        title: find(r"(?i)Weekly\s+([^:]{4,120}?)\s+\(").map(|s| format!("Weekly {s}")),
        units: find(
            r"(?i)\(([^()]{2,40}?(?:Barrels|Dollars|Percent|Days|Cubic Feet|Gallons)[^()]{0,20})\)",
        ),
        release: date(r"(?i)Release Date:\s*(\d{1,2}/\d{1,2}/\d{4})"),
        next: date(r"(?i)Next Release Date:\s*(\d{1,2}/\d{1,2}/\d{4})"),
        monthly: false,
    })
}
async fn load(source: &str, id: &str) -> Result<Option<Series>> {
    if id.is_empty()
        || id.len() > 100
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b':' | b'-' | b'_'))
    {
        return Ok(None);
    }
    match source {
        "fred" => {
            let (code, trans) = id.split_once(':').unwrap_or((id, "LIN"));
            let url = format!(
                "https://fred.stlouisfed.org/graph/fredgraph.csv?id={code}&transformation={}",
                trans.to_ascii_lowercase()
            );
            Ok(fred(
                &external::text(&url, 3600).await.ok_or(ERROR)?,
                code,
                trans,
            ))
        }
        "epoch" => epoch(
            &external::text(
                "https://epoch.ai/data/data_centers/data_center_timelines.csv",
                3600,
            )
            .await
            .ok_or(ERROR)?,
            id,
        ),
        "ornn" => ornn(
            external::json(
                &format!("https://data.ornn.com/api/public-index/gpu/{id}/index-history"),
                3600,
            )
            .await
            .ok_or(ERROR)?,
            id,
        ),
        "eia" => {
            let url =
                format!("https://www.eia.gov/dnav/pet/hist/LeafHandler.ashx?n=PET&s={id}&f=W");
            let text = external::text(&url, 3600).await.ok_or(ERROR)?;
            tokio::task::spawn_blocking(move || eia(&text, url))
                .await
                .map_err(db_error)
        }
        _ => Ok(None),
    }
}
fn chart(row: &V, series: Series, at: NaiveDate, today: NaiveDate) -> V {
    let full = matches!(row["source"].as_str(), Some("epoch" | "ornn"));
    let from = at
        .checked_sub_signed(Duration::days(1095))
        .unwrap_or(NaiveDate::MIN);
    let to = today.min(
        at.checked_add_signed(Duration::days(730))
            .unwrap_or(NaiveDate::MAX),
    );
    let json_point = |(day, value): (&NaiveDate, &f64)| json!({"day":day,"value":value});
    let mut visible = series
        .points
        .iter()
        .filter(|(d, _)| full || (**d >= from && **d <= to))
        .map(json_point)
        .collect::<Vec<_>>();
    if visible.is_empty() {
        visible = series
            .points
            .iter()
            .skip(series.points.len().saturating_sub(52))
            .map(json_point)
            .collect()
    }
    let marked = row["markedDay"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .filter(|d| series.points.contains_key(d))
        .or_else(|| {
            let date = if series.monthly {
                at.with_day(1)?.pred_opt()?
            } else {
                at
            };
            series.points.range(..=date).next_back().map(|(d, _)| *d)
        });
    let get = |k: &str| row[k].as_str().filter(|s| !s.is_empty());
    json!({"source":row["source"],"seriesId":row["seriesId"],"label":get("label").or(series.title.as_deref()),"units":series.units,"frequency":if series.monthly{"monthly"}else{"weekly"},"sourceUrl":get("sourceUrl").unwrap_or(&series.url),"releaseDate":series.release,"nextReleaseDate":series.next,"latest":series.points.last_key_value().map(json_point),"marked":marked.filter(|d|visible.iter().any(|p|p["day"]==d.to_string())),"markedValue":marked.and_then(|d|series.points.get(&d)),"points":visible})
}
pub(super) async fn handler(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let data=rows(&app,r#"SELECT s.source,s."seriesId",s.label,s."sourceUrl",s."markedDay", (p."utcStartDateTime" AT TIME ZONE 'UTC')::date AS day
 FROM "PinSeries" s LEFT JOIN "Pin" p ON p.id=s."pinId" AND p."utcDeletedDateTime" IS NULL WHERE s."pinId"=$1 ORDER BY s.id"#,&[&id]).await?;
    let mut out = vec![];
    for row in data {
        let day = row["day"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or(MISSING)?;
        if let Some(series) = load(
            row["source"].as_str().ok_or(ERROR)?,
            row["seriesId"].as_str().ok_or(ERROR)?,
        )
        .await?
        {
            out.push(chart(&row, series, day, Utc::now().date_naive()))
        }
    }
    if out.is_empty() {
        return Ok(S::NO_CONTENT.into_response());
    }
    Ok(([("cache-control", "public, max-age=3600")], Json(out)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monthly_marks_only_completed_months() {
        let s = fred(
            "day,n\n2026-02-01,5\n2026-03-01,7\n2026-04-01,.",
            "ABC",
            "PC1",
        )
        .unwrap();
        let d = "2026-03-31".parse().unwrap();
        assert_eq!(
            chart(&json!({"source":"fred"}), s, d, d)["marked"],
            "2026-02-01"
        );
    }
    #[test]
    fn provider_formats() {
        let e = eia(
            "<tr><td>2025-Dec</td><td>01/02</td><td>12,000</td></tr>",
            String::new(),
        )
        .unwrap();
        assert_eq!(
            e.points.first_key_value().unwrap().0.to_string(),
            "2026-01-02"
        );
        let cols = "Date,Data center,IT power (MW)\n2026-01-01,\"A, B\",100";
        assert_eq!(epoch(cols, "a-b:it").unwrap().unwrap().points.len(), 1);
        let h=ornn(json!({"data":[{"timestamp":"2026-01-01T10:00Z","index_value":2},{"timestamp":"2026-01-01T20:00Z","index_value":4}]}),"H100").unwrap().unwrap();
        assert_eq!(h.points.values().next(), Some(&4.))
    }
}
