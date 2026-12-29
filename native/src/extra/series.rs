use super::*;
use chrono::{Datelike, Duration};
use regex::Regex;
use std::collections::BTreeMap;
include!("../series_provider.rs");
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
