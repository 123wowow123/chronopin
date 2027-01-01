use super::*;
mod capacity;
pub(in crate::pages) use capacity::placement;

// Count distinct, published metrics. Old profiles used a display label instead of a key.
const METRICS: &[(&str, &str)] = &[
    ("investment", "Investment"),
    ("employment", "Employment"),
    ("floorArea", "Building size"),
    ("siteArea", "Site size"),
    ("capacity", "Production capacity"),
    ("timeline", "Production target"),
    ("stage", "Project stage"),
    ("products", "Products and processes"),
];
const STAGES: &[(&str, &str)] = &[
    ("announced", "Announced"),
    ("construction", "Under construction"),
    ("commissioning", "Commissioning"),
    ("production", "Commercial production"),
];
fn key(metric: &Value) -> &str {
    let key = field(metric, "key");
    if !key.is_empty() {
        return key;
    }
    match field(metric, "label").trim().to_lowercase().as_str() {
        "site investment" | "q&t project investment" => "investment",
        "permanent jobs" | "operating workforce" => "employment",
        "floor area" => "floorArea",
        "site area" => "siteArea",
        "capacity target" | "design capacity" => "capacity",
        "module targets"
        | "readiness targets"
        | "production target"
        | "completion target"
        | "commercial shipments"
        | "commissioning milestone" => "timeline",
        "production scope" => "products",
        _ => "",
    }
}
fn evidence(out: &mut String, item: &Value) {
    let url = field(item, "url");
    if !safe_url(url) {
        return;
    }
    let name = item["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Source");
    let _ = write!(
        out,
        r#"<details class="pi-source"><summary>Source</summary>{} <time>{}</time>"#,
        link(url, name),
        esc(field(item, "publishedDate"))
    );
    if !field(item, "quote").is_empty() {
        let _ = write!(
            out,
            "<blockquote>{}</blockquote>",
            esc(field(item, "quote"))
        );
    }
    out.push_str("</details>");
}
fn badge(out: &mut String, basis: &str) {
    let tone = if matches!(basis, "demonstrated" | "sourced" | "result") {
        "known"
    } else {
        ""
    };
    let _ = write!(
        out,
        r#"<span class="pi-basis {tone}">{}</span>"#,
        esc(&label(basis))
    );
}
fn metric(out: &mut String, title: &str, item: &Value) {
    let _ = write!(out, r#"<div class="pi-metric"><dt>{title} "#);
    badge(out, field(item, "basis"));
    let _ = write!(out, "</dt><dd>{}", esc(field(item, "value")));
    evidence(out, &item["source"]);
    if !items(item, "breakdown").is_empty() {
        out.push_str(
            r#"<details class="pi-breakdown"><summary>How this estimate was built</summary><ol>"#,
        );
        for line in items(item, "breakdown") {
            let _ = write!(out, "<li><b>{}</b> ", esc(field(line, "label")));
            badge(out, field(line, "kind"));
            let _ = write!(
                out,
                "<p>{}</p><small>{}</small>",
                esc(field(line, "value")),
                esc(field(line, "note"))
            );
            evidence(out, &line["source"]);
            out.push_str("</li>");
        }
        out.push_str("</ol></details>");
    }
    out.push_str("</dd></div>");
}
fn milestones(out: &mut String, rows: &[Value]) {
    for row in rows {
        let basis = field(row, "basis");
        let tone = if basis == "demonstrated" { "known" } else { "" };
        let _ = write!(
            out,
            r#"<li class="pi-event {tone}"><b>{}</b> "#,
            esc(field(row, "date"))
        );
        badge(out, basis);
        let _ = write!(out, "<p>{}</p>", esc(field(row, "label")));
        evidence(out, &row["source"]);
        out.push_str("</li>");
    }
}
fn more(out: &mut String, rows: &[Value], title: &str) {
    if rows.is_empty() {
        return;
    }
    let _ = write!(
        out,
        "<li><details><summary>Show {} {title}</summary><ol>",
        rows.len()
    );
    milestones(out, rows);
    out.push_str("</ol></details></li>");
}
fn timeline(out: &mut String, rows: &[Value]) {
    if rows.is_empty() {
        return;
    }
    // Preserve imprecise source dates, and center the four visible rows on the
    // latest demonstrated milestone rather than guessing completion from dates.
    let start = rows
        .iter()
        .rposition(|v| v["basis"] == "demonstrated")
        .unwrap_or_default()
        .min(rows.len().saturating_sub(4));
    let end = (start + 4).min(rows.len());
    out.push_str(r#"<h3>Project timeline</h3><ol class="pi-history">"#);
    more(out, &rows[..start], "earlier");
    milestones(out, &rows[start..end]);
    more(out, &rows[end..], "more");
    out.push_str("</ol>");
}
pub(super) fn render(out: &mut String, profile: &Value) {
    let metrics = METRICS
        .iter()
        .filter_map(|(k, title)| {
            items(profile, "metrics")
                .iter()
                .find(|row| {
                    key(row) == *k
                        && !field(row, "value").trim().is_empty()
                        && safe_url(field(&row["source"], "url"))
                        && field(&row["source"], "url").starts_with("https://")
                })
                .map(|row| (*title, row))
        })
        .collect::<Vec<_>>();
    let status = field(profile, "status");
    let name = STAGES.iter().find(|(k, _)| *k == status).map_or(
        if status == "offline" {
            "Offline"
        } else {
            "Unreported"
        },
        |(_, title)| *title,
    );
    let subtitle = format!(
        r#"<div class="pi-head"><strong>{name}</strong><span class="pi-caption">{} · Checked {}</span></div>"#,
        esc(field(profile, "sector")),
        esc(field(profile, "assessmentDate"))
    );
    if metrics.len() >= 3 {
        let _ = write!(
            out,
            r#"<section class="pin-insight factory-profile" data-buildout><h2>Factory buildout</h2><div class="insight">{subtitle}<ol class="pi-stages" aria-label="Project stage">"#
        );
        for (key, title) in STAGES {
            let current = if status == *key {
                r#" aria-current="step""#
            } else {
                ""
            };
            let _ = write!(out, "<li{current}>{title}</li>");
        }
        out.push_str(r#"</ol><p class="stage-note">Only the reported stage is highlighted. Figures and dates retain their planned or demonstrated status.</p><dl class="pi-metrics">"#);
        for (title, row) in metrics {
            metric(out, title, row);
        }
        out.push_str("</dl>");
        capacity::render(out, items(profile, "capacityPoints"));
        timeline(out, items(profile, "milestones"));
        out.push_str("</div></section>");
    }
    let mut scores = json!({});
    let mut count = 0;
    for &axis in axes("factory") {
        if let Some(n) = profile["axes"][axis]["score"]
            .as_f64()
            .filter(|n| (0.0..=5.).contains(n) && (*n * 2.).fract() == 0.)
        {
            scores[axis] = json!(n);
            count += 1;
        }
    }
    if count < 3 {
        return;
    }
    let _ = write!(
        out,
        r#"<section class="pin-insight factory-profile"><h2>Factory capability</h2><div class="insight">{subtitle}"#
    );
    if let Some(year) = profile["rubricYear"].as_i64() {
        let _ = write!(out, r#"<div class="pi-caption">{year} criteria</div>"#);
    }
    radar(out, "factory", &scores);
    out.push_str(r#"<p class="rubric-note">Editorial scores out of 5 within the stated sector. A planned capability may still be unproven. Missing evidence is shown as n/a.</p><dl class="rubric-scores">"#);
    for &axis in axes("factory") {
        let basis = match field(&profile["axes"][axis], "basis") {
            "planned" => "Planned",
            "demonstrated" => "Demonstrated",
            _ => "Unknown",
        };
        let score = scores[axis]
            .as_f64()
            .map_or_else(|| "n/a".to_owned(), |v| format!("{v}/5"));
        let _ = write!(
            out,
            "<div><dt>{}</dt><dd>{score} · {basis}</dd></div>",
            esc(&label(axis))
        );
    }
    out.push_str("</dl><details><summary>Evidence and research gaps</summary>");
    for &axis in axes("factory") {
        let row = &profile["axes"][axis];
        let _ = write!(out, "<h3>{}</h3>", esc(&label(axis)));
        badge(out, field(row, "basis"));
        let _ = write!(out, "<p>{}</p>", esc(field(row, "reasoning")));
        let benchmark = &row["benchmark"];
        if let Some(desc) = benchmark["description"].as_str() {
            let _ = write!(out, "<p>{}</p>", esc(desc));
        }
        for src in items(row, "sources")
            .iter()
            .chain(items(benchmark, "sources"))
        {
            evidence(out, src);
        }
    }
    out.push_str("</details></div></section>");
}

#[test]
fn sourced_buildout_uses_distinct_fields_and_keeps_uncertain_dates() {
    let metric = |key: &str| json!({"key":key,"value":"<test>","basis":"planned","source":{"url":"https://example.org/","quote":"A & B"}});
    let mut profile = json!({"status":"construction","axes":{"scale":{"score":2},"technical":{"score":3}},"metrics":[metric("investment"),metric("capacity"),metric("capacity")]});
    let mut page = String::new();
    render(&mut page, &profile);
    assert!(page.is_empty());
    profile["metrics"][2] = metric("siteArea");
    profile["milestones"] = json!([{"label":"1"},{"label":"2"},{"date":"Fall 2027","basis":"demonstrated"},{},{},{},{}]);
    render(&mut page, &profile);
    assert!(
        page.contains(r#"<h2>Factory buildout</h2><div class="insight">"#)
            && page.contains("Only the reported stage")
            && page.contains("Under construction")
            && page.contains("Fall 2027")
            && page.contains("Show 2 earlier")
            && page.contains("Show 1 more")
    );
    assert!(
        page.contains("&lt;test&gt;")
            && page.contains("A &amp; B")
            && !page.contains("Factory capability")
    );
    assert_eq!(page.matches("aria-current").count(), 1);
    profile["axes"]["workforce"] = json!({"score":4});
    render(&mut page, &profile);
    assert!(page.contains("Factory capability"));
    assert!(page.contains("4/5 · Unknown") && page.contains("n/a · Unknown"));
}
