fn day(s: &str) -> Option<NaiveDate> {
    (s.len() == 10)
        .then(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .flatten()
}
fn text(v: &Value, n: usize) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= n)
        .ok_or_else(|| format!("Expected a string of 1 to {n} characters").into())
}
fn list(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or("Expected an array".into())
}
fn check_line(line: &Value, kind: &str) -> Result<()> {
    text(&line["label"], 120)?;
    if kind == "earlier" && day(text(&line["publishedDate"], 10)?).is_none() {
        return Err("Expected a publication date".into());
    }
    let points = list(&line["points"])?;
    let max = match kind {
        "history" => 30,
        "snapshot" => 100_000,
        _ => 12,
    };
    if points.is_empty() || points.len() > max {
        return Err(format!("Expected 1 to {max} points").into());
    }
    let mut seen = BTreeSet::new();
    let mut timed = false;
    let mut category = false;
    for p in points {
        let x = text(&p["x"], 40)?;
        if !seen.insert(x) || p["value"].as_f64().is_none() {
            return Err("Expected distinct points with numeric values".into());
        }
        if day(x).is_some() || x.len() == 4 && x.bytes().all(|b| b.is_ascii_digit()) {
            timed = true
        } else {
            category = true
        }
    }
    if category && (timed || kind != "projection") {
        return Err("Categories allowed only on categorical projections".into());
    }
    Ok(())
}
fn validate(r: &Value) -> Result<()> {
    if !text(&r["slug"], 80)?
        .bytes()
        .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'-')
    {
        return Err("Invalid slug".into());
    }
    text(&r["industry"], 80)?;
    text(&r["title"], 200)?;
    if list(&r["tags"])?.is_empty() {
        return Err("Missing tags".into());
    }
    for tag in list(&r["tags"])? {
        text(tag, 80)?;
    }
    let sources = list(&r["sources"])?;
    if !(1..=14).contains(&sources.len()) {
        return Err("Expected 1 to 14 sources".into());
    }
    for s in sources {
        text(&s["label"], 300)?;
        let url = reqwest::Url::parse(text(&s["url"], 8000)?)?;
        if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
            return Err("Plain HTTPS source required".into());
        }
        if !s["quote"].is_null() {
            text(&s["quote"], 300)?;
        }
        if !s["date"].is_null() && day(text(&s["date"], 10)?).is_none() {
            return Err("Invalid source date".into());
        }
    }
    if !r["projection"].is_null() {
        check_line(&r["projection"], "projection")?;
        if !sources.iter().any(|s| s["quote"].is_string()) {
            return Err("A projection requires a source quotation".into());
        }
    }
    for field in ["earlier", "history", "live"] {
        if r[field].is_null() {
            continue;
        }
        let lines = list(&r[field])?;
        if field == "earlier" && !lines.is_empty() && r["projection"].is_null() {
            return Err("An earlier edition requires a current projection".into());
        }
        if field == "history" && lines.len() > 3 {
            return Err("At most three history lines".into());
        }
        for line in lines {
            if field == "live" {
                text(&line["label"], 120)?;
                if !text(&line["fredId"], 40)?
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                {
                    return Err("Invalid FRED series".into());
                }
            } else {
                check_line(line, field)?
            }
        }
    }
    Ok(())
}
pub(super) async fn save(
    tx: &Transaction<'_>,
    r: &Value,
    btos: Option<&Value>,
    seed: bool,
) -> Result<()> {
    validate(r)?;
    let mut data = r.clone();
    for f in ["live", "earlier"] {
        if data[f].is_null() {
            data[f] = json!([])
        }
    }
    for f in ["prefix", "suffix"] {
        data[f] = json!(
            r[f].as_str()
                .unwrap_or_default()
                .chars()
                .take(8)
                .collect::<String>()
        );
    }
    data["note"] = json!(
        r["note"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(1500).collect::<String>())
    );
    let history = btos.or_else(|| r.get("history").filter(|v| !v.is_null()));
    data["snapshot"] = history.cloned().unwrap_or(json!([]));
    tx.execute(r#"INSERT INTO "IndustryForecast" AS old (slug,industry,title,tags,prefix,suffix,live,snapshot,projection,earlier,sources,note,"checkedAt")
 SELECT slug,industry,title,tags,prefix,suffix,live,snapshot,projection,earlier,sources,note,now() FROM jsonb_populate_record(NULL::"IndustryForecast",$1)
 ON CONFLICT (slug) DO UPDATE SET industry=excluded.industry,title=excluded.title,tags=excluded.tags,prefix=excluded.prefix,suffix=excluded.suffix,
 live=CASE WHEN $2 THEN excluded.live ELSE old.live END,snapshot=CASE WHEN $3 THEN excluded.snapshot ELSE old.snapshot END,
 projection=excluded.projection,earlier=excluded.earlier,sources=excluded.sources,note=excluded.note,"checkedAt"=now()"#,
 &[&data,&(seed||!r["live"].is_null()),&history.is_some()]).await?;
    Ok(())
}
fn check_change(previous: &Value, next: &Value) -> Result<()> {
    if list(next)?.is_empty() {
        return Err("Empty forecast".into());
    }
    for line in list(next)? {
        check_line(line, "snapshot")?;
        let pts = list(&line["points"])?;
        let latest = pts.last().unwrap()["value"].as_f64().unwrap();
        if pts.len() >= 3 && pts.iter().all(|p| p["value"].as_f64() == Some(0.0)) {
            return Err("All-zero series".into());
        }
        if let Some(before) = list(previous)?
            .iter()
            .find(|l| l["label"] == line["label"])
            .and_then(|l| l["points"].as_array()?.last()?["value"].as_f64())
            && before != 0.
            && !(0.05..=20.).contains(&(latest / before))
        {
            return Err(format!("Unexpected change from {before} to {latest}, check units").into());
        }
    }
    Ok(())
}
