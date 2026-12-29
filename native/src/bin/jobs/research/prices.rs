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
    let mut lines = vec![];
    for row in rows.filter(|r| r.len() == header.len()) {
        let label = capacity.replace(row[0].trim_start_matches("Radeon "), "$3 · $1 $2");
        if !names.contains(&label.as_ref()) {
            continue;
        }
        let points: Vec<_> = days
            .iter()
            .zip(&row[1..])
            .filter_map(|(x, s)| Some(json!({"x":x.to_string(),"value":dollars(s)?})))
            .collect();
        if points.last().is_some_and(|p| p["x"] == last.to_string()) {
            lines.push(json!({"label":label,"points":points}))
        }
    }

    Ok(json!(lines))
}
fn product(html: &str, label: &str, today: NaiveDate) -> Option<Value> {
    let doc = Html::parse_document(html);
    let meta = Selector::parse("meta[name=description]").ok()?;
    let text = doc.select(&meta).next()?.value().attr("content")?;
    let capture = Regex::new(r"^(.+?) price today \(([^)]+)\): (?:from )?(\$[\d,.]+) at ")
        .ok()?
        .captures(text)?;
    if capture[1].trim_start_matches("Radeon ") != label {
        return None;
    }
    let day = NaiveDate::parse_from_str(&capture[2], "%b %e, %Y").ok()?;
    let value = dollars(&capture[3])?;
    (0..=5)
        .contains(&(today - day).num_days())
        .then(|| json!({"label":label,"points":[{"x":day.to_string(),"value":value}]}))
}
fn dollars(s: &str) -> Option<f64> {
    static USD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\$(?:\d+|\d{1,3}(?:,\d{3})+)(?:\.\d{1,2})?$").unwrap());
    if !USD.is_match(s) {
        return None;
    }
    let v = s[1..].replace(',', "").parse::<f64>().ok()?;
    (v > 0. && v < 100000.).then_some(v)
}
async fn remote_snapshot(api: &remote_admin::Admin, slug: &str) -> Result<Option<Value>> {
    let data = api
        .call(
            "GET",
            &format!("/api/admin/db/IndustryForecast?slug={slug}"),
            None,
        )
        .await?;
    let rows = data["rows"].as_array().ok_or("No remote forecast rows")?;
    match rows.as_slice() {
        [] => Ok(None),
        [r] if r["slug"] == slug && r["snapshot"].is_array() => Ok(Some(r["snapshot"].clone())),
        _ => Err("Invalid forecast response".into()),
    }
}
async fn sync(api: &remote_admin::Admin, meta: &Value, old: &Value, lines: &Value) -> Result<()> {
    let slug = meta["slug"].as_str().ok_or("missing slug")?;
    let remote = remote_snapshot(api, slug).await?;
    let previous = remote.as_ref().cloned().unwrap_or(json!([]));
    let merged = merge(&merge(old, &previous)?, lines)?;
    industry::validate_prices(&previous, &merged)?;
    const PATH: &str = "/api/admin/industry-forecasts";
    if remote.is_none() {
        api.call("PUT", PATH, Some(meta)).await?;
    }
    if merge(&previous, &json!([]))? != merged {
        api.call("PUT", PATH, Some(&json!({"slug":slug,"snapshot":merged})))
            .await?;
        let actual = remote_snapshot(api, slug)
            .await?
            .ok_or("Missing remote forecast")?;
        if merge(&actual, &json!([]))? != merged {
            return Err("Remote prices do not match".into());
        }
    }
    Ok(())
}
#[test]
fn check_product() {
    let html = r#"<meta name="description" content="Radeon RX 9070 price today (Jan 3, 2026): from $601.20 at Example">"#;
    let date = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
    assert_eq!(
        product(html, "RX 9070", date).unwrap()["points"][0]["value"],
        601.2
    );
    assert!(product(html, "RX 9070 XT", date).is_none());
    assert!(product(html, "RX 9070", date + chrono::Days::new(7)).is_none());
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
    let api = if f.contains_key("base") && apply(f) {
        Some(publish(f)?)
    } else {
        None
    };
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
        let today = Utc::now().date_naive();
        let mut lines = parse(&html, names, today)?;
        let median = matches!(key, "ram" | "ssd");
        let mut sources = vec![json!({"label":host,"url":url})];
        let mut missing = vec![];
        for label in names {
            let found = lines
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["label"] == *label);
            if median {
                if found.is_none() {
                    missing.push(label)
                }
                continue;
            }
            let prefix = match key {
                "cpu" => "processors/",
                "rtx" => "gpus/geforce-",
                _ => "gpus/radeon-",
            };
            let link = format!(
                "https://{host}/{prefix}{}",
                label.to_lowercase().replace(' ', "-")
            );
            if let Some(row) = found {
                if row["points"].as_array().unwrap().len() > 1 {
                    continue;
                }
            } else if !f.contains_key("file")
                && let Some(row) = read(&link)
                    .await
                    .ok()
                    .and_then(|html| product(&html, label, today))
            {
                lines.as_array_mut().unwrap().push(row)
            } else {
                missing.push(label);
                continue;
            }
            sources.push(json!({"label":label,"url":link}));
        }
        if lines.as_array().unwrap().is_empty() {
            return Err("no valid observations".into());
        }
        let basis = if median { "median" } else { "lowest" };
        let meta = json!({"slug":format!("pc-retail-{key}"),"industry":"PC components","tags":[title],"prefix":"$","title":format!("{title} — US {basis} in-stock prices"),"note":format!("US {basis} retail prices for new stock. Availability varies by date and retailer."),"sources":sources});
        industry::validate_forecast(&meta)?;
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
            .and_then(|r| r.get::<_, Option<Value>>(0))
            .unwrap_or(json!([]));
        let next = merge(&old, &lines)?;
        industry::validate_prices(&old, &next)?;
        let changed = next != merge(&old, &json!([]))?;
        if apply(f) && changed {
            industry::save(&tx, &meta, Some(&next), false).await?;
        }
        tx.commit().await?;
        if let Some(api) = &api {
            sync(api, &meta, &old, &lines).await?;
        }
        out.push(json!({"feed":key,"changed":changed,"lines":lines,"missing":missing}));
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
    assert_eq!(
        parse(&html.replace("1,241.19", "100000"), FEEDS[3].3, today).unwrap(),
        json!([])
    );
    assert!(parse(html, FEEDS[3].3, today + chrono::Days::new(6)).is_err());
}
