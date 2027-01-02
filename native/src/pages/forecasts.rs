use super::*;
use std::collections::BTreeSet;
pub(super) mod sidebar;

const DIALOG: &str = r#"<dialog class="desk-dialog" aria-label="Expanded forecast"><form method="dialog"><button aria-label="Close forecast">×</button></form><div></div></dialog>"#;

const PANELS: &str = r#"SELECT row_to_json(panel) FROM (SELECT slug,industry,title,tags,prefix,suffix,live,snapshot,projection,earlier,sources,note,"checkedAt" FROM "IndustryForecast" ORDER BY id) panel"#;
const GROUPS: &[(&str, &[&str])] = &[
    (
        "Technology & AI",
        &[
            "AI",
            "Robotics",
            "Semiconductors",
            "Computing",
            "Cybersecurity",
            "Futurism",
        ],
    ),
    (
        "Economy & Business",
        &[
            "Economy",
            "Business",
            "Finance",
            "Crypto",
            "Labour",
            "Retail",
            "Manufacturing",
            "Construction",
            "Hospitality",
            "Travel",
        ],
    ),
    (
        "Energy & Planet",
        &[
            "Energy",
            "Automotive",
            "Mining",
            "Climate",
            "Food",
            "Disaster",
        ],
    ),
    (
        "Culture & Media",
        &[
            "Movie", "Gaming", "Anime", "Manga", "Comics", "Tabletop", "Sports", "Fashion", "Art",
        ],
    ),
    (
        "Society & Security",
        &[
            "Health",
            "Education",
            "Law",
            "Crime",
            "Defense",
            "Elections",
            "Religion",
        ],
    ),
    ("Space & Science", &["Space", "Astronomy"]),
];

async fn fetch(app: &App) -> Result<Vec<Value>> {
    let db = app.db().await?;
    Ok(db
        .query(PANELS, &[])
        .await
        .map_err(crate::db_error)?
        .into_iter()
        .map(|row| row.get(0))
        .collect())
}

pub(super) async fn page(State(app): State<App>, Query(p): Query<Params>) -> Result<Html<String>> {
    let panels = fetch(&app).await?;
    let q = p.get("q").map(|s| s.trim()).unwrap_or_default();
    Ok(doc("Industry forecasts", "", &render(&panels, None, q)))
}

pub(super) async fn detail(
    State(app): State<App>,
    Path(slug): Path<String>,
) -> Result<Html<String>> {
    let mut panels = fetch(&app).await?;
    panels.retain(|p| topic_slug(field(p, "industry")) == slug);
    let name = field(panels.first().ok_or(MISSING)?, "industry");
    Ok(doc(
        &format!("{name} forecasts"),
        "",
        &render(&panels, Some(name), ""),
    ))
}

fn group(p: &Value) -> usize {
    GROUPS
        .iter()
        .position(|(_, names)| names.contains(&field(p, "industry")))
        .unwrap_or(GROUPS.len() - 1)
}

fn hero(out: &mut String, panels: &[Value], industry: Option<&str>) {
    out.push_str(r#"<div class="catalog forecast-desk"><div class="catalog-inner"><div class="catalog-wordmark"><a href="/forecasts"><span aria-hidden="true">✳</span>The forecast desk</a>"#);
    if let Some(name) = industry {
        let name = esc(name);
        let _ = write!(
            out,
            r#"<a class="desk-back" href="/forecasts">All forecasts</a></div><div class="catalog-hero desk-detail"><div><strong>THE NUMBERS, WITH RECEIPTS.</strong><h1>{name} forecasts</h1><p>{} {name} {} on Chronopin: cited projections and data, each with its publisher, date and quote.</p></div></div>"#,
            panels.len(),
            if panels.len() == 1 {
                "forecast"
            } else {
                "forecasts"
            }
        );
        return;
    }
    out.push_str(r#"</div><div class="catalog-hero"><div><strong>THE NUMBERS, WITH RECEIPTS.</strong><h1>Where every industry is <em>headed.</em></h1><p>Industry forecasts on Chronopin include live series, survey snapshots and cited projections from publishers such as Goldman Sachs, Gartner, the IMF and the IEA, each with its sources and quotes.</p></div><div class="desk-stats">"#);
    let industries = panels
        .iter()
        .map(|p| field(p, "industry"))
        .collect::<BTreeSet<_>>();
    let projections = panels
        .iter()
        .filter(|p| p["projection"].is_object())
        .count();
    let publishers = panels
        .iter()
        .flat_map(|p| items(p, "sources"))
        .filter_map(|s| {
            let url = Url::parse(field(s, "url")).ok()?;
            Some(url.host_str()?.trim_start_matches("www.").to_owned())
        })
        .collect::<BTreeSet<_>>();
    for (n, label) in [
        (panels.len(), "forecast panels"),
        (industries.len(), "industries"),
        (projections, "cited projections"),
        (publishers.len(), "publishers"),
    ] {
        let _ = write!(out, "<div><span>{n}</span>{label}</div>");
    }
    out.push_str("</div></div>");
}

fn render(panels: &[Value], industry: Option<&str>, q: &str) -> String {
    let mut out = String::new();
    hero(&mut out, panels, industry);
    if industry.is_some() {
        out.push_str(r#"<div class="desk-grid">"#);
        for panel in panels {
            card(&mut out, panel, false, false);
        }
        out.push_str("</div>");
    } else {
        let mut sections = String::new();
        let mut pills = String::new();
        let _ = write!(
            out,
            r#"<form class="desk-filter" role="search"><input type="search" name="q" aria-label="Search forecasts" placeholder="Search forecasts" value="{}"><div class="desk-tabs" role="group" aria-label="Group" hidden><button type="button" data-group="" aria-pressed="true">All <span>{}</span></button>"#,
            esc(q),
            panels.len()
        );
        let needle = q.to_lowercase();
        let mut any = false;
        for (index, (name, _)) in GROUPS.iter().enumerate() {
            let members: Vec<_> = panels.iter().filter(|p| group(p) == index).collect();
            if members.is_empty() {
                continue;
            }
            let slug = topic_slug(name);
            let label = esc(name);
            let count = members.len();
            let _ = write!(
                out,
                r#"<button type="button" data-group="{slug}">{label} <span>{count}</span></button>"#
            );
            let _ = write!(
                pills,
                r#"<div class="desk-tabs desk-pills" role="group" aria-label="{label} industries" data-pills="{slug}" hidden><button type="button" data-sector="">All {label} <span>{count}</span></button>"#
            );
            let mut counts = BTreeMap::new();
            for p in &members {
                *counts.entry(field(p, "industry")).or_insert(0usize) += 1;
            }
            let mut counts: Vec<_> = counts.into_iter().collect();
            counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            for (sector, n) in counts {
                let _ = write!(
                    pills,
                    r#"<button type="button" data-sector="{}">{} <span>{n}</span></button>"#,
                    esc(&topic_slug(sector)),
                    esc(sector)
                );
            }
            pills.push_str("</div>");
            let mut charts = String::new();
            let mut sparse = String::new();
            let mut visible = 0;
            let mut short = 0;
            for p in members {
                let hide = !search_text(p).contains(&needle);
                visible += usize::from(!hide);
                if is_sparse(p) {
                    short += usize::from(!hide);
                    card(&mut sparse, p, true, hide);
                } else {
                    card(&mut charts, p, false, hide);
                }
            }
            any |= visible > 0;
            let _ = write!(
                sections,
                r#"<section class="desk-section" data-section="{slug}"{}><h2>{label} <span>{visible:02}</span></h2><div class="desk-grid">{charts}</div>"#,
                hidden(visible == 0)
            );
            if !sparse.is_empty() {
                let _ = write!(
                    sections,
                    r#"<div class="desk-short"{}><h3>Outlooks at a glance · <span>{short}</span></h3>{sparse}</div>"#,
                    hidden(short == 0)
                );
            }
            sections.push_str("</section>");
        }
        let _ = write!(
            out,
            r#"</div>{pills}</form>{sections}<p class="desk-empty" role="status"{}>No forecasts match “{}”.</p>"#,
            hidden(any),
            esc(q)
        );
    }
    out.push_str(DIALOG);
    out.push_str("</div></div>");
    out
}

fn hidden(hide: bool) -> &'static str {
    if hide { " hidden" } else { "" }
}
fn search_text(p: &Value) -> String {
    let tags = items(p, "tags")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{} {} {} {tags}",
        field(p, "industry"),
        field(p, "title"),
        field(p, "note")
    )
    .to_lowercase()
}

fn series(p: &Value) -> impl Iterator<Item = (&'static str, &Value)> {
    items(p, "snapshot")
        .iter()
        .map(|line| ("snapshot", line))
        .chain(
            p.get("projection")
                .filter(|s| s.is_object())
                .map(|s| ("projection", s)),
        )
        .chain(items(p, "earlier").iter().map(|line| ("earlier", line)))
}

fn is_sparse(p: &Value) -> bool {
    items(p, "live").is_empty()
        && series(p)
            .map(|(_, s)| items(s, "points").len())
            .sum::<usize>()
            < 3
}

fn figure(p: &Value, point: &Value) -> String {
    let Some(v) = point["value"].as_f64() else {
        return "—".to_owned();
    };
    let n = if v.abs() >= 100.0 {
        v.round()
    } else {
        (v * 100.).round() / 100.
    };
    let mut digits = n.abs().to_string();
    if n.abs() >= 1000. && digits.len() < 20 {
        for i in (1..digits.len()).rev().skip(2).step_by(3) {
            digits.insert(i, ',');
        }
    }
    format!(
        "{}{}{}{}",
        esc(field(p, "prefix")),
        if n < 0. { "-" } else { "" },
        digits,
        esc(field(p, "suffix"))
    )
}

fn card(out: &mut String, p: &Value, sparse: bool, hide: bool) {
    let name = field(p, "industry");
    let sector = component(&topic_slug(name));
    let title = esc(field(p, "title"));
    let link = format!(r#"<a href="/forecasts/{sector}">{}</a>"#, esc(name));
    let _ = write!(
        out,
        r#"<article class="desk-card" data-industry="{sector}" data-search="{}" data-slug="{}" data-prefix="{}" data-suffix="{}"{}{}>"#,
        esc(&search_text(p)),
        esc(field(p, "slug")),
        esc(field(p, "prefix")),
        esc(field(p, "suffix")),
        if items(p, "live").is_empty() {
            ""
        } else {
            " data-live"
        },
        hidden(hide)
    );
    if sparse {
        let values = series(p)
            .filter(|(kind, _)| *kind != "earlier")
            .flat_map(|(_, s)| items(s, "points"))
            .map(|pt| format!("{} ({})", figure(p, pt), esc(field(pt, "x"))))
            .collect::<Vec<_>>()
            .join(" → ");
        let _ = write!(
            out,
            r#"<details><summary><span><small>{}</small>{title}</span><b>{values}</b></summary>{link} forecasts"#,
            esc(name)
        );
    } else {
        let _ = write!(
            out,
            r#"<button type="button" class="desk-expand" aria-label="Expand {title}" hidden><svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><path d="M2 6V2h4m4 0h4v4m0 4v4h-4m-4 0H2v-4"/></svg></button><small>Industry forecast · {link}</small><h3>{title}</h3><div class="desk-chart"></div>"#
        );
    }
    out.push_str(r#"<div class="desk-lines">"#);
    for (kind, line) in series(p) {
        let points = items(line, "points");
        let Some(pt) = (if kind == "projection" {
            points.first()
        } else {
            points.last()
        }) else {
            continue;
        };
        let label = esc(field(line, "label"));
        let label = if let Some(id) = line["pinId"].as_i64().filter(|i| *i > 0) {
            format!(r#"<a href="/pin/{id}">{label}</a>"#)
        } else {
            label
        };
        let reading = format!(
            r#"<span>{label}</span><b>{}</b><span class="desk-period">{}</span>"#,
            figure(p, pt),
            esc(field(pt, "x"))
        );
        if points.len() == 1 {
            if let Some(value) = pt["value"].as_f64() {
                let _ = write!(
                    out,
                    r#"<div data-line="{kind}" data-value="{value}" class="desk-reading">{reading}</div>"#
                );
            }
            continue;
        }
        let _ = write!(
            out,
            r#"<details data-line="{kind}"><summary class="desk-reading">{reading}</summary><div class="desk-history"><table><caption>{kind}</caption><tbody>"#
        );
        for pt in points {
            if let Some(value) = pt["value"].as_f64() {
                let _ = write!(
                    out,
                    r#"<tr data-value="{value}"><th scope="row">{}</th><td>{}</td></tr>"#,
                    esc(field(pt, "x")),
                    figure(p, pt)
                );
            }
        }
        out.push_str("</tbody></table></div></details>");
    }
    out.push_str("</div>");
    if !field(p, "note").is_empty() {
        let _ = write!(out, "<p>{}</p>", esc(field(p, "note")));
    }
    let sources = items(p, "sources");
    if !sources.is_empty() {
        let _ = write!(
            out,
            r#"<details class="desk-sources"><summary>Sources ({})</summary>"#,
            sources.len()
        );
        for s in sources {
            let url = field(s, "url");
            let label = esc(field(s, "label"));
            if safe_url(url) {
                let _ = write!(
                    out,
                    r#"<a href="{}" target="_blank" rel="noopener noreferrer">{label}</a>"#,
                    esc(url)
                );
            } else {
                out.push_str(&label);
            }
            if !field(s, "date").is_empty() {
                let _ = write!(out, " · {}", esc(field(s, "date")));
            }
            let quote = field(s, "quote");
            if !quote.is_empty() {
                let _ = write!(out, "<blockquote>“{}”</blockquote>", esc(quote));
            } else {
                out.push_str("<br>");
            }
        }
        out.push_str("</details>");
    }
    if let Some(day) = field(p, "checkedAt").get(..10) {
        let _ = write!(out, r#"<footer>Checked {}</footer>"#, esc(day));
    }
    if sparse {
        out.push_str("</details>");
    }
    out.push_str("</article>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forecast_groups_and_search_preserve_sparse_and_detailed_figures() {
        let p = json!({"industry":"AI","title":"Spending <up>","slug":"spending","tags":["Computing"],"prefix":"$","suffix":"B","projection":{"label":"Source","points":[{"x":"2028","value":1203}]}, "sources":[{"label":"Publisher","url":"https://example.com/data","quote":"A < B"}]});
        assert!(is_sparse(&p));
        let live = json!({"industry":"Other","slug":"live","live":[{"fredId":"RAMPAIALL"}]});
        assert!(!is_sparse(&live));
        let html = render(&[p.clone(), live], None, "Computing");
        assert!(html.contains(r#"data-section="technology-ai"><h2>"#));
        assert!(html.contains(r#"data-section="space-science" hidden"#));
        assert!(html.contains("Outlooks at a glance"));
        assert!(html.contains("Spending &lt;up&gt;"));
        assert!(html.contains("A &lt; B"));
        assert!(html.contains("$1,203B (2028)"));
        assert!(html.contains(r#"href="/forecasts/ai""#));
        assert!(html.contains("<span>1</span>publishers"));
        let detail = render(&[p], Some("AI"), "");
        assert!(detail.contains("All forecasts"));
        assert!(
            detail.contains("THE NUMBERS, WITH RECEIPTS.")
                && detail.contains("<h1>AI forecasts</h1>")
        );
        assert!(detail.contains("desk-chart"));
        assert!(!detail.contains("desk-short"));
    }

    #[test]
    fn historical_series_preserve_pin_links_and_reject_unsafe_sources() {
        let p = json!({"industry":"Travel","slug":"passengers","snapshot":[{"label":"Reported","pinId":8,"points":[{"x":"2025","value":5.1}]}],"earlier":[{"label":"Older","points":[{"x":"2024","value":4.8},{"x":"2025","value":5}]}],"sources":[{"url":"javascript:alert(1)","label":"Unavailable"}]});
        assert!(!is_sparse(&p));
        let html = render(&[p], None, "");
        assert!(html.contains(r#"href="/pin/8""#));
        assert!(html.contains(r#"<div data-line="snapshot" data-value="5.1""#));
        assert!(html.contains(r#"<details data-line="earlier""#));
        assert_eq!(html.matches("<tr data-value").count(), 2);
        assert!(html.contains("Unavailable"));
        assert!(!html.contains("javascript:"));
    }
}
