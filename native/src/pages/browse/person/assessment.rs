use super::*;

// Distribution is reported separately. The five remaining criteria define
// each assessment, and a missing score carries no weight in the mean.
const CRITERIA: [(&str, &str); 5] = [
    ("efficiency", "Efficiency"),
    ("externalities", "Externalities"),
    ("growth", "Growth"),
    ("fiscal", "Fiscal sustainability"),
    ("distortion", "Distortion"),
];

fn criterion(impact: &Value, key: &str) -> Option<f64> {
    impact["scores"][key]
        .as_f64()
        .filter(|n| (-2.0..=2.0).contains(n))
}

fn score(impact: &Value) -> Option<f64> {
    let mut count = 0;
    let mut sum = 0.;
    for (key, _) in CRITERIA {
        if let Some(n) = criterion(impact, key) {
            count += 1;
            sum += n;
        }
    }
    (count > 0).then(|| sum / f64::from(count))
}

pub(super) fn contribution(out: &mut String, impact: &Value) {
    let Some(mean) = score(impact) else { return };
    let contested = if impact["contested"] == true {
        " · Contested"
    } else {
        ""
    };
    let confidence = esc(field(impact, "confidence"));
    let _ = write!(
        out,
        r#"<details class="contribution-impact"><summary>{mean:+.1} · Impact · {confidence} confidence{contested}</summary><dl>"#
    );
    for (key, label) in CRITERIA
        .into_iter()
        .chain([("distribution", "Distribution (shown separately)")])
    {
        if let Some(value) = criterion(impact, key) {
            let _ = write!(out, "<div><dt>{label}</dt><dd>{value:+.1}</dd></div>");
        }
    }
    out.push_str("</dl>");
    let note = joined(impact, &["basis", "assessedDate"]);
    if !note.is_empty() {
        let _ = write!(out, "<p>{note}</p>");
    }
    out.push_str(&link(field(impact, "evidenceUrl"), "Impact evidence"));
    out.push_str("</details>");
}

pub(super) fn overall(rows: &[Value]) -> String {
    let mut assessed = 0;
    let mut contested = 0;
    let (mut low, mut high) = (2.0_f64, -2.0_f64);
    let (mut weighted, mut weights) = (0., 0.);
    for row in rows {
        let impact = &row["impact"];
        let Some(n) = score(impact) else { continue };
        let confidence = match field(impact, "confidence") {
            "high" => 1.,
            "medium" => 0.6,
            _ => 0.3,
        };
        let importance = row["importance"].as_f64().unwrap_or(3.).clamp(1., 5.);
        let weight = (6. - importance) * confidence;
        low = low.min(n);
        high = high.max(n);
        assessed += 1;
        if impact["contested"] == true {
            contested += 1;
        }
        weighted += n * weight;
        weights += weight;
    }
    if assessed < 5 {
        return String::new();
    }
    let mean = weighted / weights;
    let label = if mean <= -1.2 {
        "Harmful"
    } else if mean <= -0.4 {
        "Leaning harmful"
    } else if mean < 0.4 {
        "Mixed"
    } else if mean < 1.2 {
        "Leaning beneficial"
    } else {
        "Beneficial"
    };
    let total = rows.len();
    let pos = |v: f64| 2. + (v + 2.) * 99.;
    format!(
        r#"<div class="person-impact"><h3>Documented impact · {label} ({mean:+.2})</h3>
        <svg viewBox="0 0 400 14" role="img" aria-label="Weighted impact {mean:+.2}, range {low:+.1} to {high:+.1}">
        <path d="M2 7H398" stroke="var(--line)" stroke-width="6"/>
        <path d="M{} 7H{}" stroke="var(--accent)" stroke-width="6" stroke-linecap="round"/>
        <path d="M{} 1v12" stroke="currentColor" stroke-width="4"/></svg>
        <div><span>Harmful (−2)</span><span>Beneficial (+2)</span></div>
        <p>{assessed} of {total} assessed · {contested} contested · Range {low:+.1} to {high:+.1}</p>
        <small>The average weights each contribution by its importance and the confidence of the evidence. Distribution is shown separately.</small>
        </div>"#,
        pos(low),
        pos(high),
        pos(mean)
    )
}

pub(super) fn review(profile: &Value) -> String {
    let Some(checked) = profile["mattersCheckedDate"]
        .as_str()
        .and_then(|d| d.parse::<NaiveDate>().ok())
    else {
        return String::new();
    };
    let mut findings = 0;
    let mut open = 0;
    let matters = items(profile, "matters");
    for row in matters {
        match field(row, "status") {
            "convicted" | "pleaded-guilty" | "found-liable" | "sanctioned" | "findings-issued"
            | "settled" | "pardoned" => findings += 1,
            "investigated" | "charged" => open += 1,
            _ => {}
        }
    }
    if matters.is_empty() {
        return format!("<p>Reviewed {checked} · No matters documented.</p>");
    }
    let resolved = matters.len() - findings - open;
    format!(
        "<p>Reviewed {checked} · Findings or settlements {findings} · Open {open} · Other resolutions {resolved}</p>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_displays_distribution_without_counting_it() {
        let impact = json!({"confidence":"high","scores":{"growth":1.5,"fiscal":0.5,"distribution":-2},"evidenceUrl":"https://example.org/review","basis":"A < B","contested":true});
        let mut s = String::new();
        contribution(&mut s, &impact);
        assert!(
            s.contains("+1.0 · Impact")
                && s.contains("-2.0")
                && s.contains("A &lt; B")
                && s.contains("https://example.org/review")
        );
        assert_eq!(score(&json!({"scores":{"distribution":1.5}})), None);
        let mut rows = vec![json!({"impact":impact,"importance":5}); 4];
        assert!(overall(&rows).is_empty());
        rows.push(
            json!({"importance":1,"impact":{"confidence":"medium","scores":{"efficiency":-2}}}),
        );
        let s = overall(&rows);
        assert!(s.contains("Mixed (-0.29)") && s.contains("5 of 5 assessed · 4 contested"));
    }

    #[test]
    fn missing_review_does_not_imply_a_clean_record() {
        assert!(review(&Value::Null).is_empty());
        assert!(
            review(&json!({"mattersCheckedDate":"2025-03-01"})).contains("No matters documented")
        );
        let html = review(
            &json!({"mattersCheckedDate":"2025-03-01","matters":[{"status":"charged"},{"status":"dismissed"},{"status":"convicted"}]}),
        );
        assert!(html.contains("Findings or settlements 1 · Open 1 · Other resolutions 1"));
    }
}
