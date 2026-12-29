use super::*;
use chrono::{Datelike, NaiveDate, Utc};
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};
use url::Url;
#[path = "../../media/remote.rs"]
mod remote;
include!("research/trend_patterns.rs");
#[allow(dead_code)] // The CLI verifies series availability. HTTP also consumes release metadata.
mod provider {
    use axum::http::StatusCode as S;
    use chrono::{Datelike, NaiveDate};
    use regex::Regex;
    use serde_json::Value as V;
    use std::collections::BTreeMap;
    type Result<T> = std::result::Result<T, S>;
    fn db_error(_: impl std::fmt::Display) -> S {
        S::BAD_GATEWAY
    }
    mod external {
        pub async fn text(url: &str, _: u32) -> Option<String> {
            super::super::read(url).await.ok()
        }
        pub async fn json(url: &str, ttl: u32) -> Option<serde_json::Value> {
            serde_json::from_str(&text(url, ttl).await?).ok()
        }
    }
    include!("../../series_provider.rs");
    pub(super) async fn available(source: &str, id: &str) -> bool {
        load(source, id)
            .await
            .is_ok_and(|v| v.is_some_and(|s| !s.points.is_empty() && !s.url.is_empty()))
    }
}
async fn read(url: &str) -> Result<String> {
    let u = remote::address(url).map_err(|_| "Invalid provider URL")?;
    let (_, bytes) = remote::bounded(u, 10 * 1024 * 1024)
        .await
        .map_err(|_| "Provider unavailable")?;
    Ok(String::from_utf8(bytes)?)
}
fn opt<'a>(f: &'a Flags, k: &str, default: &'a str) -> &'a str {
    f.get(k).map(String::as_str).unwrap_or(default)
}
fn publish(f: &Flags) -> Result<remote_admin::Admin> {
    remote_admin::Admin::new(
        f.get("base").ok_or("Specify --base to publish")?,
        f.get("token-file").map(fs::read_to_string).transpose()?,
    )
}
fn apply(f: &Flags) -> bool {
    f.contains_key("apply") && !f.contains_key("dry-run")
}
async fn attach(db: &mut Client, f: &Flags) -> Result<Value> {
    let source = opt(f, "source", "eia");
    let raw = f.get("series").ok_or("Missing --series")?.trim();
    let id = match source {
        "fred" | "eia" | "ornn" => raw.to_ascii_uppercase(),
        "epoch" => raw.to_ascii_lowercase(),
        _ => return Err("Unknown source".into()),
    };
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" :-_".contains(&b))
    {
        return Err("Bad series identifier".into());
    }
    let label = f.get("label");
    let marked = f
        .get("marked")
        .map(|s| s.parse::<NaiveDate>())
        .transpose()?;
    let pin: Option<i32> = f.get("id").map(|s| s.parse()).transpose()?;
    let tag = f.get("tag");
    if pin.is_some() == tag.is_some() {
        return Err("Choose --id or --tag".into());
    }
    let remove = f.contains_key("remove");
    let rows=db.query(r#"SELECT p.id FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (p.id=$1 OR EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name=$2::text::citext)) ORDER BY p.id"#,&[&pin,&tag]).await?;
    if !rows.is_empty() && !remove && !provider::available(source, &id).await {
        return Err("Series returned no points".into());
    }
    let ids = rows.iter().map(|r| r.get::<_, i32>(0)).collect::<Vec<_>>();
    if apply(f) {
        let tx = db.transaction().await?;
        for pin in &ids {
            if remove {
                tx.execute(
                    r#"DELETE FROM "PinSeries" WHERE "pinId"=$1 AND source=$2 AND "seriesId"=$3"#,
                    &[pin, &source, &id],
                )
                .await?;
            } else {
                tx.execute(r#"INSERT INTO "PinSeries" ("pinId",source,"seriesId",label,"markedDay") VALUES($1,$2,$3,$4,$5) ON CONFLICT("pinId",source,"seriesId") DO UPDATE SET label=excluded.label,"markedDay"=excluded."markedDay""#,&[pin,&source,&id,&label,&marked]).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(json!({"series":id,"pins":ids,"remove":remove,"applied":apply(f)}))
}
mod ranking {
    use serde_json::Value as V;
    use std::collections::HashMap;
    include!("../../model_frontier.rs");
    pub(super) fn mark(points: &mut [V]) {
        frontier(points)
    }
}
pub(crate) fn front(points: &[Value]) -> BTreeSet<i32> {
    let mut data = points
        .iter()
        .filter(|p| p["year"].is_i64() && p["elo"].is_i64())
        .cloned()
        .collect::<Vec<_>>();
    ranking::mark(&mut data);
    data.iter()
        .filter(|p| p["frontier"] == true)
        .filter_map(|p| i32::try_from(p["pinId"].as_i64()?).ok())
        .collect()
}
async fn frontier(db: &mut Client, f: &Flags) -> Result<Value> {
    let data = chart(db, f).await?;
    let ids = front(
        data["points"]
            .as_array()
            .ok_or("Model chart with points required")?,
    )
    .into_iter()
    .collect::<Vec<_>>();
    let found=db.query(r#"SELECT id FROM "Pin" p WHERE p.id=ANY($1::int[]) AND p."utcDeletedDateTime" IS NULL AND NOT EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND name='Frontier Model')"#,&[&ids]).await?.iter().map(|r|r.get::<_,i32>(0)).collect::<Vec<_>>();
    if apply(f) {
        db.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) SELECT unnest($1::int[]),'Frontier Model','topic','user' ON CONFLICT("pinId",name) DO NOTHING"#,&[&found]).await?;
    }
    Ok(json!({"add":found,"frontier":ids.len(),"applied":apply(f)}))
}
fn field(s: &str, k: &str) -> Option<String> {
    let (_, v) = s.split_once(&format!("<{k}>"))?;
    let v = v.split_once(&format!("</{k}>"))?.0.trim();
    let v = v
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(v);
    Some(html_escape::decode_html_entities(v).trim().to_string())
}
fn feed(xml: &str, geo: &str) -> Vec<Value> {
    xml.split("<item>").skip(1).filter_map(|s|{
 let s=s.split_once("</item>")?.0;
 let term=field(s,"title")?;
 let mut score=0;
 let traffic=field(s,"ht:approx_traffic").unwrap_or_default().chars().filter(char::is_ascii_digit).collect::<String>().parse::<u64>().unwrap_or_default();
 let mut news=vec![];
 for block in s.split("<ht:news_item>").skip(1){
 let title=field(block,"ht:news_item_title").unwrap_or_default();
 score+=i32::from(EVENT_HINTS.is_match(&title))-i32::from(NOISE.is_match(&title));
 news.push(json!({"title":title,"url":field(block,"ht:news_item_url"),"source":field(block,"ht:news_item_source")}));
 }
 if NOISE_TERMS.is_match(&term){score=-99}
 Some(json!({"term":term,"traffic":traffic,"geo":geo,"news":news,"picture":field(s,"ht:picture"),"score":score}))
 }).collect()
}
async fn trends(db: &Client, f: &Flags) -> Result<Value> {
    let min = opt(f, "min-traffic", "0").parse::<u64>()?;
    let mut all = vec![];
    for geo in opt(f, "geo", "US,GB,JP,DE,IN,BR,AU,CA,FR,KR")
        .split(',')
        .map(str::trim)
    {
        if geo.len() != 2 || !geo.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err("Invalid geography".into());
        }
        let xml = if let Some(file) = f.get("file") {
            fs::read_to_string(file)?
        } else {
            read(&format!("https://trends.google.com/trending/rss?geo={geo}")).await?
        };
        all.extend(feed(&xml, geo));
        if f.contains_key("file") {
            break;
        }
    }
    let total = all.len();
    all.sort_by_key(|v| std::cmp::Reverse(v["traffic"].as_u64()));
    let mut seen = BTreeSet::new();
    let mut candidates = vec![];
    for mut row in all {
        let term = row["term"].as_str().unwrap_or_default();
        if row["traffic"].as_u64().unwrap_or_default() < min
            || !f.contains_key("all") && row["score"].as_i64().unwrap_or_default() <= 0
            || !seen.insert(term.to_lowercase())
        {
            continue;
        }
        let words = term
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>();
        let urls = row["news"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n["url"].as_str())
            .collect::<Vec<_>>();
        let pattern = (!words.is_empty()).then(|| format!(r"\m{}\M", words.join("[^a-z0-9]+")));
        let matched=db.query_opt(r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND (title ~* $1 OR "sourceUrl"=ANY($2::text[])) LIMIT 1"#,&[&pattern,&urls]).await?.map(|r|r.get::<_,i32>(0));
        row["coveredByPin"] = json!(matched);
        candidates.push(row);
    }
    candidates.sort_by_key(|v| std::cmp::Reverse(v["score"].as_i64()));
    Ok(json!({"total":total,"candidates":candidates}))
}
fn plain(s: &str) -> String {
    scraper::Html::parse_fragment(s)
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
const RETIRE: &str = "https://platform.openai.com/docs/deprecations";
fn retirements(html: &str) -> Vec<Value> {
    let sections = Regex::new(r"(?i)<h[23]\b").unwrap();
    let head = Regex::new(r#"(?is)^[^>]*\bid="(\d{4}-\d\d-\d\d[^"]*)"[^>]*>(.*?)</h3>"#).unwrap();
    let rows = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let cells = Regex::new(r"(?is)<td\b[^>]*>(.*?)</td>").unwrap();
    let mut result = vec![];
    for body in sections.split(html) {
        let Some(m) = head.captures(body) else {
            continue;
        };
        let mut days = vec![];
        let mut names = vec![];
        for row in rows.captures_iter(body) {
            let parts = cells
                .captures_iter(&row[1])
                .map(|s| plain(&s[1]))
                .collect::<Vec<_>>();
            let Some(day) = parts.first().and_then(|s| {
                ["%Y-%m-%d", "%B %e, %Y", "%b %e, %Y", "%m/%d/%Y"]
                    .iter()
                    .find_map(|fmt| NaiveDate::parse_from_str(s, fmt).ok())
            }) else {
                continue;
            };
            days.push(day);
            if let Some(n) = parts
                .get(1)
                .and_then(|s| s.split(['|', ',']).next())
                .map(str::trim)
                .filter(|s| {
                    !s.ends_with('.')
                        && s.len() < 60
                        && s.split_whitespace().count() <= 3
                        && s.bytes().any(|b| b.is_ascii_alphanumeric())
                })
                && !names.iter().any(|s| s == n)
            {
                names.push(n.to_owned())
            }
        }
        let Some(&last) = days.iter().max() else {
            continue;
        };
        let Some(next) = last.succ_opt() else {
            continue;
        };
        let subject = if names.is_empty() {
            plain(&m[2])
        } else {
            names
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let title = format!("OpenAI Retires {subject}")
            .chars()
            .take(200)
            .collect::<String>();
        result.push(json!({"title":title,"company":"OpenAI","companyWikiUrl":"https://en.wikipedia.org/wiki/OpenAI","description":format!("OpenAI lists {last} as the final shutdown date for {subject}."),"sourceUrl":format!("{RETIRE}#{}",&m[1]),"allDay":true,"utcStartDateTime":format!("{last}T00:00:00Z"),"utcEndDateTime":format!("{next}T00:00:00Z"),"dateConfidence":"scheduled","dateConfidenceReasoning":format!("The announcement dated {} lists the shutdown schedule.",&m[1][..10]),"tags":["Model retirement","OpenAI","Deprecation"],"categories":["AI"]}));
    }
    result
}
async fn announce(db: &Client, items: Vec<Value>, f: &Flags) -> Result<Value> {
    let api = if apply(f) { Some(publish(f)?) } else { None };
    let mut result = vec![];
    let mut previous = BTreeMap::<String, i32>::new();
    for mut item in items {
        let url = item["sourceUrl"].as_str().ok_or("Missing URL")?.to_owned();
        let old=db.query_opt(r#"SELECT id FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id LIMIT 1"#,&[&url]).await?.map(|r|r.get::<_,i32>(0));
        let follow = item["commodity"].as_str().map(str::to_owned);
        if let Some(k) = &follow
            && let Some(id) = previous.get(k)
        {
            item["parentId"] = json!(id)
        }
        let mut id = old;
        let skip =
            old.is_some() && !f.contains_key("refresh") && item["dateConfidence"] != "confirmed";
        if !skip && let Some(api) = &api {
            let response = if let Some(id) = old {
                api.call("PUT", &format!("/api/pins/{id}"), Some(&item))
                    .await?
            } else {
                api.call("POST", "/api/pins", Some(&item)).await?
            };
            id = response["id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .or(old);
        }
        if let (Some(k), Some(id)) = (follow, id) {
            previous.insert(k, id);
        }
        result.push(json!({"pin":item,"pinId":id,"skipped":skip}));
    }
    Ok(json!(result))
}
fn numeric(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| x.is_finite())
}
fn oil(rows: &[Value]) -> Vec<Value> {
    let mut groups = BTreeMap::new();
    for r in rows {
        let Some(ticker) = r["event_ticker"].as_str() else {
            continue;
        };
        let name = if ticker.starts_with("KXBRENTMON-") {
            "Brent"
        } else if ticker.starts_with("KXWTI-") {
            "WTI"
        } else {
            continue;
        };
        let Some(day) = r["close_time"]
            .as_str()
            .and_then(|s| s.get(..10))
            .and_then(|s| s.parse::<NaiveDate>().ok())
        else {
            continue;
        };
        groups
            .entry((name, day.year(), day.month(), day, ticker))
            .or_insert_with(Vec::new)
            .push(r);
    }
    let mut months = BTreeMap::new();
    for ((name, year, month, day, ticker), rows) in groups {
        if name == "WTI" && day.day() < 26 {
            continue;
        }
        let actual = rows.iter().find_map(|r| {
            if r["status"] == "finalized" {
                numeric(&r["expiration_value"]).filter(|v| *v > 0.)
            } else {
                None
            }
        });
        let estimate = rows
            .iter()
            .filter_map(|r| {
                let strike = numeric(&r["floor_strike"])?;
                let prob = numeric(&r["yes_ask_dollars"])
                    .zip(numeric(&r["yes_bid_dollars"]))
                    .filter(|(a, b)| *a < 1. && *b > 0. && b <= a)
                    .map(|(a, b)| (a + b) / 2.)
                    .or_else(|| numeric(&r["last_price_dollars"]))?;
                if !(prob > 0. && prob < 1.) {
                    return None;
                }
                Some(((prob - 0.5).abs(), strike))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1);
        let Some(price) = actual.or(estimate) else {
            continue;
        };
        let period = day.format("%B %Y");
        let path = if name == "Brent" {
            "kxbrentmon/brent-oil"
        } else {
            "kxwti/oil-price"
        };
        let url = format!(
            "https://kalshi.com/markets/{path}/{}",
            ticker.to_ascii_lowercase()
        );
        let (title, note, status) = if actual.is_some() {
            (
                format!("{name} Crude Oil Settlement — {period}"),
                format!("The market settled at ${price:.2} per barrel."),
                "confirmed",
            )
        } else {
            (
                format!("{name} Crude Oil Price — {period}"),
                format!("The quoted strike nearest 50% probability is ${price:.2} per barrel."),
                "estimated",
            )
        };
        months.insert((name,year,month),json!({"commodity":name,"title":title,"description":note,"sourceUrl":url,"utcStartDateTime":rows[0]["close_time"],"dateConfidence":status,"dateConfidenceReasoning":"The event closing time comes from the exchange.","tags":[name,"Crude Oil"],"categories":["Energy"],"references":[{"title":ticker,"url":url,"confidence":95}]}));
    }
    months.into_values().collect()
}
async fn markets(f: &Flags) -> Result<Vec<Value>> {
    if let Some(file) = f.get("file") {
        let data: Value = serde_json::from_slice(&fs::read(file)?)?;
        return Ok(oil(data["markets"].as_array().ok_or("Expected markets")?));
    }
    let mut all = vec![];
    for key in ["KXBRENTMON", "KXWTI"] {
        let mut url = Url::parse("https://api.elections.kalshi.com/trade-api/v2/markets")?;
        url.query_pairs_mut()
            .append_pair("series_ticker", key)
            .append_pair("limit", "1000");
        for _ in 0..5 {
            let data: Value = serde_json::from_str(&read(url.as_str()).await?)?;
            all.extend_from_slice(data["markets"].as_array().ok_or("Missing market data")?);
            let Some(cursor) = data["cursor"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            url.query_pairs_mut()
                .clear()
                .append_pair("series_ticker", key)
                .append_pair("limit", "1000")
                .append_pair("cursor", cursor);
        }
    }
    Ok(oil(&all))
}
#[path = "research/prices.rs"]
mod prices;
pub(super) async fn run(db: &mut Client, _root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply", "dry-run", "all", "json", "refresh", "remove"],
        &[
            "geo",
            "min-traffic",
            "file",
            "from",
            "limit",
            "base",
            "token-file",
            "tag",
            "id",
            "series",
            "source",
            "label",
            "marked",
            "feed",
        ],
    )?;
    let data = match cmd {
        "series:attach" => attach(db, &f).await?,
        "models:frontier-tag" => frontier(db, &f).await?,
        "trends:discover" => trends(db, &f).await?,
        "jobs:prices" => prices::run(db, &f).await?,
        "commodities:oil" => announce(db, markets(&f).await?, &f).await?,
        "ai:retirements" => {
            let html = if let Some(file) = f.get("file") {
                fs::read_to_string(file)?
            } else {
                read(RETIRE).await?
            };
            let from = f
                .get("from")
                .map(|s| s.parse::<NaiveDate>())
                .transpose()?
                .unwrap_or(Utc::now().date_naive())
                .to_string();
            let mut items = retirements(&html);
            items.retain(|v| {
                v["utcStartDateTime"]
                    .as_str()
                    .is_some_and(|s| s >= from.as_str())
            });
            items.sort_by_key(|v| v["utcStartDateTime"].to_string());
            items.truncate(opt(&f, "limit", "40").parse()?);
            announce(db, items, &f).await?
        }
        _ => return Err("Unknown research command".into()),
    };
    println!("{}", serde_json::to_string_pretty(&data)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoring() {
        let rows = feed(
            "<item><title>A &amp; B</title><ht:approx_traffic>12,000+</ht:approx_traffic><ht:news_item><ht:news_item_title>Season 2 launches in April</ht:news_item_title></ht:news_item></item>",
            "US",
        );
        assert_eq!(rows[0]["score"], 1);
        assert_eq!(rows[0]["traffic"], 12000);
        assert_eq!(rows[0]["term"], "A & B");
    }
    #[test]
    fn staged() {
        let items = retirements(
            r#"<h3 id="2026-02-02-name">Ends</h3><table><tr><td>May 3, 2026</td><td>Model-X | Alias</td></tr><tr><td>June 4, 2026</td><td>Model-Y</td></tr></table><h2>Unrelated</h2>"#,
        );
        assert_eq!(items[0]["utcStartDateTime"], "2026-06-04T00:00:00Z");
    }
    #[test]
    fn costs() {
        let points = json!([{"pinId":1,"year":2026,"price":1,"elo":50},{"pinId":2,"year":2026,"price":2,"elo":49},{"pinId":3,"year":2025,"price":2,"elo":49}]);
        assert_eq!(front(points.as_array().unwrap()), BTreeSet::from([1, 3]));
    }
    #[test]
    fn settled() {
        let rows = json!([{"event_ticker":"KXWTI-26DEC31","close_time":"2026-12-31T17:00:00Z","expiration_value":"60","status":"finalized"}]);
        assert_eq!(
            oil(rows.as_array().unwrap())[0]["dateConfidence"],
            "confirmed"
        );
    }
}

pub(super) async fn daily(db: &Client, tool: &str, v: &Value) -> Result<Value> {
    let mut f = Flags::new();
    if tool == "google_trends" {
        if let Some(geos) = v.get("geos") {
            let codes = geos
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 40)
                .ok_or("Expected country codes")?
                .iter()
                .map(|s| s.as_str().unwrap_or_default().to_uppercase())
                .collect::<Vec<_>>();
            if codes
                .iter()
                .any(|s| s.len() != 2 || !s.bytes().all(|b| b.is_ascii_uppercase()))
            {
                return Err("Expected two-letter country codes".into());
            }
            f.insert("geo".into(), codes.join(","));
        }
        if v["includeNoise"] == true {
            f.insert("all".into(), String::new());
        }
        if let Ok(file) = env::var("CHRONOPIN_TRENDS_FILE") {
            f.insert("file".into(), file);
        }
        let result = trends(db, &f).await?;
        return Ok(json!({"termsRead":result["total"],"candidates":result["candidates"]}));
    }
    if let Ok(file) = env::var("CHRONOPIN_OIL_FILE") {
        f.insert("file".into(), file);
    }
    announce(db, markets(&f).await?, &f).await
}

pub(crate) async fn chart(db: &Client, f: &Flags) -> Result<Value> {
    let data: Value = if let Some(path) = f.get("file") {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        let id:i32=db.query_one(r#"SELECT id FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND name::text IN ('AI','AI Models')) ORDER BY id DESC LIMIT 1"#,&[]).await?.get(0);
        let mut url = Url::parse(opt(f, "base", "http://127.0.0.1:3080"))?;
        url.set_path(&format!("/api/pins/{id}/model-chart"));
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Use --file offline".into());
        }
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(45))
            .build()?
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?
    };
    Ok(data)
}
