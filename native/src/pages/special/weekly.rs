use super::*;
use std::fmt::Write;

// Use each pick's week, including weekend projections for the following Monday.
// Keep the initial HTML independent of third-party price lookups.
pub(super) const PICKS: &str = r#"SELECT row_to_json(pick) FROM (
    SELECT p.side, p.symbol, p.name, p."weekOf", p.rationale, p.evidence,
           f."predictedPct" AS predicted, f."latestPredictedPct" AS revised,
           f."utcGeneratedDateTime" AS updated, f.reason
    FROM "StockOutlook" p LEFT JOIN "StockWeekForecast" f
        ON f.symbol=p.symbol AND f."weekOf"=p."weekOf"
    ORDER BY p.side DESC
) pick"#;

pub(super) async fn script() -> Response {
    asset("text/javascript; charset=utf-8", include_str!("weekly.js"))
}

fn percent(value: &Value) -> String {
    match value.as_f64() {
        None => "—".to_string(),
        Some(0.) => "0%".to_string(),
        Some(n) => format!(
            "{}%",
            format!("{n:+.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
        ),
    }
}

pub(super) fn panel(out: &mut String, picks: impl Iterator<Item = Value>) {
    let mut picks = picks.peekable();
    out.push_str(if picks.peek().is_some() {
        r#"<section id="weekly-outlook">"#
    } else {
        r#"<section id="weekly-outlook" hidden>"#
    });
    out.push_str("<h2>Weekly stock outlook</h2><p>Original forecast / actual move so far. These projections are not investment advice.</p><div>");
    for p in picks {
        let _ = write!(
            out,
            r#"<article><h3>{} · {} {} · Week of {}</h3><p title="{}">{} / —</p>"#,
            esc(field(&p, "side")),
            esc(field(&p, "symbol")),
            esc(field(&p, "name")),
            esc(field(&p, "weekOf")),
            esc(field(&p, "reason")),
            percent(&p["predicted"])
        );
        if p["revised"].is_number()
            && let Ok(date) = DateTime::parse_from_rfc3339(field(&p, "updated"))
        {
            let _ = write!(
                out,
                "<p>Updated prediction {}: {}</p>",
                date.with_timezone(&Utc).format("%b %-d, %H:%M UTC"),
                percent(&p["revised"])
            );
        }
        let _ = write!(out, "<p>{}</p>", esc(field(&p, "rationale")));
        for evidence in items(&p, "evidence") {
            if let Some(id) = evidence["pinId"].as_i64().filter(|id| *id > 0) {
                let _ = write!(
                    out,
                    r#"<a href="/pin/{id}">{}</a> "#,
                    esc(field(evidence, "title"))
                );
            }
        }
        out.push_str("</article>");
    }
    out.push_str(r#"</div></section><script defer src="/assets/weekly-outlook.js"></script>"#);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_locked_forecast_and_shows_fractional_revision() {
        let mut html = String::new();
        panel(
            &mut html,
            std::iter::once(
                json!({"side":"bearish","symbol":"NKE","weekOf":"2026-12-28","predicted":-2,"revised":-0.5,"updated":"2026-12-28T15:33:53+00:00","rationale":"<script>alert(1)</script>","evidence":[{"pinId":8,"title":"Source"}]}),
            ),
        );
        assert!(html.contains("-2% / —"));
        assert!(html.contains("Updated prediction Dec 28, 15:33 UTC: -0.5%"));
        assert!(html.contains("/pin/8"));
        assert!(!html.contains("<script>alert"));
    }

    #[test]
    fn empty_panel_stays_hidden_until_data_arrives() {
        let mut html = String::new();
        panel(&mut html, std::iter::empty());
        assert!(html.contains(r#"id="weekly-outlook" hidden"#));
        assert!(html.contains("/assets/weekly-outlook.js"));
    }

    #[test]
    fn no_revision_until_saved() {
        let mut html = String::new();
        panel(
            &mut html,
            std::iter::once(json!({"predicted":0,"updated":"2026-12-28T15:33:53Z"})),
        );
        assert!(html.contains("0% / —"));
        assert!(!html.contains("Updated prediction"));
        assert_eq!(percent(&json!(2.05)), "+2.05%");
        assert_eq!(percent(&Value::Null), "—");
    }
}
