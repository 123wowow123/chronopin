use super::*;

fn platform(key: &str) -> (&str, &str) {
    match key {
        "windows" => ("Windows", "windows"),
        "macos" => ("macOS", "apple"),
        "linux" => ("Linux", "linux"),
        "ps5" => ("PlayStation 5", "playstation"),
        "ps4" => ("PlayStation 4", "playstation"),
        "ps3" => ("PlayStation 3", "playstation"),
        "xbox-series" => ("Xbox Series X|S", "xbox"),
        "xbox-one" => ("Xbox One", "xbox"),
        "xbox-360" => ("Xbox 360", "xbox"),
        "switch" => ("Nintendo Switch", "switch"),
        "switch2" => ("Nintendo Switch 2", "switch"),
        "steam-deck" => ("Steam Deck", "steamdeck"),
        _ => (key, ""),
    }
}

// Simple Icons v16.34 (CC0), as in PlatformLogo.
fn logo(family: &str) -> String {
    let path = match family {
        "apple" => {
            "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701"
        }
        "linux" => {
            "M12.504 0c-.155 0-.315.008-.48.021-4.226.333-3.105 4.807-3.17 6.298-.076 1.092-.3 1.953-1.05 3.02-.885 1.051-2.127 2.75-2.716 4.521-.278.832-.41 1.684-.287 2.489a.424.424 0 00-.11.135c-.26.268-.45.6-.663.839-.199.199-.485.267-.797.4-.313.136-.658.269-.864.68-.09.189-.136.394-.132.602 0 .199.027.4.055.536.058.399.116.728.04.97-.249.68-.28 1.145-.106 1.484.174.334.535.47.94.601.81.2 1.91.135 2.774.6.926.466 1.866.67 2.616.47.526-.116.97-.464 1.208-.946.587-.003 1.23-.269 2.26-.334.699-.058 1.574.267 2.577.2.025.134.063.198.114.333l.003.003c.391.778 1.113 1.132 1.884 1.071.771-.06 1.592-.536 2.257-1.306.631-.765 1.683-1.084 2.378-1.503.348-.199.629-.469.649-.853.023-.4-.2-.811-.714-1.376v-.097l-.003-.003c-.17-.2-.25-.535-.338-.926-.085-.401-.182-.786-.492-1.046h-.003c-.059-.054-.123-.067-.188-.135a.357.357 0 00-.19-.064c.431-1.278.264-2.55-.173-3.694-.533-1.41-1.465-2.638-2.175-3.483-.796-1.005-1.576-1.957-1.56-3.368.026-2.152.236-6.133-3.544-6.139zm.529 3.405h.013c.213 0 .396.062.584.198.19.135.33.332.438.533.105.259.158.459.166.724 0-.02.006-.04.006-.06v.105a.086.086 0 01-.004-.021l-.004-.024a1.807 1.807 0 01-.15.706.953.953 0 01-.213.335.71.71 0 00-.088-.042c-.104-.045-.198-.064-.284-.133a1.312 1.312 0 00-.22-.066c.05-.06.146-.133.183-.198.053-.128.082-.264.088-.402v-.02a1.21 1.21 0 00-.061-.4c-.045-.134-.101-.2-.183-.333-.084-.066-.167-.132-.267-.132h-.016c-.093 0-.176.03-.262.132a.8.8 0 00-.205.334 1.18 1.18 0 00-.09.4v.019c.002.089.008.179.02.267-.193-.067-.438-.135-.607-.202a1.635 1.635 0 01-.018-.2v-.02a1.772 1.772 0 01.15-.768c.082-.22.232-.406.43-.533a.985.985 0 01.594-.2zm-2.962.059h.036c.142 0 .27.048.399.135.146.129.264.288.344.465.09.199.14.4.153.667v.004c.007.134.006.2-.002.266v.08c-.03.007-.056.018-.083.024-.152.055-.274.135-.393.2.012-.09.013-.18.003-.267v-.015c-.012-.133-.04-.2-.082-.333a.613.613 0 00-.166-.267.248.248 0 00-.183-.064h-.021c-.071.006-.13.04-.186.132a.552.552 0 00-.12.27.944.944 0 00-.023.33v.015c.012.135.037.2.08.334.046.134.098.2.166.268.01.009.02.018.034.024-.07.057-.117.07-.176.136a.304.304 0 01-.131.068 2.62 2.62 0 01-.275-.402 1.772 1.772 0 01-.155-.667 1.759 1.759 0 01.08-.668 1.43 1.43 0 01.283-.535c.128-.133.26-.2.418-.2zm1.37 1.706c.332 0 .733.065 1.216.399.293.2.523.269 1.052.468h.003c.255.136.405.266.478.399v-.131a.571.571 0 01.016.47c-.123.31-.516.643-1.063.842v.002c-.268.135-.501.333-.775.465-.276.135-.588.292-1.012.267a1.139 1.139 0 01-.448-.067 3.566 3.566 0 01-.322-.198c-.195-.135-.363-.332-.612-.465v-.005h-.005c-.4-.246-.616-.512-.686-.71-.07-.268-.005-.47.193-.6.224-.135.38-.271.483-.336.104-.074.143-.102.176-.131h.002v-.003c.169-.202.436-.47.839-.601.139-.036.294-.065.466-.065zm2.8 2.142c.358 1.417 1.196 3.475 1.735 4.473.286.534.855 1.659 1.102 3.024.156-.005.33.018.513.064.646-1.671-.546-3.467-1.089-3.966-.22-.2-.232-.335-.123-.335.59.534 1.365 1.572 1.646 2.757.13.535.16 1.104.021 1.67.067.028.135.06.205.067 1.032.534 1.413.938 1.23 1.537v-.043c-.06-.003-.12 0-.18 0h-.016c.151-.467-.182-.825-1.065-1.224-.915-.4-1.646-.336-1.77.465-.008.043-.013.066-.018.135-.068.023-.139.053-.209.064-.43.268-.662.669-.793 1.187-.13.533-.17 1.156-.205 1.869v.003c-.02.334-.17.838-.319 1.35-1.5 1.072-3.58 1.538-5.348.334a2.645 2.645 0 00-.402-.533 1.45 1.45 0 00-.275-.333c.182 0 .338-.03.465-.067a.615.615 0 00.314-.334c.108-.267 0-.697-.345-1.163-.345-.467-.931-.995-1.788-1.521-.63-.4-.986-.87-1.15-1.396-.165-.534-.143-1.085-.015-1.645.245-1.07.873-2.11 1.274-2.763.107-.065.037.135-.408.974-.396.751-1.14 2.497-.122 3.854a8.123 8.123 0 01.647-2.876c.564-1.278 1.743-3.504 1.836-5.268.048.036.217.135.289.202.218.133.38.333.59.465.21.201.477.335.876.335.039.003.075.006.11.006.412 0 .73-.134.997-.268.29-.134.52-.334.74-.4h.005c.467-.135.835-.402 1.044-.7zm2.185 8.958c.037.6.343 1.245.882 1.377.588.134 1.434-.333 1.791-.765l.211-.01c.315-.007.577.01.847.268l.003.003c.208.199.305.53.391.876.085.4.154.78.409 1.066.486.527.645.906.636 1.14l.003-.007v.018l-.003-.012c-.015.262-.185.396-.498.595-.63.401-1.746.712-2.457 1.57-.618.737-1.37 1.14-2.036 1.191-.664.053-1.237-.2-1.574-.898l-.005-.003c-.21-.4-.12-1.025.056-1.69.176-.668.428-1.344.463-1.897.037-.714.076-1.335.195-1.814.12-.465.308-.797.641-.984l.045-.022zm-10.814.049h.01c.053 0 .105.005.157.014.376.055.706.333 1.023.752l.91 1.664.003.003c.243.533.754 1.064 1.189 1.637.434.598.77 1.131.729 1.57v.006c-.057.744-.48 1.148-1.125 1.294-.645.135-1.52.002-2.395-.464-.968-.536-2.118-.469-2.857-.602-.369-.066-.61-.2-.723-.4-.11-.2-.113-.602.123-1.23v-.004l.002-.003c.117-.334.03-.752-.027-1.118-.055-.401-.083-.71.043-.94.16-.334.396-.4.69-.533.294-.135.64-.202.915-.47h.002v-.002c.256-.268.445-.601.668-.838.19-.201.38-.336.663-.336zm7.159-9.074c-.435.201-.945.535-1.488.535-.542 0-.97-.267-1.28-.466-.154-.134-.28-.268-.373-.335-.164-.134-.144-.333-.074-.333.109.016.129.134.199.2.096.066.215.2.36.333.292.2.68.467 1.167.467.485 0 1.053-.267 1.398-.466.195-.135.445-.334.648-.467.156-.136.149-.267.279-.267.128.016.034.134-.147.332a8.097 8.097 0 01-.69.468zm-1.082-1.583V5.64c-.006-.02.013-.042.029-.05.074-.043.18-.027.26.004.063 0 .16.067.15.135-.006.049-.085.066-.135.066-.055 0-.092-.043-.141-.068-.052-.018-.146-.008-.163-.065zm-.551 0c-.02.058-.113.049-.166.066-.047.025-.086.068-.14.068-.05 0-.13-.02-.136-.068-.01-.066.088-.133.15-.133.08-.031.184-.047.259-.005.019.009.036.03.03.05v.02h.003z"
        }
        "playstation" => {
            "M8.984 2.596v17.547l3.915 1.261V6.688c0-.69.304-1.151.794-.991.636.18.76.814.76 1.505v5.875c2.441 1.193 4.362-.002 4.362-3.152 0-3.237-1.126-4.675-4.438-5.827-1.307-.448-3.728-1.186-5.39-1.502zm4.656 16.241l6.296-2.275c.715-.258.826-.625.246-.818-.586-.192-1.637-.139-2.357.123l-4.205 1.5V14.98l.24-.085s1.201-.42 2.913-.615c1.696-.18 3.785.03 5.437.661 1.848.601 2.04 1.472 1.576 2.072-.465.6-1.622 1.036-1.622 1.036l-8.544 3.107V18.86zM1.807 18.6c-1.9-.545-2.214-1.668-1.352-2.32.801-.586 2.16-1.052 2.16-1.052l5.615-2.013v2.313L4.205 17c-.705.271-.825.632-.239.826.586.195 1.637.15 2.343-.12L8.247 17v2.074c-.12.03-.256.044-.39.073-1.939.331-3.996.196-6.038-.479z"
        }
        "steamdeck" => {
            "M8.999 0v4.309c4.242 0 7.694 3.45 7.694 7.691s-3.452 7.691-7.694 7.691V24c6.617 0 12-5.383 12-12s-5.383-12-12-12Zm0 6.011c-3.313 0-6 2.687-5.998 6a5.999 5.999 0 1 0 5.998-6z"
        }
        "windows" | "xbox" | "switch" => {
            return format!(r#"<img width="16" height="16" alt="" src="/platforms/{family}.svg">"#);
        }
        _ => return String::new(),
    };
    format!(
        r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="{path}"/></svg>"#
    )
}

fn refine(key: &str, value: &str) -> String {
    query(&Params::from([("q".into(), format!(r#"{key}:"{value}""#))]))
}

pub(super) fn game_info(out: &mut String, row: &Value) {
    let rating = field(row, "maturityRating");
    let platforms = items(row, "platforms");
    if rating.is_empty() && platforms.is_empty() {
        return;
    }
    out.push_str(r#"<section class="pin-game" aria-label="Game details">"#);
    if !rating.is_empty() {
        let desc = items(row, "descriptors")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let _ = write!(
            out,
            r#"<h2>Maturity rating</h2><a href="/search?{}"><strong>{} {}</strong><span>{}</span></a>"#,
            refine("rated", rating),
            esc(field(row, "maturityBoard")),
            esc(rating),
            esc(&desc)
        );
    }
    if !platforms.is_empty() {
        out.push_str("<h2>Platforms</h2><ul>");
        for key in platforms.iter().filter_map(Value::as_str) {
            let (label, family) = platform(key);
            let _ = write!(
                out,
                r#"<li><a href="/search?{}">{}{}</a></li>"#,
                refine("platform", key),
                logo(family),
                esc(label)
            );
        }
        out.push_str("</ul>");
    }
    out.push_str("</section>");
}

#[test]
fn rating_and_platform_links_use_stored_keys() {
    let mut out = String::new();
    game_info(
        &mut out,
        &json!({"maturityRating":"T","maturityBoard":"ESRB","descriptors":["Adventure","<unsafe>"],"platforms":["ps5","xbox-series"]}),
    );
    assert!(out.contains("ESRB T") && out.contains("PlayStation 5") && !out.contains("<unsafe>"));
    assert!(out.contains("platform%3A%22ps5%22") && out.contains("/platforms/xbox.svg"));
}

fn cumulative(row: &Value) -> bool {
    let period = field(row, "period").to_ascii_lowercase();
    period.contains("life to date") || period.contains("shipped to date")
}

fn amount(value: f64, currency: &str) -> String {
    let (scale, unit) = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")]
        .into_iter()
        .find(|(scale, _)| value >= *scale)
        .unwrap_or((1.0, ""));
    let value = (value / scale * 100.).round() / 100.;
    match currency {
        "" => format!("{value}{unit}"),
        "USD" => format!("${value}{unit}"),
        _ => format!("{} {value}{unit}", esc(currency)),
    }
}

// A December total supplies a boundary. Never apportion a gap across years.
fn segments(row: &Value, group: &[&Value]) -> Vec<(String, f64)> {
    let total = row["value"].as_f64().unwrap_or_default();
    let date = field(row, "asOf");
    let year = |r: &Value| field(r, "asOf").get(..4)?.parse::<u32>().ok();
    let Some(end) = year(row) else {
        return vec![(String::new(), total)];
    };
    if !cumulative(row) {
        return vec![(end.to_string(), total)];
    }
    let mut start = end;
    let mut boundaries = BTreeMap::new();
    for r in group
        .iter()
        .rev()
        .filter(|r| cumulative(r) && field(r, "asOf") <= date)
    {
        if let Some(y) = year(r) {
            start = start.min(y);
            if field(r, "asOf").get(5..7) == Some("12") {
                boundaries.insert(y, r["value"].as_f64().unwrap_or_default().min(total));
            }
        }
    }
    boundaries.insert(end, total);
    let mut pieces = vec![];
    let mut prior: f64 = 0.;
    for (y, n) in boundaries {
        if n > prior {
            let label = if start < y {
                format!("{start}–{y}")
            } else {
                y.to_string()
            };
            pieces.push((label, n - prior));
        }
        prior = prior.max(n);
        start = y + 1;
    }
    pieces
}

pub(super) fn sales(out: &mut String, rows: &[Value]) {
    let mut groups = BTreeMap::new();
    for r in rows.iter().filter(|r| r["value"].is_number()) {
        groups
            .entry((field(r, "metric"), field(r, "currency"), field(r, "scope")))
            .or_insert_with(Vec::new)
            .push(r);
    }
    if groups.is_empty() {
        return;
    }
    out.push_str(r#"<section class="pin-sales"><h2>Sales figures</h2>"#);
    for ((metric, currency, scope), entries) in groups {
        let latest = entries[0];
        let title = if metric == "units" {
            "Units sold"
        } else {
            "Revenue"
        };
        let meta = [field(latest, "period"), field(latest, "asOf")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let _ = write!(
            out,
            r#"<div class="sales-group"><strong>{}</strong><span>{title}{}</span><small>{}</small>"#,
            amount(latest["value"].as_f64().unwrap(), currency),
            if scope.is_empty() {
                String::new()
            } else {
                format!(" · {}", esc(scope))
            },
            esc(&meta)
        );
        if entries.len() == 1 {
            source(out, latest);
        } else {
            let max = entries
                .iter()
                .filter_map(|r| r["value"].as_f64())
                .fold(f64::EPSILON, f64::max);
            let mut seen_total = false;
            for row in &entries {
                if cumulative(row) && std::mem::replace(&mut seen_total, true) {
                    continue;
                }
                let value = row["value"].as_f64().unwrap();
                let period = row["period"].as_str().unwrap_or(field(row, "asOf"));
                let _ = write!(
                    out,
                    r#"<div class="sales-row"><span>{}</span><b>{}</b><div class="sales-bar" style="width:{:.2}%">"#,
                    esc(period),
                    amount(value, currency),
                    (value / max * 100.).max(3.)
                );
                for (label, n) in segments(row, &entries) {
                    let tip = format!("{label} {}", amount(n, currency));
                    let _ = write!(
                        out,
                        r#"<span role="img" tabindex="0" title="{tip}" aria-label="{tip}" data-gap="{}" style="flex-grow:{n}"></span>"#,
                        label.contains('–')
                    );
                }
                out.push_str("</div>");
                source(out, row);
                out.push_str("</div>");
            }
        }
        out.push_str("</div>");
    }
    out.push_str("</section>");
}

#[test]
fn sales_preserve_unknown_years() {
    let a = json!({"period":"Shipped to date","asOf":"2023-12-31","value":25});
    let b = json!({"period":"Shipped to date","asOf":"2026-06-30","value":100});
    assert_eq!(
        segments(&b, &[&b, &a]),
        vec![("2023".into(), 25.), ("2024–2026".into(), 75.)]
    );
    assert_eq!(amount(97_900_000., ""), "97.9M");
}
