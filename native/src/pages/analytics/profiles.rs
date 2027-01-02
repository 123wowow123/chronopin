use super::*;

fn context_source(out: &mut String, row: &Value, icon_only: bool) {
    let url = field(row, "sourceUrl");
    if !safe_url(url) {
        return;
    }
    let label = esc(locale::label(locale::current().unwrap_or("en"), "Source"));
    let text = if icon_only { "" } else { &label };
    let _ = write!(
        out,
        r#"<a href="{}" target="_blank" rel="noopener nofollow noreferrer" aria-label="{label}">{text}<svg aria-hidden="true" viewBox="0 0 24 24"><path d="M14 4h6v6M20 4 10 14M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/></svg></a>"#,
        esc(url)
    );
}

pub(in crate::pages) fn before_title(out: &mut String, data: &Value) {
    for row in items(data, "purpose") {
        out.push_str(r#"<section class="story-context" data-purpose-panel aria-label="Problem it solves"><div><h2>Problem it solves</h2>"#);
        context_source(out, row, false);
        out.push_str("</div>");
        for (key, name) in [
            ("problem", ""),
            ("solution", "How"),
            ("beneficiaries", "For"),
        ] {
            let text = field(row, key);
            if !text.is_empty() {
                let _ = write!(out, r#"<p class="{key}">"#);
                if !name.is_empty() {
                    let _ = write!(out, "<b>{name}: </b>");
                }
                let _ = write!(out, "{}</p>", esc(text));
            }
        }
        out.push_str("</section>");
    }
    let tips = items(data, "pro-tips");
    if !tips.is_empty() {
        let title = if tips.len() == 1 {
            "Pro tip"
        } else {
            "Pro tips"
        };
        let label = esc(locale::label(locale::current().unwrap_or("en"), "Pro tips"));
        let _ = write!(
            out,
            r#"<section class="story-context" data-pro-tip-panel aria-label="{label}"><h2><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M12 3.5 13.9 9 19.5 11l-5.6 2L12 18.5 10.1 13 4.5 11l5.6-2z"/></svg>{title}</h2><ul>"#
        );
        for r in tips {
            let _ = write!(out, "<li><span>{}</span>", esc(field(r, "tip")));
            context_source(out, r, true);
            out.push_str("</li>");
        }
        out.push_str("</ul></section>");
    }
}

pub(super) fn election(pin: &Value) -> bool {
    items(pin, "tags")
        .iter()
        .any(|t| field(t, "name") == "Election")
}
fn forecast(out: &mut String, row: &Value) {
    let _ = write!(
        out,
        r#"<section class="insight pin-insight" aria-labelledby="forecast-heading"><h2 id="forecast-heading">Chronopin prediction</h2><strong>{}</strong><div class="pi-odds">"#,
        esc(field(row, "outcome"))
    );
    let market = row["marketProbability"].as_f64();
    for (key, title) in [
        ("probability", "Chronopin"),
        ("marketProbability", "Market"),
    ] {
        if let Some(n) = row[key].as_f64() {
            let tone = if key == "probability" && market.is_some_and(|m| n > m) {
                "up"
            } else if key == "probability" && market.is_some_and(|m| n < m) {
                "down"
            } else {
                ""
            };
            let _ = write!(out, r#"<div class="{tone}">"#);
            bar(out, title, n, 100., "%");
            out.push_str("</div>");
        }
    }
    let _ = write!(out, "</div><p>{}</p>", esc(field(row, "reasoning")));
    if !items(row, "evidence").is_empty() {
        out.push_str(r#"<h3>Based on these pins</h3><ul class="pi-evidence">"#);
        for e in items(row, "evidence") {
            if let Some(n) = e["pinId"].as_i64().filter(|n| *n > 0) {
                let name = e["title"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("View pin");
                let _ = write!(
                    out,
                    r#"<li><a href="/pin/{n}">{}</a> {}</li>"#,
                    esc(name),
                    esc(field(e, "note"))
                );
            }
        }
        out.push_str("</ul>");
    }
    for (index, (label, probability)) in items(row, "outcomes")
        .iter()
        .filter_map(|o| Some((field(o, "label"), o["probability"].as_f64()?)))
        .enumerate()
    {
        if index == 0 {
            out.push_str("<h3>Outcomes</h3>");
        }
        bar(out, label, probability, 100., "%");
    }
    out.push_str("</section>");
}
fn rankings(out: &mut String, rows: &[Value], kind: &str) {
    if rows.is_empty() {
        return;
    }
    let rivals = kind == "competitors";
    let (id_key, title_key) = if rivals {
        ("competitorPinId", "competitorTitle")
    } else {
        ("workPinId", "workTitle")
    };
    let _ = write!(
        out,
        r#"<section class="insight pin-insight"><h2>{}</h2><ul class="pi-list">"#,
        heading(kind)
    );
    let mut previous = "";
    for row in rows {
        let category = field(row, "category");
        if !rivals && category != previous {
            let _ = write!(out, "<li><h3>{}</h3></li>", esc(&label(category)));
            previous = category;
        }
        out.push_str("<li>");
        let pic = image_url(row).or_else(|| {
            ["thumbOriginalUrl", "pictureUrl"]
                .iter()
                .map(|k| field(row, k))
                .find(|url| safe_url(url))
                .map(published_image)
        });
        let href = row[id_key]
            .as_i64()
            .filter(|n| *n > 0 && !field(row, title_key).is_empty())
            .map(|n| format!("/pin/{n}"));
        let name = esc(field(row, "name"));
        if let Some(pic) = pic {
            let destination = href
                .as_deref()
                .or_else(|| row["picturePageUrl"].as_str().filter(|url| safe_url(url)));
            if let Some(url) = destination {
                if href.is_some() {
                    // The adjacent text link leads to this same pin.
                    let _ = write!(
                        out,
                        r#"<a href="{url}" tabindex="-1" aria-hidden="true" rel="noreferrer">"#
                    );
                } else {
                    let _ = write!(
                        out,
                        r#"<a href="{}" aria-label="Photo source for {name}" target="_blank" rel="noopener noreferrer">"#,
                        esc(url)
                    );
                }
            }
            let _ = write!(
                out,
                r#"<img loading="lazy" src="{}" alt="" width="64" height="48" referrerpolicy="no-referrer">"#,
                esc(&pic)
            );
            if destination.is_some() {
                out.push_str("</a>");
            }
        }
        out.push_str("<div>");
        if let Some(url) = href {
            let _ = write!(out, r#"<a href="{url}">{name}</a>"#);
        } else {
            let _ = write!(out, "<strong>{name}</strong>");
        }
        for key in ["artist", "maker", "summary"] {
            if let Some(text) = row[key].as_str().filter(|s| !s.is_empty()) {
                let _ = write!(out, "<p>{}</p>", esc(text));
            }
        }
        if let Some(n) = row["odds"].as_f64() {
            bar(out, field(row, "oddsLabel"), n, 100., "%");
        } else if !field(row, "oddsLabel").is_empty() {
            let _ = write!(out, "<small>{}</small>", esc(field(row, "oddsLabel")));
        }
        let preview = field(row, "previewUrl");
        if safe_url(preview) {
            let _ = write!(
                out,
                r#"<audio controls preload="none" src="{}" aria-label="Preview {name}"></audio>"#,
                esc(preview)
            );
        }
        source(out, row);
        out.push_str("</div></li>");
    }
    out.push_str("</ul></section>");
}

pub(super) fn predictions(out: &mut String, pin: &Value, data: &Value) {
    for row in items(data, "forecast") {
        forecast(out, row);
    }
    if election(pin) {
        for row in items(data, "performance") {
            out.push_str(r#"<section class="insight pin-insight"><h2>Performance</h2>"#);
            performance(out, row);
            out.push_str("</section>");
        }
    }
    for kind in ["candidates", "competitors"] {
        rankings(out, items(data, kind), kind);
    }
}
fn number(value: &Value) -> String {
    let Some(v) = value.as_f64() else {
        return scalar(value);
    };
    let raw = v.to_string();
    let (whole, rest) = raw.split_at(raw.find('.').unwrap_or(raw.len()));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) && !out.ends_with('-') {
            out.push(',');
        }
        out.push(c);
    }
    out.push_str(rest);
    out
}
fn specs(out: &mut String, key: &str, v: &Value) {
    let (name, fields): (&str, &[(&str, &str)]) = match key {
        "project" => (
            "Project specs",
            &[
                ("units", "Homes"),
                ("affordableUnits", "Affordable homes"),
                ("rooms", "Rooms"),
                ("seats", "Seats"),
                ("beds", "Beds"),
                ("stories", "Stories"),
                ("sqft", "Square feet"),
                ("acres", "Acres"),
                ("parking", "Parking spaces"),
                ("parkAcres", "Park acres"),
            ],
        ),
        "dam" => (
            "Dam specs",
            &[
                ("heightFt", "Height (ft)"),
                ("crestLengthFt", "Crest length (ft)"),
                ("storageAcreFt", "Storage (acre-ft)"),
                ("addedStorageAcreFt", "Added storage (acre-ft)"),
                ("capacityMw", "Power (MW)"),
                ("damType", "Dam type"),
                ("river", "River"),
                ("owner", "Owner"),
                ("state", "State"),
                ("scope", "Scope"),
            ],
        ),
        "model-training" => (
            "Model training",
            &[
                ("parametersBillions", "Parameters (billions)"),
                ("trainingComputeFlop", "Compute (FLOP)"),
                ("trainingHardware", "Hardware"),
                ("trainingDays", "Training days"),
                ("datasetSize", "Dataset size"),
            ],
        ),
        "datacenter" => (
            "Data center",
            &[
                ("buildings", "Buildings"),
                ("sqft", "Square feet"),
                ("acres", "Acres"),
                ("generators", "Generators"),
                ("waterGallonsPerDay", "Water (gal/day)"),
                ("chips", "Chips"),
                ("chipModel", "Chip model"),
                ("h100Equivalents", "H100 equivalents"),
                ("cooling", "Cooling"),
                ("powerSource", "Power source"),
            ],
        ),
        "power" => ("Power", &[("megawatts", "Capacity (MW)"), ("kind", "Type")]),
        "energy" => ("Energy used", &[("gwh", "Energy (GWh)")]),
        _ => return,
    };
    let mut tiles = String::new();
    for &(field_name, title) in fields {
        let value = &v[field_name];
        if value.is_null() || value.as_str() == Some("") {
            continue;
        }
        let text = if field_name == "trainingComputeFlop" && value.is_number() {
            format!("{:.2e}", value.as_f64().unwrap_or_default())
        } else {
            number(value)
        };
        if text.is_empty() {
            continue;
        }
        let _ = write!(tiles, "<div><dt>{title}</dt><dd>{text}");
        if let Some(name) = match field_name {
            "waterGallonsPerDay" => Some("waterBasis"),
            "datasetSize" => Some("datasetUnit"),
            _ => None,
        } && !field(v, name).is_empty()
        {
            let _ = write!(tiles, "<small>{}</small>", esc(field(v, name)));
        }
        tiles.push_str("</dd></div>");
    }
    if tiles.is_empty() {
        return;
    }
    let _ = write!(
        out,
        r#"<section class="insight pin-insight" data-{key}-panel><div class="pi-head"><h2>{name}</h2>"#
    );
    source(out, v);
    let _ = write!(out, r#"</div><dl class="pi-tiles">{tiles}</dl>"#);
    if let Some(id) = v["hardwarePinId"].as_i64()
        && !field(v, "hardwareTitle").is_empty()
    {
        let _ = write!(
            out,
            r#"<p><a href="/pin/{id}">{}</a></p>"#,
            esc(field(v, "hardwareTitle"))
        );
    }
    let notes = ["basis", "note"]
        .into_iter()
        .map(|k| field(v, k))
        .filter(|s| !s.is_empty())
        .map(esc)
        .collect::<Vec<_>>()
        .join(" · ");
    if !notes.is_empty() {
        let _ = write!(out, r#"<p class="pi-note">{notes}</p>"#);
    }
    out.push_str("</section>");
}

fn event(out: &mut String, row: &Value) {
    let money = |price: f64| {
        if price == 0. {
            "Free".into()
        } else {
            format!("{} {}", esc(field(row, "priceCurrency")), price)
        }
    };
    out.push_str(
        r#"<section class="insight pin-insight"><div class="pi-head"><h2>Event details</h2>"#,
    );
    if safe_url(field(row, "ticketUrl")) {
        out.push_str(&link(field(row, "ticketUrl"), "Ticket information ↗"));
    }
    out.push_str("</div>");
    let available = match field(row, "availability") {
        "InStock" => "Available",
        "SoldOut" => "Sold out",
        "PreOrder" => "Presale",
        _ => "",
    };
    if !available.is_empty() {
        let _ = write!(out, "<p><b>{available}</b></p>");
    }
    if let Some(date) = row["onSaleDate"].as_str().and_then(|v| v.get(..10)) {
        let _ = write!(out, "<p>On sale <time>{}</time></p>", esc(date));
    }
    if items(row, "tiers").len() > 1 {
        out.push_str(r#"<dl class="pi-visit">"#);
        for tier in items(row, "tiers") {
            if let Some(price) = tier["price"].as_f64() {
                let _ = write!(
                    out,
                    "<div><dt>{}</dt><dd><b>{}</b> {}</dd></div>",
                    esc(field(tier, "label")),
                    money(price),
                    esc(field(tier, "note"))
                );
            }
        }
        out.push_str("</dl>");
    } else if let Some(low) = row["lowPrice"].as_f64() {
        let _ = write!(out, "<p>{}", money(low));
        if let Some(high) = row["highPrice"].as_f64().filter(|n| *n > low) {
            let _ = write!(out, " – {}", money(high));
        }
        out.push_str("</p>");
    }
    if !items(row, "performers").is_empty() {
        out.push_str("<h3>Performers</h3>");
        let list = items(row, "performers")
            .iter()
            .map(|r| link(field(r, "url"), field(r, "name")))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push_str(&list);
    }
    for day in items(row, "itinerary") {
        let _ = write!(out, "<h3>{}</h3><ul>", esc(field(day, "label")));
        for item in items(day, "items") {
            let _ = write!(out, "<li>{}</li>", scalar(item));
        }
        out.push_str("</ul>");
    }
    source(out, row);
    out.push_str("</section>");
}

pub(in crate::pages) fn after_text(out: &mut String, pin: &Value, signals: &Value) {
    let data = &signals["analytics"];
    for key in [
        "project",
        "dam",
        "model-training",
        "datacenter",
        "power",
        "energy",
    ] {
        if key == "project" && !items(data, "datacenter").is_empty() {
            continue;
        }
        for row in items(data, key) {
            specs(out, key, row);
        }
    }
    discussion::menus::article(out, pin, signals);
    for row in items(data, "event-info") {
        event(out, row);
    }
}

#[test]
fn ranking_photos_only_skip_keyboard_focus_for_duplicate_pin_links() {
    let mut photo = json!({"name":"A & B", "pictureUrl":"https://example.org/image.png", "picturePageUrl":"https://example.org/source"});
    let render = |row: &Value| {
        let mut html = String::new();
        rankings(&mut html, std::slice::from_ref(row), "competitors");
        html
    };
    let html = render(&photo);
    assert!(html.contains(r#"aria-label="Photo source for A &amp; B" target="_blank""#));
    assert!(!html.contains("tabindex"));
    photo["picturePageUrl"] = json!("javascript:bad");
    assert!(!render(&photo).contains("javascript:"));
    photo["competitorPinId"] = json!(42);
    photo["competitorTitle"] = json!("Example");
    let html = render(&photo);
    assert!(html.contains(r#"href="/pin/42" tabindex="-1""#));
    assert!(html.contains(r#"<a href="/pin/42">A &amp; B</a>"#));
}

#[test]
fn forecast_shows_available_outcomes_directly() {
    let mut out = String::new();
    forecast(&mut out, &json!({"outcomes":[{"probability":null}]}));
    assert!(!out.contains("Outcomes"));
    forecast(
        &mut out,
        &json!({"outcomes":[{"label":"A","probability":0},{"label":"B","probability":100}]}),
    );
    assert!(out.contains("<h3>Outcomes</h3>") && !out.contains("<details"));
    assert!(out.contains("100%") && out.contains(">0%"));
}

#[test]
fn article_panels_escape_sources_and_handle_zero_values() {
    let data = json!({"analytics":{"project":[{"units":1004,"affordableUnits":0,"sourceUrl":"javascript:evil","note":"<test>"}],"event-info":[{"lowPrice":0,"performers":[{"url":"javascript:bad","name":"<bad>"}]}]}});
    let mut out = String::new();
    after_text(&mut out, &json!({}), &data);
    assert!(
        out.contains("1,004")
            && out.contains("<dd>0</dd>")
            && out.contains("&lt;test&gt;")
            && out.contains("Free")
            && out.contains("&lt;bad&gt;")
    );
    assert!(!out.contains("javascript:"));
}

#[test]
fn lead_panels_keep_tip_sources_compact_and_validate_urls() {
    let data = json!({
        "purpose":[{"problem":"Space","solution":"Reuse","beneficiaries":"Visitors","sourceUrl":"https://example.org/context"}],
        "pro-tips":[{"tip":"Read <this>","sourceUrl":"https://example.org/tip?a=1&b=2"},{"tip":"Bring water","sourceUrl":"javascript:bad"}]
    });
    let mut html = String::new();
    before_title(&mut html, &data);
    assert!(html.contains("<b>How: </b>Reuse") && html.contains("<b>For: </b>Visitors"));
    assert!(html.contains(">Source<svg") && html.contains("Read &lt;this&gt;"));
    assert!(html.contains("</svg>Pro tips</h2>"));
    assert!(html.contains(r#"href="https://example.org/tip?a=1&amp;b=2""#));
    assert!(html.contains(r#"aria-label="Source"><svg"#));
    assert_eq!(html.matches("<a ").count(), 2);
    assert!(!html.contains("javascript:"));
}

#[test]
fn one_tip_needs_no_placeholder_link() {
    let mut html = String::new();
    before_title(&mut html, &json!({"pro-tips":[{"tip":"Walk"}]}));
    assert!(html.contains("</svg>Pro tip</h2>"));
    assert!(html.contains("<li><span>Walk</span></li>"));
}
