pub(super) const EXISTING: &str = r#"SELECT id,coalesce("sourceUrl"=$1,false) AS mine FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND ("sourceUrl"=$1 OR (strpos(lower(title),lower($2))>0 AND extract(year from "utcStartDateTime")::int=$3)) ORDER BY mine,id LIMIT 1"#;
use super::*;
use chrono::Months;
use discovery::Publisher;
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}
fn schedule(raw: &str, year: i32) -> Option<(NaiveDate, NaiveDate, &'static str, String)> {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bfrom (?:(\p{L}+) )?(\d{1,2})(?: (\p{L}+))? to (?:(\p{L}+) )?(\d{1,2})(?: (January|February|March|April|May|June|July|August|September|October|November|December))?(?:,? (\d{4}))?\b").unwrap()
    });
    static MONTH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:scheduled to|planned to|will) (?:take place|be held|be played|be hosted)[^.]*? in (\p{L}+) (\d{4})").unwrap()
    });
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let date = |m: &str, d: &str, y: i32| {
        NaiveDate::parse_from_str(&format!("{y} {m} {d}"), "%Y %B %e").ok()
    };
    for caps in RANGE.captures_iter(&text) {
        let y = caps
            .get(7)
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(year);
        if y != year {
            continue;
        }
        let first = caps.get(1).or_else(|| caps.get(3));
        let last = caps.get(4).or_else(|| caps.get(6));
        let start_month = first.or(last)?.as_str();
        let finish_month = last.or(first)?.as_str();
        let mut start = date(start_month, &caps[2], y)?;
        let finish = date(finish_month, &caps[5], y)?;
        if start.month() > finish.month() {
            start = date(start_month, &caps[2], y - 1)?;
        }
        if start <= finish {
            return Some((start, finish.succ_opt()?, "scheduled", caps[0].to_string()));
        }
    }
    let m = MONTH.captures(&text)?;
    if m[2].parse::<i32>().ok()? != year {
        return None;
    }
    let start = date(&m[1], "1", year)?;
    Some((
        start,
        start.checked_add_months(Months::new(1))?,
        "estimated",
        m[0].to_string(),
    ))
}
fn encoded(title: &str) -> String {
    percent_encoding::utf8_percent_encode(
        &title.replace(' ', "_"),
        percent_encoding::NON_ALPHANUMERIC,
    )
    .to_string()
    .replace("%5F", "_")
}
fn coordinates(obj: &Value) -> Option<(f64, f64)> {
    let n = |v: &Value| v.as_f64().or_else(|| v.as_str()?.parse().ok());
    let (lat, lon) = (n(&obj["lat"])?, n(&obj["lon"])?);
    (lat.abs() <= 90. && lon.abs() <= 180.).then_some((lat, lon))
}
async fn point(src: &Sources, venue: &Value, item: &Value, index: usize) -> Option<(f64, f64)> {
    if let Some(c) = coordinates(&venue["coordinates"]) {
        return Some(c);
    }
    let name = text(item, "venue");
    let api = format!(
        "https://en.wikipedia.org/w/api.php?action=query&prop=coordinates&titles={}&format=json&formatversion=2",
        encoded(name)
    );
    if let Ok(raw) = src
        .load(&format!("coordinates-{index}.json"), &api, 1600)
        .await
        && let Ok(v) = serde_json::from_str::<Value>(&raw)
        && let Some(c) = coordinates(&v["query"]["pages"][0]["coordinates"][0])
    {
        return Some(c);
    }
    let query = item["venueQuery"].as_str().unwrap_or(name);
    let mut url =
        url::Url::parse("https://nominatim.openstreetmap.org/search?format=jsonv2&limit=1").ok()?;
    url.query_pairs_mut().append_pair("q", query);
    let raw = src
        .load(&format!("geocode-{index}.json"), url.as_str(), 1100)
        .await
        .ok()?;
    coordinates(&serde_json::from_str::<Value>(&raw).ok()?[0])
}
async fn summary(src: &Sources, name: &str, key: &str) -> Result<Value> {
    let body = src
        .load(
            key,
            &format!(
                "https://en.wikipedia.org/api/rest_v1/page/summary/{}",
                encoded(name)
            ),
            1600,
        )
        .await?;
    Ok(serde_json::from_str(&body)?)
}
fn wiki(page: &Value, name: &str) -> String {
    page["content_urls"]["desktop"]["page"]
        .as_str()
        .filter(|s| s.starts_with("https://en.wikipedia.org/wiki/"))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://en.wikipedia.org/wiki/{}", encoded(name)))
}
pub(super) async fn run(db: &Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["dry-run", "refresh"],
        &["base", "limit", "out", "fixtures"],
    )?;
    let limit = f
        .get("limit")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(40usize);
    let source = Sources::new(&f)?;
    let mut publisher = Publisher::new(&source, &f)?;
    let entries: Vec<Value> = serde_json::from_str(include_str!("tournaments.json"))?;
    let mut pins = vec![];
    for (index, item) in entries.iter().take(limit).enumerate() {
        let article = text(item, "article");
        let (year, title) = article.split_once(' ').ok_or("Missing tournament year")?;
        let year = year.parse::<i32>()?;
        let page = summary(&source, article, &format!("tournament-{index}.json")).await?;
        let url = wiki(&page, article);
        let old = db.query_opt(EXISTING, &[&url, &title, &year]).await?;
        if let Some(row) = &old
            && (!f.contains_key("refresh") || !row.get::<_, bool>(1))
        {
            continue;
        }
        let extract = text(&page, "extract");
        let Some((start, end, confidence, quote)) = schedule(extract, year) else {
            eprintln!("{article}: missing dates");
            continue;
        };
        let ground = text(item, "venue");
        let venue = summary(&source, ground, &format!("venue-{index}.json"))
            .await
            .unwrap_or_default();
        let Some((lat, lon)) = point(&source, &venue, item, index).await else {
            eprintln!("{article}: missing coordinates");
            continue;
        };
        let site = venue["title"].as_str().unwrap_or(ground);
        let assumed = item["assumed"] == true;
        let body = text(item, "body");
        let location = if assumed {
            format!("{site} represents the lead host. The opening venue has not been confirmed.")
        } else {
            format!("The opening venue is {site}.")
        };
        let description = format!("{body} is organizing the {article}. {location}");
        let verb = item["verb"].as_str().unwrap_or("Kicks Off");
        let images = [&page, &venue]
            .into_iter()
            .filter_map(|v| v["originalimage"]["source"].as_str())
            .filter(|s| s.starts_with("https://"))
            .map(|s| json!({"type":1,"originalUrl":s}))
            .collect::<Vec<_>>();
        let reason = if confidence == "estimated" {
            "Only the month is known, so the entry spans that month."
        } else {
            "The end date includes the final day."
        };
        let pin = json!({"title":format!("{article} {verb}"),"description":description,"company":body,"companyWikiUrl":format!("https://en.wikipedia.org/wiki/{}",text(item,"bodyWiki")),"allDay":true,"utcStartDateTime":format!("{start}T00:00:00Z"),"utcEndDateTime":format!("{end}T00:00:00Z"),"sourceUrl":url,"dateConfidence":confidence,"dateConfidenceReasoning":format!("The article dates the tournament \"{quote}\". {reason}"),"latitude":lat,"longitude":lon,"address":site,"categories":["Sports"],"tags":item["tags"],"media":images,"references":[{"url":wiki(&venue,ground),"title":format!("{site} - Wikipedia"),"confidence":80,"reasoning":location}]});
        publisher
            .submit(old.map(|r| r.get(0)), "", pin.clone())
            .await?;
        pins.push(pin);
    }
    if let Some(path) = f.get("out") {
        save_json(Path::new(path), &Value::Array(pins))?
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn date_shapes() {
        for line in [
            "from 1 July to 8 July 2028",
            "from 1 to 8 July 2028",
            "from July 1 to July 8, 2028",
            "from July 1 to 8, 2028",
        ] {
            let (a, b, _, _) = schedule(line, 2028).unwrap();
            assert_eq!(a.to_string(), "2028-07-01");
            assert_eq!(b.to_string(), "2028-07-09");
        }
        let (a, b, _, _) = schedule("The event will be held in February 2028", 2028).unwrap();
        assert_eq!((b - a).num_days(), 29);
        assert!(schedule("In December 2024, the host was named.", 2034).is_none());
        assert!(schedule("from 10 July to 20 July 2024", 2028).is_none());
    }
}
