const ERROR: S = S::BAD_GATEWAY;
#[derive(Default)]
struct Series {
    title: Option<String>,
    units: Option<String>,
    url: String,
    monthly: bool,
    release: Option<NaiveDate>,
    next: Option<NaiveDate>,
    points: BTreeMap<NaiveDate, f64>,
}
fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}
fn point(day: &str, raw: &str) -> Option<(NaiveDate, f64)> {
    Some((
        NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?,
        number(raw)?,
    ))
}
fn fred(text: &str, id: &str, trans: &str) -> Option<Series> {
    let units = match trans {
        "LIN" => None,
        "PC1" => Some("Percent Change from Year Ago"),
        "PCH" => Some("Percent Change"),
        "PCA" => Some("Percent Change at Annual Rate"),
        "CHG" => Some("Change"),
        "CH1" => Some("Change from Year Ago"),
        _ => return None,
    };
    let points: BTreeMap<_, _> = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (date, n) = line.split_once(',')?;
            point(date, n)
        })
        .collect();
    let mut iter = points.keys();
    let first = *iter.next()?;
    let monthly = iter.next().is_none_or(|day| (*day - first).num_days() > 10);
    Some(Series {
        points,
        units: units.map(str::to_owned),
        url: format!("https://fred.stlouisfed.org/series/{id}"),
        monthly,
        ..Default::default()
    })
}
fn epoch(text: &str, id: &str) -> Result<Option<Series>> {
    let Some((slug, metric)) = id.split_once(':') else {
        return Ok(None);
    };
    let (column, label, units) = match metric {
        "it" => ("IT power (MW)", "IT power", "MW"),
        "h100e" => ("H100 equivalents", "AI compute", "H100e"),
        "cost" => (
            "Total capital cost (2025 USD billions)",
            "Capital cost",
            "2025 USD bn",
        ),
        _ => return Ok(None),
    };
    let mut csv = csv::Reader::from_reader(text.as_bytes());
    let header = csv.headers().map_err(|_| ERROR)?;
    let index = |s: &str| header.iter().position(|h| h == s).ok_or(ERROR);
    let (name, day, value) = (index("Data center")?, index("Date")?, index(column)?);
    let slugify = Regex::new("[^a-z0-9]+").unwrap();
    let mut series = Series {
        monthly: true,
        url: format!("https://epoch.ai/data/ai-data-centers/directory/{slug}"),
        units: Some(units.into()),
        ..Default::default()
    };
    for row in csv.records() {
        let row = row.map_err(|_| ERROR)?;
        if slugify
            .replace_all(&row[name].to_ascii_lowercase(), "-")
            .trim_matches('-')
            != slug
        {
            continue;
        }
        series.title.get_or_insert_with(|| {
            format!(
                "{}: {label} (Epoch AI estimate, projections included)",
                &row[name]
            )
        });
        if let Some((d, n)) = point(&row[day], &row[value]) {
            series.points.insert(d, n);
        }
    }
    Ok(series.title.is_some().then_some(series))
}
fn ornn(data: V, id: &str) -> Result<Option<Series>> {
    let points: BTreeMap<_, _> = data["data"]
        .as_array()
        .ok_or(ERROR)?
        .iter()
        .filter_map(|v| {
            let day =
                NaiveDate::parse_from_str(v["timestamp"].as_str()?.get(..10)?, "%Y-%m-%d").ok()?;
            Some((day, v["index_value"].as_f64()?))
        })
        .collect();
    Ok((!points.is_empty()).then(|| Series {
        points,
        title: Some(format!("{id} rental price (Ornn Compute Price Index)")),
        units: Some("USD per GPU-hour".into()),
        url: format!(
            "https://data.ornn.com/home/{}",
            id.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        ),
        ..Default::default()
    }))
}
fn eia(html: &str, url: String) -> Option<Series> {
    let tr = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let td = Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").unwrap();
    let tags = Regex::new(r"(?s)<[^>]+>").unwrap();
    let clean = |s: &str| {
        tags.replace_all(s, " ")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ym = Regex::new(r"^(\d{4})[-\s]+([A-Za-z]{3})").unwrap();
    let mut points = BTreeMap::new();
    for row in tr.captures_iter(html) {
        let cells = td
            .captures_iter(&row[1])
            .map(|m| clean(&m[1]))
            .collect::<Vec<_>>();
        let Some(m) = cells.first().and_then(|s| ym.captures(s)) else {
            continue;
        };
        let Ok(base) = NaiveDate::parse_from_str(&format!("{}-{}-01", &m[1], &m[2]), "%Y-%b-%d")
        else {
            continue;
        };
        for [date, raw] in cells[1..].as_chunks::<2>().0 {
            let Some((month, day)) = date.split_once('/') else {
                continue;
            };
            let (Ok(mm), Ok(dd), Some(value)) = (
                month.parse::<u32>(),
                day.parse::<u32>(),
                number(&raw.replace(',', "")),
            ) else {
                continue;
            };
            let year = base.year()
                + match (base.month(), mm) {
                    (1, 12) => -1,
                    (12, 1) => 1,
                    _ => 0,
                };
            if let Some(d) = NaiveDate::from_ymd_opt(year, mm, dd) {
                points.insert(d, value);
            }
        }
    }
    if points.is_empty() {
        return None;
    }
    let text = clean(html);
    let find = |s: &str| {
        Regex::new(s)
            .unwrap()
            .captures(&text)
            .map(|m| m[1].trim().to_owned())
    };
    let date = |pat: &str| NaiveDate::parse_from_str(&find(pat)?, "%m/%d/%Y").ok();
    Some(Series {
        points,
        url,
        title: find(r"(?i)Weekly\s+([^:]{4,120}?)\s+\(").map(|s| format!("Weekly {s}")),
        units: find(
            r"(?i)\(([^()]{2,40}?(?:Barrels|Dollars|Percent|Days|Cubic Feet|Gallons)[^()]{0,20})\)",
        ),
        release: date(r"(?i)Release Date:\s*(\d{1,2}/\d{1,2}/\d{4})"),
        next: date(r"(?i)Next Release Date:\s*(\d{1,2}/\d{1,2}/\d{4})"),
        monthly: false,
    })
}
async fn load(source: &str, id: &str) -> Result<Option<Series>> {
    if id.is_empty()
        || id.len() > 100
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b':' | b'-' | b'_'))
    {
        return Ok(None);
    }
    match source {
        "fred" => {
            let (code, trans) = id.split_once(':').unwrap_or((id, "LIN"));
            let url = format!(
                "https://fred.stlouisfed.org/graph/fredgraph.csv?id={code}&transformation={}",
                trans.to_ascii_lowercase()
            );
            Ok(fred(
                &external::text(&url, 3600).await.ok_or(ERROR)?,
                code,
                trans,
            ))
        }
        "epoch" => epoch(
            &external::text(
                "https://epoch.ai/data/data_centers/data_center_timelines.csv",
                3600,
            )
            .await
            .ok_or(ERROR)?,
            id,
        ),
        "ornn" => ornn(
            external::json(
                &format!("https://data.ornn.com/api/public-index/gpu/{id}/index-history"),
                3600,
            )
            .await
            .ok_or(ERROR)?,
            id,
        ),
        "eia" => {
            let url =
                format!("https://www.eia.gov/dnav/pet/hist/LeafHandler.ashx?n=PET&s={id}&f=W");
            let text = external::text(&url, 3600).await.ok_or(ERROR)?;
            tokio::task::spawn_blocking(move || eia(&text, url))
                .await
                .map_err(db_error)
        }
        _ => Ok(None),
    }
}
