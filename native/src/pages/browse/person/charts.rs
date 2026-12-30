use super::*;

const AXES: [(&str, &str, &str); 8] = [
    (
        "education",
        "Education",
        "Highest recorded qualification, from secondary school to a doctorate.",
    ),
    (
        "wealth",
        "Wealth",
        "Income or wealth relative to the national thresholds of the time.",
    ),
    (
        "position",
        "Position",
        "Scope of the role, from entry level to leading a major institution or country.",
    ),
    (
        "standing",
        "Public standing",
        "Approval or favorability in published polls.",
    ),
    (
        "health",
        "Health",
        "Health described in published examinations or disclosures. Higher scores indicate fewer documented concerns.",
    ),
    (
        "misconduct",
        "Misconduct",
        "Documented findings and open matters. Higher scores indicate more documented misconduct.",
    ),
    (
        "social",
        "Social good",
        "Documented effects on health, safety, education, rights and the environment.",
    ),
    (
        "economic",
        "Economic good",
        "Documented effects on efficiency, growth and fiscal sustainability.",
    ),
];

fn score(entry: &Value) -> Option<f64> {
    entry["score"].as_f64().filter(|s| (0.0..=5.0).contains(s))
}

fn label(row: &Value) -> String {
    let name = field(row, "label");
    let name = if name.is_empty() { "Overview" } else { name };
    match (row["startYear"].as_i64(), row["endYear"].as_i64()) {
        (Some(a), Some(b)) if a == b => format!("{name} ({a})"),
        (Some(a), Some(b)) => format!("{name} ({a}–{b})"),
        (Some(a), None) => format!("{name} ({a}–)"),
        (None, Some(b)) => format!("{name} (–{b})"),
        _ => name.to_owned(),
    }
}

// Use the most recent evidence per axis if no phase has enough evidence
// to stand alone. An absent score must never become zero.
pub(super) fn prepare(profile: &Value) -> Vec<Value> {
    let mut rows = items(profile, "phases").to_vec();
    if rows.is_empty() {
        return vec![json!({"label":"Overview","axes":{}})];
    }
    if rows.len() == 1
        || rows.iter().any(|row| {
            AXES.iter()
                .filter(|(key, _, _)| score(&row["axes"][*key]).is_some())
                .count()
                >= 5
        })
    {
        return rows;
    }
    rows.sort_by_key(|r| r["startYear"].as_i64().unwrap_or(i64::MIN));
    let mut axes = json!({});
    for row in &rows {
        for (key, _, _) in AXES {
            let entry = &row["axes"][key];
            if score(entry).is_some() {
                axes[key] = entry.clone();
            }
        }
    }
    let names = rows.iter().map(label).collect::<Vec<_>>().join(", ");
    vec![
        json!({"label":"Overview","axes":axes,"summary":format!("Each axis uses the most recent available score across {names}."),
        "startYear":rows.iter().find_map(|row|row["startYear"].as_i64()),"endYear":rows.last().and_then(|row|row["endYear"].as_i64())}),
    ]
}

fn point(i: usize, n: f64) -> (f64, f64) {
    let angle = std::f64::consts::FRAC_PI_4 * i as f64;
    (125. + n * 19. * angle.sin(), 125. - n * 19. * angle.cos())
}

fn frame() -> String {
    let mut out = String::from(
        r#"<svg viewBox="-170 -35 590 320" role="group" aria-label="Life phase scores out of five">"#,
    );
    for level in 1..=5 {
        let ring = (0..8)
            .map(|i| {
                let (x, y) = point(i, level as f64);
                format!("{x:.1},{y:.1}")
            })
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(out, r#"<polygon points="{ring}"/>"#);
    }
    for (i, (_, title, _)) in AXES.iter().enumerate() {
        let (x, y) = point(i, 5.);
        let (tx, ty) = point(i, 5.9);
        let (lx, ly) = point(i, 7.1);
        let anchor = match i {
            0 | 4 => "middle",
            1..=3 => "start",
            _ => "end",
        };
        let n = i + 1;
        let _ = write!(
            out,
            r#"<path d="M125 125 L{x:.1} {y:.1}"/><circle class="phase-index" cx="{tx:.1}" cy="{ty:.1}" r="9"/><text x="{tx:.1}" y="{ty:.1}">{n:02}</text><text class="phase-label" text-anchor="{anchor}" x="{lx:.1}" y="{ly:.1}">{title}</text>"#
        );
    }
    out
}

fn layer(index: usize, row: &Value, svg: &mut String, list: &mut String) {
    let name = esc(&label(row));
    let color = index % 6;
    let mut points = Vec::new();
    let mut controls = String::new();
    let _ = write!(
        list,
        r#"<div data-phase-panel="{index}" data-tone="{color}"><h3>{name}</h3><p>{}</p><ol>"#,
        esc(field(row, "summary"))
    );
    for (i, (key, title, rubric)) in AXES.iter().enumerate() {
        let entry = &row["axes"][*key];
        let _ = write!(list, r#"<li id="phase-{index}-{i}"><span>{title}</span>"#);
        if let Some(n) = score(entry) {
            let (x, y) = point(i, n);
            points.push(format!("{x:.1},{y:.1}"));
            let _ = write!(
                controls,
                r#"<g data-vertex="phase-{index}-{i}" aria-label="{name}, {title}, {n} of 5" transform="translate({x:.1} {y:.1})"><circle r="11"/><circle r="3"><title>{title} {n}/5</title></circle></g>"#
            );
            let evidence = link(field(entry, "evidenceUrl"), "Source");
            let _ = write!(list, "<b>{n}/5</b> {evidence}");
            let basis = joined(entry, &["basis", "note", "confidence"]);
            if !basis.is_empty() {
                let _ = write!(list, "<small>{basis}</small>");
            }
        } else {
            list.push_str("<small>No evidence</small>");
        }
        let _ = write!(list, r#"<small class="phase-rubric">{rubric}</small></li>"#);
    }
    list.push_str("</ol></div>");
    let _ = write!(svg, r#"<g data-phase-layer="{index}" data-tone="{color}">"#);
    if points.len() >= 3 {
        let _ = write!(
            svg,
            r#"<polygon class="phase-fill" points="{}"/>"#,
            points.join(" ")
        );
    }
    let _ = write!(svg, "{controls}</g>");
}

fn comparison(rows: &[Value]) -> String {
    let mut html = String::from(
        r#"<div data-phase-compare tabindex="0" role="region" aria-label="Compare phase scores"><table><thead><tr><th scope="col">Axis</th>"#,
    );
    for (i, row) in rows.iter().enumerate() {
        let _ = write!(
            html,
            r#"<th scope="col" data-tone="{}">{}</th>"#,
            i % 6,
            esc(&label(row))
        );
    }
    html.push_str("</tr></thead><tbody>");
    for (key, title, _) in AXES {
        let _ = write!(html, r#"<tr><th scope="row">{title}</th>"#);
        for row in rows {
            let text = score(&row["axes"][key])
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into());
            let _ = write!(html, "<td>{text}</td>");
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div>");
    html
}

pub(super) fn render(rows: &[Value]) -> String {
    let mut out = String::from(
        r#"<p>Each octagon shows a life phase. The eight axes use documented evidence and a scale from 0 to 5. When evidence is missing, the chart leaves a gap. A higher misconduct score means more documented misconduct. Each axis stands on its own, with no combined score.</p><div class="phase-chart" data-person-phases>"#,
    );
    let mut svg = frame();
    let mut list = String::new();
    if rows.len() > 1 {
        out.push_str(r#"<div class="phase-switch" role="group" aria-label="Life phases" hidden>"#);
        for (i, row) in rows.iter().enumerate() {
            let _ = write!(
                out,
                r#"<button type="button" data-view="{i}" data-tone="{}" aria-pressed="false">{}</button>"#,
                i % 6,
                esc(&label(row))
            );
        }
        out.push_str(
            r#"<button type="button" data-view="all" aria-pressed="true">Overlap</button></div>"#,
        );
    } else {
        let _ = write!(
            out,
            r#"<b class="phase-name" data-tone="0">{}</b>"#,
            esc(&label(&rows[0]))
        );
    }
    for (i, row) in rows.iter().enumerate() {
        layer(i, row, &mut svg, &mut list);
    }
    let _ = write!(
        out,
        r#"<div class="phase-plot">{svg}</svg><div class="phase-tip" role="status" hidden></div></div>"#
    );
    if rows.len() > 1 {
        out.push_str(r#"<ul class="phase-legend">"#);
        for (i, row) in rows.iter().enumerate() {
            let _ = write!(
                out,
                r#"<li data-tone="{}">{}</li>"#,
                i % 6,
                esc(&label(row))
            );
        }
        out.push_str("</ul>");
        out.push_str(&comparison(rows));
    }
    let _ = write!(out, r#"<div class="phase-notes">{list}</div></div>"#);
    out
}

pub(super) fn district(data: &Value) -> String {
    let label = field(data, "source");
    let reference = link(
        field(data, "sourceUrl"),
        if label.is_empty() { "Source" } else { label },
    );
    let mut out = format!("<p>{} {reference}</p>", joined(data, &["label", "vintage"]));
    let shapes = items(&data["geojson"], "features")
        .iter()
        .map(|feature| &feature["geometry"])
        .filter(|g| {
            matches!(field(g, "type"), "Polygon" | "MultiPolygon")
                && !items(g, "coordinates").is_empty()
        })
        .collect::<Vec<_>>();
    if !shapes.is_empty() {
        let _ = write!(
            out,
            r#"<div role="group" aria-label="District map · {}" data-district-map="{}" hidden></div><script defer src="/assets/map-tools.js"></script>"#,
            esc(field(data, "label")),
            esc(&json!(shapes).to_string())
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_phases_keep_newest_sources_and_actual_zeroes() {
        let rows = prepare(&json!({"phases":[
            {"label":"Later","startYear":2012,"axes":{"education":{"score":4,"evidenceUrl":"https://example.org/education"}}},
            {"label":"Earlier <a>","startYear":1993,"axes":{"education":{"score":2},"misconduct":{"score":0,"evidenceUrl":"javascript:unsafe"}}}
        ]}));
        assert_eq!(rows.len(), 1);
        let html = render(&rows);
        for text in [
            "4/5",
            "0/5",
            "https://example.org/education",
            "Earlier &lt;a&gt;",
            "No evidence",
        ] {
            assert!(html.contains(text), "{text}");
        }
        for text in ["javascript:", "2/5", "data-view="] {
            assert!(!html.contains(text), "{text}");
        }
    }
    #[test]
    fn complete_phases_include_comparison_and_each_separate_layer() {
        let rows = prepare(&json!({"phases":[
            {"label":"Early","axes":{"education":{"score":4},"health":{"score":4},"social":{"score":4},"position":{"score":3},"wealth":{"score":3}}},
            {"label":"Later","axes":{"education":{"score":5}}}
        ]}));
        let html = render(&rows);
        assert_eq!(html.matches("data-phase-layer=").count(), 2);
        assert_eq!(html.matches("data-vertex=").count(), 6);
        assert!(
            html.contains(r#"data-view="all" aria-pressed="true""#) && html.contains("<td>—</td>")
        );
    }
    #[test]
    fn only_district_polygons_are_embedded() {
        let data = json!({"label":"West <District>","sourceUrl":"https://example.org/district","geojson":{"features":[
            {"properties":{"name":"private notes"},"geometry":{"type":"Polygon","coordinates":[[[1,2],[3,4],[2,1],[1,2]]]}},
            {"geometry":{"type":"Point","coordinates":[1,2]}}
        ]}});
        let html = district(&data);
        assert!(
            html.contains("data-district-map")
                && html.contains("West &lt;District&gt;")
                && html.contains("Polygon")
        );
        assert!(!html.contains("private notes") && !html.contains("Point"));
        assert!(!district(&json!({})).contains("map-tools.js"));
    }
}
