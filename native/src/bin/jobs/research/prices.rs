const RTX: &[&str] = &[
    "RTX 5050",
    "RTX 5060",
    "RTX 5060 Ti 8GB",
    "RTX 5060 Ti 16GB",
    "RTX 5070",
    "RTX 5070 Ti",
    "RTX 5080",
    "RTX 5090",
];
const RX: &[&str] = &["RX 9060 XT 8GB", "RX 9060 XT 16GB", "RX 9070", "RX 9070 XT"];
use super::super::industry;
use super::*;
use scraper::{Html, Selector};
const FEEDS: [(&str, &str, &str, &[&str]); 5] = [
    (
        "cpu",
        "cpu.live",
        "Desktop CPUs",
        &[
            "Core i9-14900K",
            "Core i7-14700K",
            "Core Ultra 9 285K",
            "Core Ultra 7 270K Plus",
            "Ryzen 7 5800X3D",
        ],
    ),
    ("rtx", "rtx.live", "GeForce GPUs", RTX),
    ("radeon", "vga.live", "Radeon GPUs", RX),
    (
        "ram",
        "rams.live",
        "Desktop memory kits",
        &[
            "DDR4 · 16 GB",
            "DDR4 · 32 GB",
            "DDR4 · 64 GB",
            "DDR5 · 16 GB",
            "DDR5 · 32 GB",
            "DDR5 · 48 GB",
            "DDR5 · 64 GB",
            "DDR5 · 96 GB",
            "DDR5 · 128 GB",
        ],
    ),
    (
        "ssd",
        "ssd.live",
        "Internal SSDs",
        &[
            "NVMe · 1 TB",
            "NVMe · 2 TB",
            "NVMe · 4 TB",
            "NVMe · 8 TB",
            "SATA · 2 TB",
        ],
    ),
];
fn parse(html: &str, names: &[&str], today: NaiveDate) -> Result<Value> {
    let doc = Html::parse_document(html);
    let table = Selector::parse("table[aria-labelledby=history] tr").unwrap();
    let cells = Selector::parse("th,td").unwrap();
    let mut rows = doc.select(&table).map(|r| {
        r.select(&cells)
            .map(|c| {
                c.text()
                    .collect::<String>()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
    });
    let header = rows
        .next()
        .filter(|r| r.len() >= 3)
        .ok_or("missing history dates")?;
    let last = NaiveDate::parse_from_str(&header[header.len() - 2], "%b %e, %Y")?;
    if !(0..=5).contains(&(today - last).num_days()) {
        return Err("stale or future price".into());
    }
    let mut days = vec![];
    for raw in &header[1..header.len() - 2] {
        let date = |year: i32| NaiveDate::parse_from_str(&format!("{raw} {year}"), "%b %e %Y");
        let d = date(last.year())?;
        days.push(if d > last { date(last.year() - 1)? } else { d });
    }
    days.push(last);
    if !days.is_sorted() {
        return Err("unordered dates".into());
    }
    let capacity = Regex::new(r"^(\d+)(GB|TB) (DDR[45]|NVMe|SATA)$")?;
    let usd = Regex::new(r"^\$(?:\d+|\d{1,3}(?:,\d{3})+)(?:\.\d{1,2})?$")?;
    let mut lines = vec![];
    for row in rows.filter(|r| r.len() == header.len()) {
        let label = capacity.replace(row[0].trim_start_matches("Radeon "), "$3 · $1 $2");
        if !names.contains(&label.as_ref()) {
            continue;
        }
        let points: Vec<_> = days
            .iter()
            .zip(&row[1..])
            .filter_map(|(x, s)| {
                if !usd.is_match(s) {
                    return None;
                }
                let v = s[1..].replace(',', "").parse::<f64>().ok()?;
                (v > 0. && v < 100000.).then(|| json!({"x":x.to_string(),"value":v}))
            })
            .collect();
        if points.last().is_some_and(|p| p["x"] == last.to_string()) {
            lines.push(json!({"label":label,"points":points}))
        }
    }
    if lines.is_empty() {
        return Err("no valid observations".into());
    }
    Ok(json!(lines))
}
fn merge(old: &Value, new: &Value) -> Result<Value> {
    let mut data = BTreeMap::<&str, BTreeMap<&str, &Value>>::new();
    for group in [old, new] {
        for line in group.as_array().ok_or("invalid snapshot")? {
            let values = data
                .entry(line["label"].as_str().ok_or("missing label")?)
                .or_default();
            for p in line["points"].as_array().ok_or("missing points")? {
                values.insert(p["x"].as_str().ok_or("invalid date")?, p);
            }
        }
    }
    Ok(Value::Array(data.into_iter().map(|(label,values)|json!({"label":label,"points":values.into_values().collect::<Vec<_>>()})).collect()))
}
pub(super) async fn run(db: &mut Client, f: &Flags) -> Result<Value> {
    let mut out = vec![];
    if f.contains_key("file") && !f.contains_key("feed") {
        return Err("use --feed with --file".into());
    }
    for (key, host, title, names) in FEEDS {
        if opt(f, "feed", key) != key {
            continue;
        }
        let url = format!("https://{host}/price-trends");
        let html = match f.get("file") {
            Some(file) => fs::read_to_string(file)?,
            None => read(&url).await?,
        };
        let lines = parse(&html, names, Utc::now().date_naive())?;
        let slug = format!("pc-retail-{key}");
        let tx = db.transaction().await?;
        tx.execute("SELECT pg_advisory_xact_lock(hashtext($1))", &[&slug])
            .await?;
        let old: Value = tx
            .query_opt(
                r#"SELECT snapshot FROM "IndustryForecast" WHERE slug=$1 FOR UPDATE"#,
                &[&slug],
            )
            .await?
            .map(|r| r.get(0))
            .unwrap_or(json!([]));
        let next = merge(&old, &lines)?;
        industry::validate_prices(&old, &next)?;
        let changed = next != merge(&old, &json!([]))?;
        if apply(f) && changed {
            let meta = json!({"slug":slug,"industry":"PC components","tags":[title],"prefix":"$","title":title,"sources":[{"label":host,"url":url}]});
            industry::save(&tx, &meta, Some(&next), false).await?;
            tx.commit().await?;
        }
        out.push(json!({"feed":key,"changed":changed,"lines":lines}));
    }
    if out.is_empty() {
        return Err("unknown feed".into());
    }
    Ok(json!(out))
}
#[test]
fn year_and_dollars() {
    let html = r#"<table aria-labelledby="history"><tr><th>Kit<th>Dec 31<th>Jan 1, 2026<th>change<tr><td>16GB DDR4<td>$42<td>$1,241.19<td>+</table>"#;
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let data = parse(html, FEEDS[3].3, today).unwrap();
    assert_eq!(data[0]["points"][0]["x"], "2025-12-31");
    assert_eq!(data[0]["points"][1]["value"], 1241.19);
    assert_eq!(merge(&data, &data).unwrap(), data);
    assert!(parse(&html.replace("1,241.19", "100000"), FEEDS[3].3, today).is_err());
    assert!(parse(html, FEEDS[3].3, today + chrono::Days::new(6)).is_err());
}
