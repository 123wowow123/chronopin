use super::*;
use chrono::{Datelike, NaiveDate};

// Keep the original precision in labels. A year-only target is a deadline,
// whereas a month or quarter begins at its first day.
pub(in crate::pages) fn placement(text: &str) -> Option<NaiveDate> {
    let text = text.trim();
    let normalized = text.replace(',', ", ");
    let text = normalized.as_str();
    if let Ok(day) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(day);
    }
    let (period, year) = text.rsplit_once(char::is_whitespace).unwrap_or(("", text));
    if year.len() != 4 || !year.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year = year.parse().ok()?;
    let period = period.trim().to_ascii_lowercase();
    let (month, day) = match period.as_str() {
        "" => (12, 31),
        "q1" => (1, 1),
        "q2" => (4, 1),
        "q3" => (7, 1),
        "q4" | "late" => (10, 1),
        _ => {
            let (month, day) = match period.split_once(char::is_whitespace) {
                Some((name, day)) => (name, day.trim().strip_suffix(',')?.parse().ok()?),
                None => (period.as_str(), 1),
            };
            let month = month.trim_end_matches('.');
            let month = if month == "sept" { "sep" } else { month };
            let month = month.parse::<chrono::Month>().ok()?.number_from_month();
            (month, day)
        }
    };
    NaiveDate::from_ymd_opt(year, month, day)
}

fn power(mw: f64) -> String {
    if mw >= 1000. {
        let gw = format!("{:.2}", mw / 1000.);
        format!("{} GW", gw.trim_end_matches('0').trim_end_matches('.'))
    } else {
        format!("{} MW", mw.round())
    }
}

pub(super) fn render(out: &mut String, points: &[Value]) {
    let mut readings = points
        .iter()
        .filter_map(|p| {
            let day = placement(field(p, "date"))?;
            let mw = p["mw"].as_f64().filter(|n| n.is_finite() && *n >= 0.)?;
            Some((day, mw, p))
        })
        .collect::<Vec<_>>();
    if readings.len() < 2 {
        return;
    }
    readings.sort_by_key(|r| r.0);
    let first = readings[0].0;
    let last = readings[readings.len() - 1].0;
    let span = ((last - first).num_days() as f64).max(365.25 / 12.);
    let max = readings.iter().map(|r| r.1).fold(1., f64::max);
    let order = 10_f64.powf(max.log10().floor());
    let top = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .map(|scale| scale * order)
        .find(|v| *v >= max)
        .unwrap_or(max);
    let x = |date: NaiveDate| 55. + 530. * (date - first).num_days() as f64 / span;
    let y = |mw: f64| 164. - mw / top * 152.;
    let description = readings
        .iter()
        .map(|(_, mw, p)| format!("{} {}", field(p, "date"), power(*mw)))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = write!(
        out,
        r#"<h3>Capacity over time</h3><svg class="pi-capacity" viewBox="0 0 600 190" role="img" aria-label="Capacity over time: {}">"#,
        esc(&description)
    );
    for mw in [0., top / 2., top] {
        let row = y(mw);
        let label = if mw == 0. { "0".to_owned() } else { power(mw) };
        let _ = write!(
            out,
            r#"<line x1="55" x2="585" y1="{row}" y2="{row}"/><text x="49" y="{}" text-anchor="end">{label}</text>"#,
            row + 3.
        );
    }
    let years = (first.year() + 1..=last.year())
        .filter_map(|year| NaiveDate::from_ymd_opt(year, 1, 1))
        .take_while(|day| *day < last)
        .collect::<Vec<_>>();
    for year in years.iter().step_by(years.len().div_ceil(5).max(1)) {
        let _ = write!(
            out,
            r#"<text x="{:.2}" y="182" text-anchor="middle">{}</text>"#,
            x(*year),
            year.year()
        );
    }
    // Hold each reported value until the next reading. Only the segment
    // ending at a target is dashed, regardless of the current date.
    for pair in readings.windows(2) {
        let (previous, level, _) = pair[0];
        let (date, mw, p) = pair[1];
        let dash = if p["basis"] == "planned" {
            r#" stroke-dasharray="5 4""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<path d="M{:.2} {:.2}H{:.2}V{:.2}"{dash}/>"#,
            x(previous),
            y(level),
            x(date),
            y(mw)
        );
    }
    for &(date, mw, p) in &readings {
        let fill = if p["basis"] == "demonstrated" {
            "var(--link)"
        } else {
            "var(--panel)"
        };
        let _ = write!(
            out,
            r#"<circle cx="{:.2}" cy="{:.2}" r="4.5" fill="{fill}"><title>{}: {} ({}) {}</title></circle>"#,
            x(date),
            y(mw),
            esc(field(p, "date")),
            power(mw),
            esc(&label(field(p, "basis"))),
            esc(field(p, "label"))
        );
    }
    out.push_str(r#"</svg><ol class="pi-readings">"#);
    for (_, mw, p) in readings {
        let _ = write!(
            out,
            r#"<li><div class="pi-head"><span><b>{}</b> · {}</span><strong>{}</strong></div>"#,
            esc(field(p, "date")),
            esc(field(p, "label")),
            power(mw)
        );
        evidence(out, &p["source"]);
        out.push_str("</li>");
    }
    out.push_str("</ol>");
}

#[test]
fn preserve_capacity_date_precision_and_forecasts() {
    for (date, iso) in [
        ("late 2025", "2025-10-01"),
        ("Q3 2027", "2027-07-01"),
        ("2028", "2028-12-31"),
        ("October 2025", "2025-10-01"),
        ("Oct. 4, 2025", "2025-10-04"),
        ("Sept. 9,2025", "2025-09-09"),
    ] {
        assert_eq!(placement(date).unwrap().to_string(), iso);
    }
    assert!(placement("early 2028").is_none());
    assert!(placement("2027-02-29").is_none());
    assert_eq!(power(10000.), "10 GW");
    let rows = [
        json!({"date":"2027","mw":1250,"basis":"planned","label":"Target <site>","source":{"url":"https://example.org/project"}}),
        json!({"date":"early 2028","mw":3000}),
        json!({"date":"2024-01-01","mw":0,"basis":"demonstrated"}),
        json!({"date":"Q1 2025","mw":500,"basis":"demonstrated"}),
    ];
    let mut html = String::new();
    render(&mut html, &rows[..2]);
    assert!(html.is_empty());
    render(&mut html, &rows);
    assert!(html.contains("2024-01-01 0 MW, Q1 2025 500 MW, 2027 1.25 GW"));
    assert_eq!(html.matches("<circle").count(), 3);
    assert_eq!(html.matches("stroke-dasharray").count(), 1);
    assert_eq!(html.matches("<path").count(), 2);
    assert!(html.contains("Target &lt;site&gt;") && html.contains("https://example.org/project"));
}
