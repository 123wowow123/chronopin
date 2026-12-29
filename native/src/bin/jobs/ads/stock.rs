use super::*;
#[path = "../../../extra/shopping.rs"]
mod shopping;
fn movie_title(work: Option<&str>, pin: &str) -> Option<String> {
    static YEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s*\((?:19|20)\d{2}\)\s*$").unwrap());
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"['‘"“]([^'’"”]{2,})['’"”]"#).unwrap());
    static EVENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s+(?:(?:finally|officially)\s+)?(?:premieres?|releases?|is released|opens?|arrives?|launches?|debuts?|swings into|returns?|hits|comes to|streams|set for|gets|trailer|coming to|lands)\b").unwrap()
    });
    let value = work
        .filter(|s| s.trim().chars().count() > 1)
        .or_else(|| {
            QUOTED
                .captures(pin)
                .and_then(|m| m.get(1).map(|m| m.as_str()))
        })
        .unwrap_or_else(|| {
            EVENT
                .find_iter(pin)
                .last()
                .map(|m| &pin[..m.start()])
                .unwrap_or(pin)
        });
    let title = YEAR
        .replace(value, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (title.chars().count() > 1).then_some(title)
}
#[test]
fn exact_titles() {
    assert_eq!(
        movie_title(Some("Dune (2021)"), "x").as_deref(),
        Some("Dune")
    );
    assert_eq!(
        movie_title(None, "A Test Movie finally premieres in theaters").as_deref(),
        Some("A Test Movie")
    );
    assert_eq!(
        movie_title(None, "‘The Mountain’ trailer").as_deref(),
        Some("The Mountain")
    );
    assert!(shopping::exact("The Mountain", "Mountain collectible"));
    assert!(!shopping::exact("The Mountain", "Case for Mountain"));
}

use chrono::{Duration, NaiveDate, Utc};
static DAYS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../api/holidays.json")).unwrap());
const TIERS: [&str; 3] = ["value", "mid", "premium"];
pub(super) fn tier(id: &str, facts: &Value) -> &'static str {
    let Some(price) = facts["price"].as_f64() else {
        return "value";
    };
    let budget = &SHOPS[id]["budget"];
    if price < budget[0].as_f64().unwrap_or_default() {
        "value"
    } else if price < budget[1].as_f64().unwrap_or_default() {
        "mid"
    } else {
        "premium"
    }
}
pub(super) async fn needing(db: &Client, limit: i64) -> Result<Value> {
    Ok(Value::Array(
        db.query(include_str!("needs.sql"), &[&limit])
            .await?
            .into_iter()
            .map(|r| r.get(0))
            .collect(),
    ))
}
fn reviewed(hit: &Value, rating: f64, reviews: i64) -> bool {
    hit["sponsored"] == false
        && hit["rating"].as_f64().is_some_and(|r| r >= rating)
        && hit["reviews"].as_i64().is_some_and(|n| n >= reviews)
}
pub(super) async fn movies(
    db: &mut Client,
    reader: &mut Reader,
    ids: &[i32],
    limit: i64,
    max: usize,
) -> Result<Value> {
    let rows=db.query(r#"SELECT p.id,p.title,p."productName" FROM "Pin" p
 WHERE p."utcDeletedDateTime" IS NULL AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category' AND t.name='Movie')
 AND (SELECT count(*) FROM "PinAd" a WHERE a."pinId"=p.id AND a.status='ok')<2
 AND (CASE WHEN cardinality($2::int[])>0 THEN p.id=ANY($2) ELSE p."utcStartDateTime">=now()-interval '120 days' AND p."utcStartDateTime"<now()+interval '45 days' END)
 ORDER BY abs(extract(epoch FROM p."utcStartDateTime"-now())) LIMIT $1"#,&[&limit,&ids]).await?;
    let reject = Regex::new(
        r"(?i)\b(blu-?ray|dvd|4k|digital|soundtrack|cd|vinyl|book|novel|paperback|hardcover|poster|sticker)\b",
    )?;
    let mut out = vec![];
    for row in rows {
        let id: i32 = row.get(0);
        let Some(title) = movie_title(row.get(2), row.get(1)) else {
            continue;
        };
        let mut added = vec![];
        let mut tried = HashSet::new();
        for kind in [
            "plush",
            "toy",
            "Funko Pop",
            "LEGO",
            "action figure",
            "costume",
        ] {
            if added.len() >= max {
                break;
            }
            let Some(hits) = reader.search(&format!("{title} {kind}")).await else {
                continue;
            };
            if let Some(hit) = hits.iter().find(|h| {
                reviewed(h, 4.3, 100)
                    && !reject.is_match(str_at(h, "title"))
                    && shopping::exact(&title, str_at(h, "title"))
                    && !tried.contains(str_at(h, "asin"))
            }) {
                let asin = str_at(hit, "asin");
                tried.insert(asin.to_owned());
                let result = PIN
                    .add(
                        db,
                        reader,
                        &json!({"pinId":id,"url":format!("https://www.amazon.com/dp/{asin}")}),
                        None,
                        "movies",
                    )
                    .await?;
                if let Some(a) = result.get("added") {
                    added.push(json!({"asin":asin,"title":a["title"]}))
                }
            }
        }
        out.push(json!({"pinId":id,"title":row.get::<_,&str>(1),"added":added}));
    }
    Ok(out.into())
}
pub(super) async fn coverage(db: &Client) -> Result<Value> {
    let today = Utc::now().date_naive();
    let mut events = window::active(&DAYS, today, 59, 7)
        .into_iter()
        .map(|(k, d)| (k, Some(d)))
        .collect::<BTreeMap<_, _>>();
    for r in db.query(r#"SELECT DISTINCT ("utcStartDateTime" AT TIME ZONE 'UTC')::date FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "utcStartDateTime" IS NOT NULL"#,&[]).await?{
 let day:NaiveDate=r.get(0);
 for key in DAYS["days"][day.format("%Y").to_string()][day.format("%m-%d").to_string()].as_array().into_iter().flatten(){
 if let Some(k)=key[0].as_str(){events.entry(k.to_owned()).or_insert(None);}
 }
 }
    let mut counts = json!({});
    for r in db.query(r#"SELECT holiday,tier,count(*)::int FROM "HolidayAd" WHERE status='ok' GROUP BY holiday,tier"#,&[]).await?{
 counts[r.get::<_,&str>(0)][r.get::<_,&str>(1)]=r.get::<_,i32>(2).into()
 }
    let mut out = vec![];
    for (id, d) in events {
        if SHOPS.get(&id).is_none() {
            continue;
        }
        let mut tiers = json!({});
        let mut short = vec![];
        for k in TIERS {
            let n = counts[&id][k].as_i64().unwrap_or(0);
            tiers[k] = n.into();
            if n < 2 {
                short.push(k)
            }
        }
        out.push(json!({"id":id,"name":DAYS["defs"][&id]["name"],"daysFromStart":d,"start":d.map(|d|today-Duration::days(d)),"tiers":tiers,"short":short,"reason":if d.is_some(){"window"}else{"pins"}}))
    }
    out.sort_by_key(|v| {
        (
            v["reason"] == "pins",
            std::cmp::Reverse(v["daysFromStart"].as_i64()),
            std::cmp::Reverse(v["short"].as_array().unwrap().len()),
        )
    });
    Ok(out.into())
}
fn suitable(title: &str, q: &str, keywords: &Value) -> bool {
    static REJECT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)supplement|detox|capsule|\bpills?\b|shampoo|hair loss|\bliver\b|weight loss|vitamin|\bcbd\b|hemp|cannabis|alcohol|whiskey|vodka|\b(wine|beer|sake|knife|gun|crafts?|diy|wedding)\b|vape|nicotine|cigar|sexy|lingerie|adult|masquerade|scrapbook").unwrap()
    });
    let title = title.to_lowercase();
    if REJECT.is_match(&title) {
        return false;
    }
    if keywords.as_array().is_some_and(|keys| {
        !keys.is_empty()
            && !keys
                .iter()
                .filter_map(Value::as_str)
                .any(|s| title.contains(s))
    }) {
        return false;
    }
    let lower = q.to_lowercase();
    let mut words = lower
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| {
            s.len() >= 4
                && !matches!(
                    *s,
                    "gift"
                        | "gifts"
                        | "sets"
                        | "festival"
                        | "chinese"
                        | "with"
                        | "holiday"
                        | "traditional"
                )
        })
        .peekable();
    words.peek().is_none()
        || words.any(|w| {
            let w = w.strip_suffix('s').unwrap_or(w);
            title.contains(w) || (w == "mooncake" && title.contains("moon cake"))
        })
}
fn score(v: &Value) -> f64 {
    v["rating"].as_f64().unwrap_or_default()
        * (v["reviews"].as_f64().unwrap_or_default() + 10.).log10()
}
pub(super) async fn fill(
    db: &mut Client,
    reader: &mut Reader,
    only: Option<&str>,
    run: Option<i32>,
) -> Result<Value> {
    let mut added = vec![];
    let mut lacking = vec![];
    let mut problems = vec![];
    let mut pins = 0;
    for h in coverage(db).await?.as_array().unwrap() {
        let id = str_at(h, "id");
        let short = h["short"].as_array().unwrap();
        if only.is_some_and(|s| s != id) || short.is_empty() {
            continue;
        }
        if h["reason"] == "pins" {
            pins += 1;
            if pins > 3 {
                break;
            }
        }
        let mut existing = db
            .query(r#"SELECT asin FROM "HolidayAd" WHERE holiday=$1"#, &[&id])
            .await?
            .iter()
            .map(|r| r.get::<_, String>(0))
            .collect::<HashSet<_>>();
        let mut lists = vec![];
        for q in SHOPS[id]["queries"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
        {
            let Some(mut hits) = reader.search(q).await else {
                problems.push(format!("{id} {q}: no readable results"));
                continue;
            };
            hits.retain(|v| {
                reviewed(v, 4., 5)
                    && v["price"].is_number()
                    && suitable(str_at(v, "title"), q, &SHOPS[id]["keywords"])
                    && existing.insert(str_at(v, "asin").into())
            });
            hits.sort_by(|a, b| score(b).total_cmp(&score(a)));
            lists.push(hits)
        }
        for band in short.iter().filter_map(Value::as_str) {
            let mut have = h["tiers"][band].as_i64().unwrap();
            let mut refused = vec![];
            let mut candidates = lists
                .iter()
                .map(|l| l.iter().filter(|v| tier(id, v) == band))
                .collect::<Vec<_>>();
            let hits = (0..4)
                .flat_map(|_| {
                    candidates
                        .iter_mut()
                        .filter_map(|iter| iter.next())
                        .collect::<Vec<_>>()
                })
                .take(4);
            for hit in hits {
                if have >= 2 {
                    break;
                }
                let v = json!({"holiday":id,"url":format!("https://www.amazon.com/dp/{}",str_at(hit,"asin"))});
                let r = HOLIDAY
                    .add(db, reader, &v, run, "holiday_ads_check")
                    .await?;
                if let Some(a) = r.get("added") {
                    if a["tier"] == band {
                        have += 1
                    }
                    added.push(json!({"holiday":id,"tier":a["tier"],"title":a["title"],"price":a["price"],"rating":a["rating"],"reviews":a["reviewCount"]}));
                } else {
                    refused.push(str_at(&r, "rejected").to_owned())
                }
            }
            if have < 2 {
                lacking.push(json!({"holiday":id,"tier":band,"why":if refused.is_empty(){"no search result in this price range clears the bar".to_owned()}else{refused.into_iter().take(2).collect::<Vec<_>>().join(", ")}}))
            }
        }
    }
    Ok(json!({"added":added,"lacking":lacking,"problems":problems}))
}
#[test]
fn shop_inventory() {
    assert_eq!(SHOPS.as_object().unwrap().len(), 38);
    for id in SHOPS.as_object().unwrap().keys() {
        assert!(DAYS["defs"][id]["name"].is_string(), "{id}");
        for i in 0..2 {
            assert_eq!(
                tier(id, &json!({"price":SHOPS[id]["budget"][i]})),
                TIERS[i + 1]
            )
        }
    }
    assert!(suitable("Moon cakes", "mooncakes", &Value::Null));
    assert!(!suitable("Mooncake supplement", "mooncakes", &Value::Null));
}
