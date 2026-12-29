use super::*;
use chrono::{Datelike, NaiveDate, Weekday};
use std::{collections::BTreeSet, time::Duration};
use tokio_postgres::Transaction;
const RAMP: &str = "https://ramp.com/data/ai-index";
const ORNN: &str = "ornn-gpu-rental-price";
const AI: &str = "us-ai-adoption";
const GPUS: [(&str, &str, &str); 7] = [
    (
        "B300",
        "B300",
        "nvidia-blackwell-ultra-ai-factory-platform-paves-way-for-age-of-ai-reasoning",
    ),
    (
        "B200",
        "B200",
        "nvidia-blackwell-platform-arrives-to-power-a-new-era-of-computing",
    ),
    (
        "H200",
        "H200",
        "nvidia-supercharges-hopper-the-worlds-leading-ai-computing-platform",
    ),
    (
        "H100 SXM",
        "H100",
        "nvidia-announces-hopper-architecture-the-next-generation-of-accelerated-computing",
    ),
    (
        "A100 SXM4",
        "A100",
        "nvidias-new-ampere-data-center-gpu-in-full-production",
    ),
    (
        "RTX PRO 6000 WS",
        "RTX PRO 6000",
        "nvidia-blackwell-rtx-pro-workstations-servers-agentic-ai",
    ),
    (
        "RTX 5090",
        "RTX 5090",
        "nvidia-blackwell-geforce-rtx-50-series-opens-new-world-of-ai-computer-graphics",
    ),
];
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
fn series(label: &str, values: BTreeMap<String, f64>) -> Value {
    json!({"label":label,"points":values.into_iter().map(|(x,value)|json!({"x":x,"value":value})).collect::<Vec<_>>()})
}
fn ramp(data: &Value) -> Result<Vec<(&'static str, Value)>> {
    let mut sets = vec![];
    for (name, metric) in [
        ("ramp-token-volume", "token_volume"),
        ("ramp-token-spend", "token_spend"),
    ] {
        let mut weeks = BTreeMap::<String, BTreeMap<String, f64>>::new();
        for row in list(&data["tokenVolumes"])? {
            if row["metric_key"] != metric
                || row["dimension_type"] == "model"
                || row["metric_value"].is_null()
            {
                continue;
            }
            let x = text(&row["period_end"], 10)?;
            day(x).ok_or("Invalid week")?;
            *weeks
                .entry(x.into())
                .or_default()
                .entry(text(&row["model_maker"], 120)?.into())
                .or_default() += row["metric_value"].as_f64().ok_or("Invalid metric")?;
        }
        let mut lines = vec![];
        for (maker, label) in [
            ("", "All makers on Ramp"),
            ("anthropic", "Anthropic"),
            ("openai", "OpenAI"),
            ("google", "Google"),
        ] {
            lines.push(series(
                label,
                weeks
                    .iter()
                    .map(|(x, w)| {
                        let v = if maker.is_empty() {
                            w.values().sum()
                        } else {
                            w.get(maker).copied().unwrap_or_default()
                        };
                        (x.clone(), (v * 100.).round() / 100.)
                    })
                    .collect(),
            ));
        }
        sets.push((name, Value::Array(lines)));
    }
    let mut lines = vec![];
    for (maker, label) in [
        ("blend", "OpenAI and Anthropic, blended"),
        ("openai", "OpenAI"),
        ("anthropic", "Anthropic"),
    ] {
        let mut points = BTreeMap::new();
        for r in list(&data["tokenPrices"])? {
            if r["series_key"] == maker
                && r["token_type"] == "all_tokens"
                && let Some(p) = r["price_per_million"].as_f64()
                && p > 0.
            {
                let x = text(&r["usage_date"], 10)?;
                if day(x).is_some_and(|d| d.weekday() == Weekday::Sun) {
                    points.insert(x.into(), (p * 1000.).round() / 1000.);
                }
            }
        }
        lines.push(series(label, points));
    }
    sets.push(("ramp-token-price", Value::Array(lines)));
    for (_, lines) in &sets {
        for l in list(lines)? {
            if list(&l["points"])?.len() < 2 {
                return Err("Expected multiple weeks for every Ramp series".into());
            }
        }
    }
    Ok(sets)
}
async fn feed(gpu: bool) -> Result<Value> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline refresh needs --file".into());
    }
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; ChronoPin job)")
        .timeout(Duration::from_secs(60))
        .build()?;
    let mut data = json!({});
    if gpu {
        for (model, _, _) in GPUS {
            let mut url = reqwest::Url::parse("https://data.ornn.com/api/public-index/gpu")?;
            url.path_segments_mut()
                .unwrap()
                .extend([model, "index-history"]);
            let result: Result<Value> = async {
                Ok(http
                    .get(url)
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?)
            }
            .await;
            match result {
                Ok(v) => data[model] = v,
                Err(e) => eprintln!("{model}: {e}"),
            }
        }
    } else {
        let html = http
            .get(RAMP)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?
            .replace('\\', "");
        let version = regex::Regex::new(r#"dataVersion":"([a-zA-Z0-9]+)"#)?
            .captures(&html)
            .ok_or("Ramp version missing")?;
        for name in ["tokenVolumes", "tokenPrices"] {
            data[name] = http
                .get(format!("{RAMP}/token-data/{name}?version={}", &version[1]))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
        }
    }
    Ok(data)
}
async fn gpu_lines(tx: &Transaction<'_>, previous: &Value, data: &Value) -> Result<Value> {
    let mut lines = vec![];
    let mut fresh = 0;
    for (model, label, slug) in GPUS {
        let mut points = BTreeMap::new();
        if let Some(line) = list(previous)?.iter().find(|l| l["label"] == label) {
            for p in list(&line["points"])? {
                points.insert(
                    text(&p["x"], 10)?.to_string(),
                    p["value"].as_f64().ok_or("Invalid stored point")?,
                );
            }
        }
        for r in data[model]["data"].as_array().into_iter().flatten() {
            if let Some(x) = r["timestamp"].as_str().and_then(|s| s.get(..10))
                && day(x).is_some()
                && let Some(value) = r["index_value"].as_f64()
            {
                points.insert(x.into(), value);
                fresh += 1;
            }
        }
        if points.is_empty() {
            continue;
        }
        let mut line = series(label, points);
        let url = format!("https://nvidianews.nvidia.com/news/{slug}");
        if let Some(row)=tx.query_opt(r#"SELECT id FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id DESC LIMIT 1"#,&[&url]).await?{line["pinId"]=json!(row.get::<_,i32>(0))}
        lines.push(line);
    }
    if fresh == 0
        || !lines
            .iter()
            .any(|l| l["points"].as_array().is_some_and(|p| p.len() >= 2))
    {
        return Err("No usable GPU price history".into());
    }
    Ok(Value::Array(lines))
}
async fn current(tx: &Transaction<'_>, slug: &str) -> Result<Value> {
    Ok(tx
        .query_opt(
            r#"SELECT snapshot FROM "IndustryForecast" WHERE slug=$1 FOR UPDATE"#,
            &[&slug],
        )
        .await?
        .ok_or_else(|| format!("Run industry:forecasts to seed {slug}"))?
        .get(0))
}
pub(super) async fn refresh(
    db: &mut Client,
    gpu: bool,
    file: Option<&String>,
    dry: bool,
) -> Result<Value> {
    let data = match file {
        Some(path) => serde_json::from_reader(fs::File::open(path)?)?,
        None => feed(gpu).await?,
    };
    let tx = db.transaction().await?;
    let sets = if gpu {
        vec![(
            ORNN,
            gpu_lines(&tx, &current(&tx, ORNN).await?, &data).await?,
        )]
    } else {
        ramp(&data)?
    };
    let points = list(&sets[0].1[0]["points"])?;
    let mut out = json!({"production":false,"through":points.last().ok_or("Empty history")?["x"]});
    out[if gpu { "days" } else { "weeks" }] = json!(points.len());
    for (slug, lines) in sets {
        check_change(&current(&tx, slug).await?, &lines)?;
        if !dry {
            tx.execute(
                r#"UPDATE "IndustryForecast" SET snapshot=$2,"checkedAt"=now() WHERE slug=$1"#,
                &[&slug, &lines],
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(out)
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    if cmd != "industry:forecasts" {
        let flags = parse(args, &["dry-run"], &["file"])?;
        if cmd == "industry:btos" {
            println!(
                "{}",
                btos(db, flags.get("file"), flags.contains_key("dry-run")).await?
            );
            return Ok(());
        }
        println!(
            "{}",
            refresh(
                db,
                cmd == "industry:ornn",
                flags.get("file"),
                flags.contains_key("dry-run")
            )
            .await?
        );
        return Ok(());
    }
    let flags = parse(args, &["dry-run"], &["dir"])?;
    let dir = flags
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/industry"));
    let rows: Vec<Value> = serde_json::from_reader(fs::File::open(dir.join("forecasts.json"))?)?;
    let path = dir.join("btos.json");
    let btos: Option<Value> = if path.try_exists()? {
        Some(serde_json::from_reader(fs::File::open(path)?)?)
    } else {
        None
    };
    if let Some(b) = &btos {
        check_change(&json!([]), b)?
    }
    let tx = db.transaction().await?;
    for r in &rows {
        if flags.contains_key("dry-run") {
            validate(r)?;
            continue;
        }
        let survey = if r["slug"] == AI { btos.as_ref() } else { None };
        if let Err(e) = save(&tx, r, survey, true).await {
            return Err(format!("{}: {e}", r["slug"]).into());
        }
    }
    if flags.contains_key("dry-run") {
        tx.rollback().await?;
        println!("{} forecasts checked", rows.len())
    } else {
        tx.commit().await?;
        println!("{} forecasts saved", rows.len())
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence() {
        let mut record = json!({"slug":"demo","title":"Demo","industry":"Demo","tags":["Demo"],"sources":[{"label":"Publisher","url":"https://example.org"}]});
        assert!(validate(&record).is_ok());
        record["projection"] = json!({"label":"Demand","points":[{"x":"2027","value":1}]});
        assert!(validate(&record).is_err());
        record["sources"][0]["quote"] = json!("One in 2027");
        assert!(validate(&record).is_ok());
        record["projection"]["points"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":"rain","value":2}));
        assert!(validate(&record).is_err());
        record["projection"] = Value::Null;
        record["sources"][0]["url"] = json!("http://example.org");
        assert!(validate(&record).is_err());
    }
    #[test]
    fn stable_units() {
        let values = |v: f64| json!([{"label":"Price","points":[{"x":"2026","value":v}]}]);
        assert!(check_change(&values(1.), &values(20.)).is_ok());
        assert!(check_change(&values(1.), &values(21.)).is_err());
        assert!(check_change(&values(10.), &values(0.01)).is_err());
        assert!(check_change(&json!([]),&json!([{"label":"Price","points":[{"x":"2024","value":0},{"x":"2025","value":0},{"x":"2026","value":0}]}])).is_err());
    }
}

fn btos_series(
    dates: &calamine::Range<calamine::Data>,
    estimates: &calamine::Range<calamine::Data>,
) -> Result<Value> {
    use calamine::DataType;
    let mut days = BTreeMap::new();
    for row in dates.rows().skip(1) {
        if let (Some(cycle), Some(end)) = (row.get(3), row.get(7))
            && !cycle.is_empty()
            && let Some(date) = end.as_date().or_else(|| day(&end.to_string()))
        {
            days.insert(cycle.to_string(), date.to_string());
        }
    }
    let head = estimates.rows().next().ok_or("Missing survey cycles")?;
    let mut lines = vec![];
    for (label, pattern) in [
        (
            "Census BTOS: using AI now (all employer firms)",
            r"(?i)^in the last two weeks, did this business use (artificial|super) intelligence\b",
        ),
        (
            "Census BTOS: expect to use AI in 6 months",
            r"(?i)^during the next six months, do you think this business will be using (artificial|super) intelligence\b",
        ),
    ] {
        let re = regex::Regex::new(pattern)?;
        let mut matches = estimates.rows().skip(1).filter(|row| {
            row.get(3)
                .is_some_and(|v| v.to_string().trim().eq_ignore_ascii_case("yes"))
                && row
                    .get(1)
                    .is_some_and(|q| re.is_match(q.to_string().trim()))
        });
        let row = matches
            .next()
            .ok_or_else(|| format!("No response for {label}"))?;
        if matches.next().is_some() {
            return Err(format!("Multiple responses for {label}").into());
        }
        let mut points = BTreeMap::new();
        for (v, cycle) in row.iter().zip(head.iter()).skip(4) {
            if let Some(d) = days.get(&cycle.to_string())
                && let Ok(p) = v.to_string().trim().trim_end_matches('%').parse::<f64>()
                && (0.0..=100.0).contains(&p)
            {
                points.insert(d.clone(), p);
            }
        }
        if points.len() < 2 {
            return Err(format!("Too few dated observations for {label}").into());
        }
        lines.push(series(label, points));
    }
    Ok(Value::Array(lines))
}
pub(super) async fn btos(db: &mut Client, path: Option<&String>, dry: bool) -> Result<Value> {
    use calamine::{Reader, Xlsx};
    let bytes = if let Some(path) = path {
        fs::read(path)?
    } else {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Offline BTOS needs --file".into());
        }
        let mut response = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .user_agent("Mozilla/5.0 (compatible; ChronoPin job)")
            .build()?
            .get("https://www.census.gov/hfp/btos/downloads/National.xlsx")
            .send()
            .await?
            .error_for_status()?;
        let mut data = vec![];
        while let Some(chunk) = response.chunk().await? {
            if data.len() + chunk.len() > 64 * 1024 * 1024 {
                return Err("Census file too large".into());
            }
            data.extend_from_slice(&chunk);
        }
        data
    };
    let lines = {
        let mut workbook = Xlsx::new(std::io::Cursor::new(bytes))?;
        btos_series(
            &workbook.worksheet_range("Collection and Reference Dates")?,
            &workbook.worksheet_range("Response Estimates")?,
        )?
    };
    let tx = db.transaction().await?;
    check_change(&current(&tx, AI).await?, &lines)?;
    if !dry {
        tx.execute(
            r#"UPDATE "IndustryForecast" SET snapshot=$2,"checkedAt"=now() WHERE slug=$1"#,
            &[&AI, &lines],
        )
        .await?;
    }
    tx.commit().await?;
    let points = list(&lines[0]["points"])?;
    Ok(json!({"production":false,"through":points.last().unwrap()["x"],"points":points.len()}))
}
#[cfg(test)]
#[test]
fn survey_answers() {
    use calamine::{Data, Range};
    let mut dates = Range::new((0, 0), (2, 7));
    let mut answers = Range::new((0, 0), (2, 5));
    for i in 1..=2u32 {
        dates.set_value((i, 3), Data::Int(i as i64));
        dates.set_value((i, 7), Data::String(format!("2026-01-0{i}")));
        answers.set_value((0, i + 3), Data::Int(i as i64));
        answers.set_value((i, 3), Data::String("Yes".into()));
        answers.set_value((i, 4), Data::String("18%".into()));
        answers.set_value((i, 5), Data::Float(19.2));
    }
    answers.set_value(
        (1, 1),
        Data::String(
            "In the last two weeks, did this business use artificial intelligence?".into(),
        ),
    );
    answers.set_value((2,1),Data::String("During the next six months, do you think this business will be using super intelligence?".into()));
    let lines = btos_series(&dates, &answers).unwrap();
    assert_eq!(
        lines[1]["points"][0],
        json!({"x":"2026-01-01","value":18.0})
    );
    answers.set_value((1, 3), Data::String("No".into()));
    assert!(btos_series(&dates, &answers).is_err());
}
