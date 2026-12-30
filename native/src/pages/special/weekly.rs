use super::*;
use std::fmt::Write;

// Use each pick's week, including weekend projections for the following Monday.
// Keep the initial HTML independent of third-party price lookups.
pub(super) const PICKS: &str = r#"SELECT row_to_json(pick) FROM (
    SELECT p.side, p.symbol, p.name, p."weekOf", p.rationale, p.evidence,
           p."utcGeneratedDateTime" AS "generatedAt", f."utcCreatedDateTime" AS "predictedAt",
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

fn prediction_date(pick: &Value) -> String {
    let stamp = field(pick, "predictedAt");
    if pick["predicted"].is_number()
        && let Ok(date) = DateTime::parse_from_rfc3339(stamp)
    {
        let date = date.with_timezone(&Utc);
        return format!(
            r#"<time datetime="{}" title="{}">Predicted {}</time>"#,
            esc(stamp),
            date.format("%b %-d, %H:%M UTC"),
            date.format("%b %-d")
        );
    }
    "<time></time>".to_owned()
}

fn revision(pick: &Value) -> String {
    if pick["revised"].is_number()
        && let Ok(date) = DateTime::parse_from_rfc3339(field(pick, "updated"))
    {
        return format!(
            "Updated prediction {}: {}",
            date.with_timezone(&Utc).format("%b %-d, %H:%M UTC"),
            percent(&pick["revised"])
        );
    }
    String::new()
}

// Keep two slots for the public picks. The refresh can fill an initially
// empty panel without rebuilding its ticker links or a separate JS template.
fn slot(out: &mut String, pick: &Value) {
    let side = if field(pick, "side") == "bearish" {
        "bearish"
    } else {
        "bullish"
    };
    let hidden = if pick.is_null() { " hidden" } else { "" };
    let symbol = field(pick, "symbol");
    let revision = revision(pick);
    let reason = field(pick, "reason").trim();
    let tooltip = [revision.as_str(), reason]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = write!(
        out,
        r#"<div class="weekly-pick" data-side="{side}"{hidden}>
      <div class="weekly-mobile-date">{}</div>
      <div class="weekly-quote">
        <h3>Top {side}</h3>
        <a data-trade-ticker="{}" href="/search?q=ticker%3A{}">{}</a>
        <span class="weekly-name">{}</span>
        <a class="weekly-interest" target="_blank" rel="noopener noreferrer" hidden>
          <svg width="56" height="16" viewBox="0 0 56 16" role="img"><polyline fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/><circle r="1.75" fill="currentColor"/></svg>
        </a>
        <span class="weekly-move" dir="ltr" title="Week of {} · Original forecast / actual move so far">This week <span class="weekly-values" title="{}">{} / —</span></span>
      </div>
      <time class="weekly-revision" datetime="{}">{}</time>
      <p class="weekly-news">{}</p>
      <p class="weekly-evidence">"#,
        prediction_date(pick),
        esc(symbol),
        component(symbol),
        esc(symbol),
        esc(field(pick, "name")),
        esc(field(pick, "weekOf")),
        esc(&tooltip),
        percent(&pick["predicted"]),
        esc(field(pick, "updated")),
        esc(&revision),
        esc(field(pick, "rationale"))
    );
    let mut separator = "";
    for evidence in items(pick, "evidence") {
        if let Some(id) = evidence["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|id| *id > 0)
        {
            let title = field(evidence, "title").trim();
            let label = if title.is_empty() {
                format!("#{id}")
            } else {
                esc(title)
            };
            let _ = write!(
                out,
                r#"{separator}<a href="{}">{label}</a>"#,
                pin_path(id, title)
            );
            separator = " · ";
        }
    }
    out.push_str("</p></div>");
}

pub(super) fn panel(out: &mut String, picks: impl Iterator<Item = Value>) {
    let mut picks = picks.take(2).collect::<Vec<_>>();
    picks.sort_by_key(|p| field(p, "side") == "bearish");
    let first = picks.first().unwrap_or(&Value::Null);
    let second = picks.get(1).unwrap_or(&Value::Null);
    let hidden = if picks.is_empty() { " hidden" } else { "" };
    let _ = write!(
        out,
        r#"<section id="weekly-outlook"{hidden} aria-labelledby="weekly-heading">
      <div class="weekly-heading">
        <div><h2 id="weekly-heading">This week's outlook</h2>{}</div>
        <div>{}</div>
      </div><div class="weekly-list">"#,
        prediction_date(first),
        prediction_date(second)
    );
    slot(out, first);
    slot(out, second);
    out.push_str(r#"</div><div class="weekly-note"><p>These projections use public news, price and volume data. They are not investment advice. "#);
    let updated = picks
        .iter()
        .filter_map(|p| DateTime::parse_from_rfc3339(field(p, "generatedAt")).ok())
        .max();
    if let Some(updated) = updated {
        let _ = write!(
            out,
            r#"<time datetime="{}">Updated {}.</time>"#,
            updated.to_rfc3339(),
            updated.with_timezone(&Utc).format("%b %-d, %H:%M UTC")
        );
    } else {
        out.push_str("<time></time>");
    }
    let _ = write!(
        out,
        r#"</p><a href="/trades/outlook">Past weeks</a></div></section><script defer src="/assets/weekly-outlook.js?v={}"></script>"#,
        super::super::asset_version()
    );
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
    #[test]
    fn picks_share_one_surface_bullish_first_with_independent_dates() {
        let mut html = String::new();
        panel(&mut html,[
            json!({"side":"bearish","symbol":"ABC","weekOf":"2026-12-28","predicted":-1.5,"predictedAt":"2026-12-23T17:05:00Z","generatedAt":"2026-12-25T14:10:00Z"}),
            json!({"side":"bullish","symbol":"XYZ","weekOf":"2026-12-28","predicted":4,"predictedAt":"2026-12-24T17:05:00Z","generatedAt":"2026-12-25T13:10:00Z","evidence":[{"pinId":12,"title":"The launch"},{"pinId":13,"title":""},{"pinId":-4,"title":"invalid"}]})
        ].into_iter());
        assert!(html.find("Top bullish").unwrap() < html.find("Top bearish").unwrap());
        assert!(html.contains("Predicted Dec 24") && html.contains("Predicted Dec 23"));
        assert!(html.contains("Updated Dec 25, 14:10 UTC."));
        assert!(html.contains("/search?q=ticker%3AXYZ") && html.contains("/trades/outlook"));
        assert!(
            html.contains("/pin/12/the-launch")
                && html.contains("#13")
                && !html.contains("invalid")
        );
        assert!(html.contains("/assets/weekly-outlook.js?v="));
    }

    #[test]
    fn invalid_dates_and_supplied_markup_do_not_break_the_panel() {
        let mut html = String::new();
        panel(
            &mut html,
            std::iter::once(json!({
               "side":"bearish","symbol":"a&b","name":"<img src=x>","reason":"\" onclick=\"alert()",
               "predicted":2.75,"predictedAt":"invalid","revised":2.5,"updated":"broken","generatedAt":"?"
            })),
        );
        assert!(html.contains("a&amp;b") && html.contains("+2.75% / —"));
        assert!(
            !html.contains("Updated prediction")
                && !html.contains("<img src=x>")
                && !html.contains("\" onclick=\"")
        );
    }
}
