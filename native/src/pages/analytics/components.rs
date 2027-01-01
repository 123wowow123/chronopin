use super::*;
use regex::Regex;
use std::sync::LazyLock;

// Restrict the lookup to component pins. Project only the hardware
// specifications needed to identify each chart, never the full description.
pub(super) const PROJECTION: &str = r#"(
 WITH patterns AS (
    SELECT '\m(RTX[ -]?50[5-9]0|RX[ -]?90[67]0|RAM (prices?|kits?|modules?)\M)' AS gpu_ram,
           '\m(i9[ -]14900K|i7[ -]14700K|Ultra 9 285K|Ultra 7 270K Plus|5800X3D|DDR[45]|SSDs?|NVMe|solid[- ]state drives?)\M' AS model
 )
 SELECT CASE WHEN EXISTS (
    SELECT FROM "Pin" p WHERE p.id=$1 AND (p.title ~* gpu_ram OR p.title ~* model OR p.description ~* model)
 ) THEN jsonb_build_object(
 'history',(SELECT jsonb_agg(line) FROM "IndustryForecast" f CROSS JOIN LATERAL jsonb_array_elements(f.snapshot) line
     WHERE f.slug IN ('pc-retail-rtx','pc-retail-radeon','pc-retail-cpu','pc-retail-ram','pc-retail-ssd')),
 'pins',(SELECT jsonb_agg(related) FROM (
    SELECT p.id,p.title,
       (SELECT string_agg(coalesce(parts[1],parts[2]),' ' ORDER BY ord) FROM
        regexp_matches(p.description, model || '|\m(SATA|\d+\s*[GT]B)\M', 'gi')
        WITH ORDINALITY AS spec(parts,ord)) AS description
    FROM "Pin" p
    WHERE p.id<>$1 AND p."utcDeletedDateTime" IS NULL
      AND (p.title ~* gpu_ram OR p.title ~* model OR p.description ~* model)
      AND NOT EXISTS(SELECT FROM "PinNotInterested" WHERE "userId"=$2 AND "pinId"=p.id)
      AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p."companyId")
      AND NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,p."userId"),(p."userId",$2)))
    ORDER BY p.id DESC LIMIT 100
 ) related)) END FROM patterns
)"#;

// TechSpot US desktop GPU lows, then store lows for processors and
// in-stock medians for memory and storage. Superseded by dated readings.
const MONTHS: [&str; 4] = ["2026-07", "2026-08", "2026-09", "2026-10"];
const DATES: [&str; 4] = ["2026-10-01", "2026-11-01", "2026-12-01", "2026-12-26"];
const SEEDS: &[(&str, [f64; 4])] = &[
    ("RTX 5050", [290.0, 300.0, 310.0, 420.0]),
    ("RTX 5060", [340.0, 450.0, 450.0, 450.0]),
    ("RTX 5060 Ti 8GB", [360.0, 500.0, 500.0, 530.0]),
    ("RTX 5060 Ti 16GB", [570.0, 730.0, 780.0, 790.0]),
    ("RTX 5070", [600.0, 800.0, 840.0, 900.0]),
    ("RTX 5070 Ti", [960.0, 1050.0, 1120.0, 1250.0]),
    ("RTX 5080", [1250.0, 1550.0, 1580.0, 2200.0]),
    ("RTX 5090", [3980.0, 4900.0, 6890.0, 9400.0]),
    ("RX 9060 XT 8GB", [360.0, 360.0, 450.0, 500.0]),
    ("RX 9060 XT 16GB", [450.0, 460.0, 500.0, 620.0]),
    ("RX 9070", [620.0, 630.0, 650.0, 700.0]),
    ("RX 9070 XT", [690.0, 750.0, 790.0, 870.0]),
    ("Core i9-14900K", [439.99, 429.99, 339.99, 349.99]),
    ("Core i7-14700K", [359.99, 389.99, 299.0, 269.99]),
    ("Core Ultra 9 285K", [499.99, 479.99, 379.99, 379.99]),
    ("Core Ultra 7 270K Plus", [299.99, 299.99, 249.99, 269.99]),
    ("Ryzen 7 5800X3D", [319.99, 319.99, 279.99, 299.99]),
    ("DDR4 · 16 GB", [143.99, 154.99, 140.99, 134.99]),
    ("DDR4 · 32 GB", [260.99, 263.49, 249.99, 249.99]),
    ("DDR4 · 64 GB", [714.99, 664.99, 454.99, 427.6]),
    ("DDR5 · 16 GB", [267.99, 289.99, 294.99, 292.49]),
    ("DDR5 · 32 GB", [549.99, 569.99, 587.49, 577.99]),
    ("DDR5 · 48 GB", [739.99, 826.99, 914.99, 999.99]),
    ("DDR5 · 64 GB", [1180.0, 1293.0, 1360.0, 1319.0]),
    ("DDR5 · 96 GB", [1550.0, 1550.0, 2100.0, 2450.0]),
    ("DDR5 · 128 GB", [3500.0, 3900.0, 3500.0, 3146.0]),
    ("NVMe · 1 TB", [197.5, 199.99, 199.99, 199.99]),
    ("NVMe · 2 TB", [336.99, 374.99, 379.99, 359.99]),
    ("NVMe · 4 TB", [649.99, 719.76, 699.99, 719.99]),
    ("NVMe · 8 TB", [2100.0, 1920.0, 1920.0, 2025.0]),
    ("SATA · 2 TB", [299.99, 349.99, 324.99, 354.99]),
];
static CPUS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    vec![
        (
            Regex::new(r"(?i)\bi9[ -]14900K\b").unwrap(),
            "Core i9-14900K",
        ),
        (
            Regex::new(r"(?i)\bi7[ -]14700K\b").unwrap(),
            "Core i7-14700K",
        ),
        (
            Regex::new(r"(?i)\bUltra 9 285K\b").unwrap(),
            "Core Ultra 9 285K",
        ),
        (
            Regex::new(r"(?i)\bUltra 7 270K Plus\b").unwrap(),
            "Core Ultra 7 270K Plus",
        ),
        (Regex::new(r"(?i)\b5800X3D\b").unwrap(), "Ryzen 7 5800X3D"),
    ]
});
macro_rules! re {
    ($exp:literal) => {{
        static PAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(concat!("(?i)", $exp)).unwrap());
        &*PAT
    }};
}
fn models(pin: &Value) -> Vec<&'static str> {
    let title = pin["originalTitle"]
        .as_str()
        .unwrap_or_else(|| field(pin, "title"));
    let text = format!(
        "{title} {}",
        re!(r"<[^>]+>").replace_all(field(pin, "description"), " ")
    );
    let mut result = Vec::new();
    if !re!(r"\b(laptops?|notebooks?|mobile|rentals?|renting|cloud|per hour)\b").is_match(title) {
        for c in re!(r"\b(RTX|RX)[ -]?(\d{4})(?:\s*(Ti|XT|GRE|SUPER|D))?\b(?:\s*\(?(\d+)\s*GB\b)?")
            .captures_iter(title)
        {
            let key = format!(
                "{} {} {}",
                &c[1],
                &c[2],
                c.get(3).map_or("", |m| m.as_str())
            );
            for &(name, _) in SEEDS {
                let (base, size) = name
                    .rsplit_once(' ')
                    .filter(|(_, size)| size.ends_with("GB"))
                    .unwrap_or((name, ""));
                if base.eq_ignore_ascii_case(key.trim())
                    && (size.is_empty()
                        || c.get(4)
                            .is_none_or(|m| size.strip_suffix("GB") == Some(m.as_str())))
                    && !result.contains(&name)
                {
                    result.push(name);
                }
            }
        }
    }
    if re!(r"\b(laptops?|notebooks?|mobile|rentals?|cloud|SO-?DIMM|servers?)\b").is_match(title) {
        return result;
    }
    for (pattern, name) in CPUS.iter() {
        if pattern.is_match(&text) {
            result.push(*name);
        }
    }
    let ram = re!(r"\bDDR[45]\b")
        .find(&text)
        .map(|m| m.as_str().to_uppercase())
        .or_else(|| {
            re!(r"\bRAM (prices?|kits?|modules?)\b")
                .is_match(title)
                .then(|| "DDR5".into())
        });
    if let Some(kind) = ram
        && !re!(r"\b(LPDDR|GDDR|ECC|RDIMM)").is_match(title)
    {
        let size = re!(r"\b(\d+)\s*GB\b")
            .captures(&text)
            .and_then(|c| c.get(1))
            .map_or("32", |m| m.as_str());
        let key = format!("{kind} · {size} GB");
        if let Some(&(name, _)) = SEEDS.iter().find(|(n, _)| *n == key) {
            result.push(name);
        }
    }
    if re!(r"\b(SSDs?|NVMe|solid[- ]state drives?)\b").is_match(&text)
        && !re!(r"\b(portable|external|enterprise|USB)\b").is_match(title)
        && !re!(r"\b\d+\s*GB\s+(NVMe |SATA )?SSD").is_match(&text)
    {
        let kind = if re!(r"\bSATA\b").is_match(&text) {
            "SATA"
        } else {
            "NVMe"
        };
        let size = re!(r"\b(\d+)\s*TB\b")
            .captures(&text)
            .and_then(|c| c.get(1))
            .map_or("2", |m| m.as_str());
        let key = format!("{kind} · {size} TB");
        if let Some(&(name, _)) = SEEDS.iter().find(|(n, _)| *n == key) {
            result.push(name);
        }
    }
    result
}
fn chart(out: &mut String, name: &str, history: &[Value]) {
    let Some((_, seed)) = SEEDS.iter().find(|(n, _)| *n == name) else {
        return;
    };
    let (kind, host, path) = match name.split_whitespace().next().unwrap_or_default() {
        "RTX" => ("GPU", "rtx.live", "gpus/geforce-"),
        "RX" => ("GPU", "vga.live", "gpus/radeon-"),
        "Core" | "Ryzen" => ("CPU", "cpu.live", "processors/"),
        "DDR4" | "DDR5" => ("RAM", "rams.live", ""),
        _ => ("SSD", "ssd.live", ""),
    };
    let gpu = kind == "GPU";
    let mut series = BTreeMap::new();
    for line in history.iter().filter(|line| field(line, "label") == name) {
        for point in items(line, "points") {
            let x = field(point, "x");
            if x.len() == 10
                && x.is_ascii()
                && NaiveDate::parse_from_str(x, "%Y-%m-%d").is_ok()
                && let Some(value) = point["value"].as_f64().filter(|v| *v > 0.)
            {
                series.insert(x, value);
            }
        }
    }
    let first = series.keys().next().copied();
    for (date, &value) in (if gpu { MONTHS } else { DATES }).into_iter().zip(seed) {
        if first.is_none_or(|f| date < &f[..date.len()]) {
            series.insert(date, value);
        }
    }
    while series.len() > 4 {
        series.pop_first();
    }
    let peak = series.values().copied().fold(0., f64::max);
    let label = match kind {
        "GPU" => "Lowest US prices for in-stock cards",
        "CPU" => "Lowest US price",
        _ => "US market median",
    };
    let (start, lo) = series.first_key_value().unwrap();
    let (end, hi) = series.last_key_value().unwrap();
    let years = if start[..4] == end[..4] {
        start[..4].to_owned()
    } else {
        format!("{}–{}", &start[..4], &end[..4])
    };
    let model = if gpu {
        name.to_owned()
    } else {
        format!("{kind} · {name}")
    };
    let _ = write!(
        out,
        "<div><h2>{label} · USD · {years}</h2><h3><bdi>{model}</bdi>"
    );
    if series.len() > 1 {
        let _ = write!(out, "<bdi>{:+.1}%</bdi>", (hi / lo - 1.) * 100.);
    }
    out.push_str(r#"</h3><ol dir="ltr">"#);
    for (&x, &v) in &series {
        let monthly = x.len() == 7;
        let day = if monthly {
            format!("{x}-01")
        } else {
            x.to_owned()
        };
        let Ok(day) = NaiveDate::parse_from_str(&day, "%Y-%m-%d") else {
            continue;
        };
        let price = format!("{v:.2}");
        let _ = write!(
            out,
            r#"<li><span>${}</span><i aria-hidden="true" style="height:{:.2}px"></i><time datetime="{x}">{}</time></li>"#,
            price.trim_end_matches('0').trim_end_matches('.'),
            72. * v / peak,
            day.format(if monthly { "%b" } else { "%b %-d" })
        );
    }
    out.push_str("</ol><div>");
    if series.keys().any(|x| x.len() == 7) {
        out.push_str(r#"<a target="_blank" rel="noopener noreferrer" href="https://www.techspot.com/article/3167-gpu-pricing-q3-2026/">TechSpot Q3</a><a target="_blank" rel="noopener noreferrer" href="https://www.techspot.com/article/3192-gpu-pricing-q4-2026/">TechSpot Q4</a>"#);
    }
    if first.is_some() || !gpu {
        let url = if first.is_some() && !path.is_empty() {
            format!("{path}{}", name.to_lowercase().replace(' ', "-"))
        } else {
            "price-trends".to_owned()
        };
        let _ = write!(
            out,
            r#"<a target="_blank" rel="noopener noreferrer" href="https://{host}/{url}">{host}</a>"#
        );
    }
    out.push_str("</div></div>");
}
pub(super) fn render(out: &mut String, pin: &Value, data: &Value) {
    let names = models(pin);
    if names.is_empty() {
        return;
    }
    let prices = &data["componentPrices"];
    out.push_str(r#"<section id="component-prices" class="insight">"#);
    for name in names {
        chart(out, name, items(prices, "history"));
    }
    let mut links = String::new();
    let mut count = 0;
    for other in items(prices, "pins") {
        let matched = models(other);
        if matched.is_empty() || id(pin) == id(other) || id(other) <= 0 {
            continue;
        }
        count += 1;
        let _ = write!(
            links,
            r#"<li><a href="{}#component-prices"><bdi>{}</bdi> · <bdi>{}</bdi></a></li>"#,
            esc(&href(other)),
            matched.join(", "),
            esc(field(other, "title"))
        );
    }
    if count > 0 {
        let _ = write!(
            out,
            "<details><summary>More price charts ({count})</summary><ul>{links}</ul></details>"
        );
    }
    out.push_str("</section>");
}

#[test]
fn match_desktop_models_only() {
    for title in [
        "Laptop RTX 5090",
        "RTX 5090 rental",
        "2TB USB SSD",
        "DDR4 ECC",
        "512GB NVMe SSD",
        "RTX 5070 SUPER",
    ] {
        assert!(models(&json!({"title":title})).is_empty(), "{title}");
    }
    assert_eq!(
        models(&json!({"title":"RTX-5060 Ti"})),
        ["RTX 5060 Ti 8GB", "RTX 5060 Ti 16GB"]
    );
    assert_eq!(
        models(&json!({"title":"RX 9060 XT 8 GB"})),
        ["RX 9060 XT 8GB"]
    );
    assert_eq!(
        models(&json!({"title":"i9-14900K","description":"32GB DDR5 + 1TB NVMe"})),
        ["Core i9-14900K", "DDR5 · 32 GB", "NVMe · 1 TB"]
    );
}

#[test]
fn daily_retail_prices_supersede_monthly_and_link_other_charts() {
    let data = json!({"componentPrices":{"history":[{"label":"RTX 5090","points":[{"x":"2026-10-12","value":8300},{"x":"2026-11-14","value":7499}]}],"pins":[{"id":77,"title":"DDR5 <unsafe>"},{"id":6,"title":"RTX 5090"},{"id":9,"title":"Portable SSD"}]}});
    let mut html = String::new();
    render(&mut html, &json!({"id":6,"title":"RTX 5090"}), &data);
    assert_eq!(html.matches("<time ").count(), 4);
    assert!(html.contains("$8300") && html.contains("$7499") && !html.contains("$9400"));
    assert!(html.contains("TechSpot Q3") && html.contains("rtx.live/gpus/geforce-rtx-5090"));
    assert!(
        html.contains("/pin/77")
            && html.contains("#component-prices")
            && html.contains("&lt;unsafe&gt;")
    );
    assert!(html.contains("More price charts (1)"));
}

#[test]
fn other_price_links_respect_visibility_and_limit_projection() {
    for bound in [
        "PinNotInterested",
        "CompanyBlock",
        "UserBlock",
        "utcDeletedDateTime",
        "LIMIT 100",
        "RAM (prices?",
    ] {
        assert!(PROJECTION.contains(bound));
    }
    assert!(!PROJECTION.contains("p.title,p.description"));
}
