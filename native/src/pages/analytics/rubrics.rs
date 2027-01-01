use super::*;

fn text(key: &str) -> String {
    esc(locale::label(locale::current().unwrap_or("en"), key))
}

fn search_field(kind: &str) -> Option<&'static str> {
    match kind {
        "taste" => Some("taste"),
        "dining" => Some("dining"),
        "hotel" => Some("hotel"),
        "car-performance" => Some("carperf"),
        _ => None,
    }
}

fn axis_title(kind: &str, key: &str) -> String {
    let name = match (kind, key) {
        (_, "space") => "Space & comfort",
        (_, "economy") => "Fuel economy",
        ("aircraft-performance", "efficiency") => "Fuel efficiency",
        ("game-performance", "audio") => "Audio & music",
        (_, "content") => "Content & replay",
        (_, "polish") => "Technical polish",
        (_, "context") => "Context window",
        (_, "duration") => "Clip length",
        ("video-performance", "audio") => "Native audio",
        (_, "control") => "Reference control",
        _ => return text(&label(key)),
    };
    text(name)
}

fn cite(url: &str, refs: &[&str]) -> String {
    if !safe_url(url) {
        return String::new();
    }
    let anchor = editor::display(&format!(r#"<cite data-ref="{}"></cite>"#, esc(url)), refs);
    if !anchor.is_empty() {
        return anchor;
    }
    let Ok(parsed) = Url::parse(url) else {
        return String::new();
    };
    let host = parsed
        .host_str()
        .unwrap_or("Source")
        .trim_start_matches("www.");
    format!(" {}", link(url, host))
}

pub(super) fn panel(out: &mut String, kind: &str, row: &Value, pin: &Value) {
    if kind == "critic-reviews" {
        if !items(row, "reviews").is_empty() {
            let _ = write!(
                out,
                r#"<section class="pin-insight insight rubric-critics" aria-label="{}">"#,
                text("Independent reviews")
            );
            reviews::render(out, kind, row);
            out.push_str("</section>");
        }
        return;
    }
    if kind == "performance" {
        if items(row, "charts").is_empty() && items(row, "tables").is_empty() {
            return;
        }
        let _ = write!(
            out,
            r#"<section class="pin-insight rubric-perf" aria-label="{}">"#,
            text("Performance")
        );
        charts(out, row, &editor::sources(pin));
        out.push_str("</section>");
        return;
    }
    if !axes(kind).iter().any(|k| score(row, k).is_some()) {
        return;
    }
    let title = text(heading(kind));
    let _ = write!(
        out,
        r#"<section class="pin-insight pin-rubric" data-rubric="{kind}" aria-label="{title}"><h2>"#
    );
    if let Some(term) = search_field(kind) {
        let _ = write!(
            out,
            r#"<a href="/search?q={term}%3Aany" title="Show all · {title}">{title}</a>"#
        );
    } else {
        out.push_str(&title);
    }
    let year = row["rubricYear"].as_i64();
    if let Some(y) = year {
        let edition = match kind {
            "game-performance" => "standards",
            "car-performance" => "EV rubric",
            _ => "criteria",
        };
        if (2020..=2100).contains(&y) {
            let _ = write!(
                out,
                r#"<a class="rubric-year" href="/search?q=rubric%3A{y}" title="Show pins scored against the {y} criteria">{y} {edition}</a>"#
            );
        } else {
            let _ = write!(out, r#"<span class="rubric-year">{y} {edition}</span>"#);
        }
    }
    let rate = if kind == "hotel" {
        esc(&explore::nightly_rate(pin))
    } else {
        String::new()
    };
    if !rate.is_empty() {
        let _ = write!(
            out,
            r#"<span class="rubric-rate"><b>{rate}</b> / night</span>"#
        );
    }
    out.push_str(r#"</h2><div class="insight">"#);
    if !rate.is_empty() {
        let _ = write!(
            out,
            r#"<div class="rubric-night">Estimated nightly rate<span><b>{rate}</b> / night</span></div>"#
        );
    }
    let refs = editor::sources(pin);
    chart(out, kind, row, &refs);
    let note = match kind {
        "taste" => "Editorial estimate on a 0–5 scale.",
        "car-performance" => "Editorial estimate on a 0–5 scale, from published specifications.",
        "dining" => {
            "Editorial estimate on a 0–5 scale, from published diner scores and critic recognition."
        }
        "hotel" => {
            "Editorial estimate on a 0–5 scale, from published guest scores and critic recognition."
        }
        "video-performance" => "Estimate from the version’s published specs and reviews, 0–5.",
        "llm-performance" => {
            "Estimate from the version’s published specs, benchmarks and reviews, 0–5."
        }
        "aircraft-performance" => "Estimate from the variant’s published specs, 0–5.",
        "game-performance" => "Estimate from critic reviews, 0–5. A 5 means best of its era.",
        _ => "Estimate from the model’s published specs, 0–5.",
    };
    let _ = write!(out, r#"<p class="rubric-note">{}"#, text(note));
    if let Some(y) = year {
        let _ = write!(out, " Compare only with scores from the {y} edition.");
    }
    if !field(row, "basis").is_empty() {
        let _ = write!(out, " {}", esc(field(row, "basis")));
    }
    out.push_str(&cite(field(row, "sourceUrl"), &refs));
    out.push_str("</p>");
    reviews::render(out, kind, row);
    out.push_str("</div></section>");
}

fn score(v: &Value, k: &str) -> Option<f64> {
    v[k].as_f64().filter(|n| (0.0..=5.0).contains(n))
}

// Factory renders its own heading and per-axis research evidence.
pub(super) fn radar(out: &mut String, kind: &str, v: &Value) {
    chart(out, kind, v, &[])
}

fn chart(out: &mut String, kind: &str, v: &Value, refs: &[&str]) {
    let keys = axes(kind);
    let h = match kind {
        "taste" | "hotel" | "dining" => 292,
        "factory" => 330,
        _ => 312,
    };
    let coords = |i: usize, r: f64| {
        let angle = std::f64::consts::TAU * i as f64 / keys.len() as f64;
        (200. + r * angle.sin(), 140. - r * angle.cos())
    };
    let polygon = |radius: Option<f64>| {
        keys.iter()
            .enumerate()
            .filter_map(|(i, k)| {
                let r = radius.or_else(|| score(v, k).map(|n| n * 19.6))?;
                let (x, y) = coords(i, r);
                Some(format!("{x:.1},{y:.1}"))
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    out.push_str(r#"<div class="rubric-chart">"#);
    if let Some(abv) = v["abv"].as_f64() {
        let url = if safe_url(field(v, "abvSourceUrl")) {
            field(v, "abvSourceUrl")
        } else {
            field(v, "sourceUrl")
        };
        let _ = write!(
            out,
            r#"<span class="rubric-abv">{}<br><b>{abv}%</b>{}</span>"#,
            text("Alcohol by volume"),
            cite(url, refs)
        );
    }
    let _ = write!(
        out,
        r##"<span class="rubric-score" aria-hidden="true"></span><svg viewBox="0 0 400 {h}" role="group" aria-label="{}">
<defs>
<linearGradient id="bg-{kind}" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#60a5fa" stop-opacity=".3"/><stop offset=".5" stop-color="#c4b5fd" stop-opacity=".2"/><stop offset="1" stop-color="#fb923c" stop-opacity=".32"/></linearGradient>
<radialGradient id="heat-{kind}" gradientUnits="userSpaceOnUse" cx="200" cy="140" r="98"><stop stop-color="#3b82f6"/><stop offset=".5" stop-color="#fbbf24"/><stop offset="1" stop-color="#ef4444"/></radialGradient>
</defs><polygon fill="url(#bg-{kind})" points="{}"/>"##,
        text(heading(kind)),
        polygon(Some(98.))
    );
    for level in 1..=5 {
        let _ = write!(
            out,
            r#"<polygon fill="none" stroke="var(--line)" stroke-width="{}" points="{}"/>"#,
            if level == 5 { 2 } else { 1 },
            polygon(Some(f64::from(level) * 19.6))
        );
    }
    let mut spokes = String::new();
    let mut dots = String::new();
    let mut labels = String::new();
    for (i, &key) in keys.iter().enumerate() {
        let name = axis_title(kind, key);
        let n = score(v, key);
        let value = n.map_or_else(|| text("n/a"), |n| format!("{n}/5"));
        let (x, y) = coords(i, 98.);
        let _ = write!(
            out,
            r#"<path d="M200 140L{x:.1} {y:.1}" stroke="var(--line)"/>"#
        );
        let (x, y) = coords(i, 114.);
        let (hx, hy) = coords(i, n.unwrap_or(0.) * 19.6);
        let _ = write!(
            spokes,
            r#"<g data-axis="{i}"><path class="rubric-ray" d="M200 140L{hx:.1} {hy:.1}"/><path stroke="transparent" stroke-width="22" d="M200 140L{x:.1} {y:.1}"/></g>"#
        );
        let _ = write!(
            dots,
            r#"<g tabindex="0" role="img" aria-label="{name} {value}" data-axis="{i}" data-label="{name}" data-score="{value}"><title>{name} {value}</title><circle cx="{hx:.1}" cy="{hy:.1}" r="14" fill="transparent"/>"#
        );
        if let Some(n) = n {
            let color = if n <= 1.5 {
                "#3b82f6"
            } else if n <= 3.5 {
                "#fbbf24"
            } else {
                "#ef4444"
            };
            let _ = write!(
                dots,
                r#"<circle class="rubric-dot" cx="{hx:.1}" cy="{hy:.1}" r="5.5" fill="{color}"/>"#
            );
        }
        dots.push_str("</g>");
        let (x, mut y) = coords(i, 120.);
        let anchor = if (x - 200.).abs() < 4. {
            "middle"
        } else if x > 200. {
            "start"
        } else {
            "end"
        };
        y += if y < 91. {
            -6.
        } else if y > 189. {
            14.
        } else {
            0.
        };
        let field = search_field(kind);
        if let Some(field) = field {
            let _ = write!(
                labels,
                r#"<a href="/search?q={field}%3A{key}" aria-label="Show all · {name}" data-axis="{i}">"#
            );
        }
        let _ = write!(
            labels,
            r#"<text x="{x:.1}" y="{y:.1}" text-anchor="{anchor}" data-axis="{i}">"#
        );
        let split = name
            .match_indices(' ')
            .min_by_key(|(at, _)| at.abs_diff(name.len() / 2))
            .filter(|_| name.chars().count() > 13);
        if let Some((at, _)) = split {
            let _ = write!(
                labels,
                r#"{}<tspan x="{x:.1}" dy="16">{}</tspan>"#,
                &name[..at],
                &name[at + 1..]
            );
        } else {
            labels.push_str(&name);
        }
        let ja = ["香り", "苦味", "甘味", "渋味", "うま味", "辛味", "清涼感"];
        if n.is_none() {
            let _ = write!(
                labels,
                r#"<tspan x="{x:.1}" dy="16" class="rubric-muted">{value}</tspan>"#
            );
        } else if kind == "taste" && locale::current() != Some("ja") {
            let _ = write!(
                labels,
                r#"<tspan x="{x:.1}" dy="16" class="rubric-muted" lang="ja">{}</tspan>"#,
                ja[i]
            );
        }
        labels.push_str("</text>");
        if field.is_some() {
            labels.push_str("</a>");
        }
    }
    // Only three or more measured axes can describe an area.
    let shape = polygon(None);
    let _ = match shape.split_whitespace().count() {
        0 => Ok(()),
        1 => {
            let (x, y) = shape.split_once(',').unwrap();
            write!(out, r##"<circle cx="{x}" cy="{y}" r="4" fill="#f59e0b"/>"##)
        }
        2 => write!(
            out,
            r##"<polyline points="{shape}" fill="none" stroke="#f59e0b" stroke-width="2"/>"##
        ),
        _ => write!(
            out,
            r##"<polygon points="{shape}" fill="url(#heat-{kind})" fill-opacity=".6" stroke="#f59e0b" stroke-width="2" stroke-linejoin="round"/>"##
        ),
    };
    let _ = write!(out, "{spokes}{dots}{labels}</svg></div>");
}

// Election profiles embed the same charts in their own section.
pub(super) fn performance(out: &mut String, row: &Value) {
    charts(out, row, &[]);
}

fn money(raw: &str) -> String {
    static MONEY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\$\d[\d,]*(?:\.\d+)?(?:[kKmMbB]|\s?(?:million|billion|trillion))?")
            .unwrap()
    });
    MONEY
        .replace_all(&esc(raw), r#"<b class="perf-dollar">$0</b>"#)
        .into_owned()
}

fn charts(out: &mut String, v: &Value, refs: &[&str]) {
    for base in items(v, "charts").iter().chain(items(v, "tables")) {
        let mut copy = base.clone();
        let locale = locale::current().unwrap_or("en");
        if let Some(overrides) = base["i18n"][locale].as_object() {
            for (key, value) in overrides {
                copy[key] = value.clone();
            }
        }
        let title = esc(field(&copy, "title"));
        let unit = field(&copy, "unit");
        let _ = write!(
            out,
            r#"<div class="insight rubric-block"><h3>{title}<span>{}</span></h3>"#,
            esc(unit)
        );
        if copy["bars"].is_array() {
            bars(out, &copy, unit);
        } else {
            table(out, base, &copy, refs);
        }
        let note = field(&copy, "note");
        let url = field(base, "sourceUrl");
        if !note.is_empty() || safe_url(url) {
            let _ = write!(out, r#"<p class="rubric-note">{}"#, money(note));
            if safe_url(url) {
                if !note.is_empty() {
                    out.push_str(" · ");
                }
                let _ = write!(
                    out,
                    r#"<a href="{}" target="_blank" rel="noopener nofollow">{}</a>"#,
                    esc(url),
                    text("source")
                );
            }
            out.push_str("</p>");
        }
        out.push_str("</div>");
    }
}

fn bars(out: &mut String, v: &Value, unit: &str) {
    let rows = items(v, "bars");
    let max = rows
        .iter()
        .filter_map(|r| r["value"].as_f64())
        .fold(f64::EPSILON, f64::max);
    let unit = unit.to_lowercase();
    let usd = unit.contains("usd") || unit.contains('$') || unit.contains("dollar");
    out.push_str(r#"<ul class="perf-bars">"#);
    for row in rows {
        let Some(n) = row["value"].as_f64() else {
            continue;
        };
        let width = (n / max * 100.).clamp(if n > 0. { 1. } else { 0. }, 100.);
        let highlighted = row["highlight"] == true;
        let color = match field(row, "party") {
            "D" => "#2f6fdb",
            "R" => "#d93a3a",
            "I" => "#8b8fa3",
            "G" => "#2e9b57",
            "L" => "#d9a21b",
            _ if highlighted => "var(--link)",
            _ => "color-mix(in srgb,var(--subtle) 60%,transparent)",
        };
        let value = if usd {
            format!("${n:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        } else {
            n.to_string()
        };
        let _ = write!(
            out,
            r#"<li data-highlight="{highlighted}"><span>{}</span><span aria-hidden="true"><i style="width:{width:.2}%;background:{color}"></i></span><span data-amount="{n}" data-money="{usd}">{value}</span></li>"#,
            esc(field(row, "label"))
        );
    }
    out.push_str("</ul>");
}

fn source_cell(raw: &str, refs: &[&str]) -> String {
    if safe_url(raw) {
        return cite(raw, refs);
    }
    if raw.contains("data-ref") {
        return editor::display(raw, refs);
    }
    if raw.is_empty() {
        return String::new();
    }
    format!(" <small>{}</small>", esc(raw))
}

fn table(out: &mut String, base: &Value, v: &Value, refs: &[&str]) {
    let cols = items(v, "columns");
    let rows = items(v, "rows");
    match (field(base, "display"), cols.len()) {
        ("tiles", 3) => {
            out.push_str(r#"<dl class="pi-tiles">"#);
            for row in rows {
                let _ = write!(
                    out,
                    "<div><dt>{}</dt><dd>{}<small>{}</small></dd></div>",
                    scalar(&row[0]),
                    money(row[1].as_str().unwrap_or_default()),
                    source_cell(row[2].as_str().unwrap_or_default(), refs)
                );
            }
            out.push_str("</dl>");
        }
        ("timeline", 4) => {
            if !items(v, "stages").is_empty() {
                out.push_str(r#"<ol class="pi-stages">"#);
                for (i, stage) in items(v, "stages").iter().enumerate() {
                    let current = if base["current"].as_u64() == Some(i as u64) {
                        r#" aria-current="step""#
                    } else {
                        ""
                    };
                    let _ = write!(out, "<li{current}>{}</li>", scalar(stage));
                }
                out.push_str("</ol>");
            }
            out.push_str(r#"<ol class="pi-history">"#);
            for (i, row) in rows.iter().enumerate() {
                let status = base["rows"][i][2]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                let known = if ["planned", "expected", "target"]
                    .iter()
                    .any(|p| status.starts_with(p))
                {
                    ""
                } else {
                    " known"
                };
                let _ = write!(
                    out,
                    r#"<li class="pi-event{known}"><b>{}</b> <span class="pi-basis{known}">{}</span><p>{}{}</p></li>"#,
                    scalar(&row[0]),
                    scalar(&row[2]),
                    scalar(&row[1]),
                    source_cell(row[3].as_str().unwrap_or_default(), refs)
                );
            }
            out.push_str("</ol>");
        }
        _ => {
            let has_source = cols.len() >= 3
                && matches!(
                    items(base, "columns")
                        .last()
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .trim()
                        .to_lowercase()
                        .as_str(),
                    "source" | "sources"
                );
            let count = cols.len() - usize::from(has_source);
            out.push_str(r#"<div class="chart-table"><table><thead><tr>"#);
            for col in &cols[..count] {
                let _ = write!(out, r#"<th scope="col">{}</th>"#, scalar(col));
            }
            out.push_str("</tr></thead><tbody>");
            for row in rows {
                out.push_str("<tr>");
                for i in 0..count {
                    let cell = row[i].as_str().map_or_else(|| scalar(&row[i]), money);
                    if i == 0 {
                        let _ = write!(out, r#"<th scope="row">{cell}</th>"#);
                    } else {
                        let _ = write!(out, "<td>{cell}");
                        if has_source && i + 1 == count {
                            out.push_str(&source_cell(
                                row[count].as_str().unwrap_or_default(),
                                refs,
                            ));
                        }
                        out.push_str("</td>");
                    }
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table></div>");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radar_uses_named_axes_skips_unreported_scores_and_links_to_sources() {
        let mut out = String::new();
        let pin = json!({"sourceUrl":"https://example.org/review"});
        panel(
            &mut out,
            "car-performance",
            &json!({
                "range":4.5,"value":0,"assistance":2,"rubricYear":2026,"basis":"<score>",
                "sourceUrl":"https://example.org/review"
            }),
            &pin,
        );
        assert!(out.contains("Driver assist") && out.contains("carperf%3AkidsFriendly"));
        assert!(out.contains("2026 EV rubric") && out.contains("rubric%3A2026"));
        assert!(out.contains(r#"data-score="0/5""#) && out.contains(r#"data-score="n/a""#));
        assert_eq!(out.matches(r#"class="rubric-dot""#).count(), 3);
        assert!(out.contains("&lt;score&gt;") && out.contains("#ref-1"));
    }

    #[test]
    fn hotel_uses_nightly_price_and_critics_show_one_heading() {
        let mut out = String::new();
        panel(
            &mut out,
            "hotel",
            &json!({"rooms":5}),
            &json!({"id":1,"price":125,"priceCurrency":"USD"}),
        );
        assert!(out.contains("Estimated nightly rate") && out.contains("$125"));
        out.clear();
        panel(
            &mut out,
            "critic-reviews",
            &json!({"reviews":[{"url":"https://example.org","title":"Review"}]}),
            &Value::Null,
        );
        assert_eq!(out.matches("<h3>").count(), 1);
        assert!(out.contains("Independent reviews") && !out.contains("<h2>"));
    }

    #[test]
    fn performance_preserves_highlights_stages_tiles_and_reference_numbers() {
        let mut out = String::new();
        let data = json!({
            "charts":[{"title":"Costs","unit":"USD","bars":[{"value":23.2,"highlight":true,"label":"Price"}]}],
            "tables":[
                {"display":"tiles","columns":["A","B","C"],"rows":[["Total","$7","Estimate"]]},
                {"display":"timeline","columns":["A","B","C","D"],"stages":["One","Two"],"current":1,
                "rows":[["2026","Launch","Planned","https://example.org"]]},
                {"columns":["Name","Score","Source"],"rows":[["Model","8","https://example.org"]]}
            ]
        });
        panel(
            &mut out,
            "performance",
            &data,
            &json!({"sourceUrl":"https://example.org"}),
        );
        assert!(out.contains(r#"data-highlight="true""#) && out.contains("$23.2"));
        assert!(out.contains("pi-tiles") && out.contains("perf-dollar"));
        assert!(out.contains(r#"aria-current="step">Two"#) && out.contains(r#"class="pi-event""#));
        assert_eq!(out.matches("#ref-1").count(), 2);
        assert!(!out.contains(">Source</th>"));
    }
}
