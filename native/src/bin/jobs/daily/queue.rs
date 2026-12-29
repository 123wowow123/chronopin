use super::*;
use chrono::{DateTime, Datelike, Utc};
use std::collections::BTreeSet;
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub(super) async fn call(
    db: &mut Client,
    tool: &str,
    v: &Value,
    since: DateTime<Utc>,
) -> Result<Value> {
    let skip = ids(v, "skip")?;
    let limit = bounded(v, "limit", 10, 1, 30);
    match tool {
        "review_research_gaps" => reviews(db, &skip, bounded(v, "limit", 5, 1, 20)).await,
        "product_candidates" => products(db, bounded(v, "staleDays", 21, 1, 365) as i32).await,
        "restaurant_regions" => restaurants(db, since).await,
        "predicted_date_checks" => dates(db, v).await,
        "model_scores" => scores(db).await,
        "predicted_pins" => {
            let exclude = ids(v, "exclude")?;
            let mut pins = rows(
                db,
                include_str!("predicted.sql"),
                &[
                    &regions::CURATORS,
                    &exclude,
                    &bounded(v, "limit", 20, 1, 50),
                    &(v["unthreadedOnly"] != false),
                ],
            )
            .await?;
            let mut result = rows(db, include_str!("predictedTotals.sql"), &[]).await?[0].take();
            let rethreads = crate::predicted::suggest(db, pins.as_array_mut().unwrap()).await?;
            result["pins"] = pins;
            result["duplicateRethreads"] = json!(rethreads);
            Ok(result)
        }
        "duplicate_pairs" => duplicates(db, bounded(v, "limit", 10, 1, 50)).await,
        "market_impact_candidates" | "forecast_candidates" => {
            let mut results = if tool == "forecast_candidates" {
                rows(
                    db,
                    include_str!("forecast.sql"),
                    &[&limit, &(bounded(v, "staleDays", 3, 1, 90) as i32), &skip],
                )
                .await?
            } else {
                rows(
                    db,
                    include_str!("impact.sql"),
                    &[
                        &limit,
                        &(bounded(v, "daysBack", 3, 0, 365) as i32),
                        &(bounded(v, "daysAhead", 14, 0, 365) as i32),
                        &skip,
                    ],
                )
                .await?
            };
            let remaining = results[0]["total"]
                .as_u64()
                .unwrap_or(0)
                .saturating_sub(list(&results).len() as u64);
            for item in results.as_array_mut().unwrap() {
                item.as_object_mut().unwrap().remove("total");
            }
            Ok(json!({"candidates":results,"remaining":remaining}))
        }
        _ => Err("Unknown queue".into()),
    }
}
async fn products(db: &Client, days: i32) -> Result<Value> {
    let mut out = vec![];
    let config = db
        .query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='timelineConfidence'"#,
            &[],
        )
        .await?
        .map(|r| r.get::<_, Value>(0))
        .unwrap_or_default();
    let min = match (config["enabled"].as_bool(), config["threshold"].as_i64()) {
        (Some(enabled), Some(n @ 0..=100)) => enabled.then_some(n as i32),
        _ => Some(70),
    };
    let omit = vec![
        "Restaurant",
        "Restaurant Opening",
        "Top Restaurants",
        "Movie",
        "Festival",
        "Conference",
    ];
    for name in [
        "Electronics",
        "Audio",
        "Fashion",
        "Watches",
        "Gaming",
        "Tabletop",
        "Collectibles",
        "Ice Cream",
        "Snack",
        "Alcoholic Drinks",
        "Comics",
    ] {
        let pins = db
            .query(
                include_str!("shelf.sql"),
                &[&name, &min, &12i32, &omit, &Vec::<i32>::new(), &None::<i32>],
            )
            .await?
            .into_iter()
            .map(|r| r.get(0))
            .collect::<Vec<i32>>();
        if pins.is_empty() {
            continue;
        }
        for r in list(&rows(db, include_str!("products.sql"), &[&pins, &days]).await?) {
            out.push(json!({"pinId":r["id"],"shelf":name,"productName":r["productName"],"title":r["title"],"description":r["description"],"company":r["company"],"rating":r["rating"],"blurb":r["blurb"],"blurbDays":r["days"]}));
        }
    }
    Ok(json!({"shelfSize":12,"products":out}))
}
async fn reviews(db: &Client, skip: &[i32], n: i64) -> Result<Value> {
    let mut rubric = vec![];
    let limit = n as usize;
    for table in crate::sentiment::TABLES {
        if table == "PinCriticReview" {
            continue;
        }
        let query = include_str!("review.sql").replace("{table}", table);
        let min = if table == "PinTaste" { 1i32 } else { 3 };
        for mut r in list(&rows(db, &query, &[&skip, &min, &(n + 1)]).await?).to_vec() {
            r["table"] = json!(table);
            rubric.push(r);
        }
        if rubric.len() > limit {
            break;
        }
    }
    let mut critics =
        list(&rows(db, include_str!("critics.sql"), &[&skip, &(n + 1)]).await?).to_vec();
    let mut building = list(&rows(db, include_str!("construction.sql"), &[&skip]).await?).to_vec();
    let re = regex::Regex::new(r"(?i)complet|deliver|open")?;
    let year = regex::Regex::new(r"\b20\d\d\b")?;
    for r in &mut building {
        r["completionYear"] = json!(
            list(&r["milestones"])
                .iter()
                .filter(|p| re.is_match(text(&p["label"])))
                .find_map(|p| year.find(text(&p["date"]))?.as_str().parse::<i32>().ok())
        );
        r.as_object_mut().unwrap().remove("milestones");
    }
    let now = Utc::now().year() as i64;
    building.sort_by_key(|r| {
        (
            r["completionYear"]
                .as_i64()
                .map(|n| (n - now).abs())
                .unwrap_or(999),
            r["pinId"].as_i64(),
        )
    });
    let more = (rubric.len() > limit, critics.len() > limit);
    for a in [&mut rubric, &mut critics, &mut building] {
        a.truncate(limit);
    }
    Ok(
        json!({"rubric":rubric,"critics":critics,"construction":building,"moreRubrics":more.0,"moreCritics":more.1,"reviewRubric":"Use dated, attributable public excerpts and original links. Score the reviewer's view of the product between -1 and 1, with 0 neutral. Never infer a quote."}),
    )
}
async fn duplicates(db: &Client, n: i64) -> Result<Value> {
    let mut pairs=rows(db,r#"SELECT d."pinId",d."otherPinId",d.reason,d.score,d.verdict,d."verdictReasoning",
 (SELECT json_agg(json_build_object('id',p.id,'title',p.title,'description',left(p.description,900),'utcStartDateTime',p."utcStartDateTime",'sourceUrl',p."sourceUrl",'parentId',p."parentId",'references',ARRAY(SELECT url FROM "PinReference" r WHERE r."pinId"=p.id))) FROM "Pin" p WHERE p.id IN (a.id,b.id)) pins
 FROM "PinDuplicate" d JOIN "Pin" a ON a.id=d."pinId" JOIN "Pin" b ON b.id=d."otherPinId" WHERE d.status='suggested' AND d.verdict IS DISTINCT FROM 'unsure' AND a."utcDeletedDateTime" IS NULL AND b."utcDeletedDateTime" IS NULL ORDER BY d.verdict IS NULL,d.score DESC NULLS LAST,d."pinId",d."otherPinId" LIMIT $1"#,&[&(n+1)]).await?;
    let pairs = pairs.as_array_mut().unwrap();
    let more = pairs.len() > n as usize;
    pairs.truncate(n as usize);
    fn urls(p: &Value) -> BTreeSet<&str> {
        list(&p["references"])
            .iter()
            .chain([&p["sourceUrl"]])
            .filter_map(Value::as_str)
            .collect()
    }
    for p in pairs.iter_mut() {
        p["sharedLinks"] = json!(
            urls(&p["pins"][0])
                .intersection(&urls(&p["pins"][1]))
                .collect::<Vec<_>>()
        );
    }
    Ok(json!({"pairs":pairs,"more":more}))
}
async fn scores(db: &Client) -> Result<Value> {
    let mut f = Flags::new();
    if let Ok(file) = env::var("CHRONOPIN_CHART_FILE") {
        f.insert("file".into(), file);
    }
    if let Ok(base) = env::var("CHRONOPIN_JOBS_ORIGIN") {
        f.insert("base".into(), base);
    }
    let chart = crate::research::chart(db, &f).await?;
    let pts = list(&chart["points"]);
    if pts.is_empty() {
        return Err("No model scores available".into());
    }
    let frontier = crate::research::front(pts);
    let mut ids = frontier.iter().copied().collect::<Vec<_>>();
    let unscored = if chart["unscored"].is_object() {
        std::slice::from_ref(&chart["unscored"])
    } else {
        list(&chart["unscored"])
    };
    ids.extend(
        unscored
            .iter()
            .filter_map(|u| i32::try_from(u["pinId"].as_i64()?).ok()),
    );
    let mut awaiting = vec![];
    let mut needs = vec![];
    for p in list(&rows(db,r#"SELECT id,title,greatest(0,extract(day FROM now()-"utcStartDateTime")::int) AS days, ARRAY(SELECT name::text FROM "PinTag" t WHERE t."pinId"=p.id AND source='user') AS tags,EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND name='Frontier Model') AS tagged FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (p.id=ANY($1::int[]) OR EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND name IN ('AI Models','AI Model'))) ORDER BY days DESC"#,&[&ids]).await?){
 let id=pin_id(&json!({"pinId":p["id"]}))?;
 if frontier.contains(&id)&&p["tagged"]==false{
 let models=pts.iter().filter(|m|m["pinId"]==id).map(|m|format!("{} ({})",text(&m["name"]),m["year"])).collect::<Vec<_>>();
 needs.push(json!({"pinId":id,"title":p["title"],"models":models,"userTags":p["tags"]}));
 }
 for m in unscored{
 let name=text(&m["name"]);
 if m["pinId"]==id||m["pinId"].is_null()&&!name.is_empty()&&text(&p["title"]).to_lowercase().contains(&name.to_lowercase()){
 awaiting.push(json!({"pinId":id,"title":p["title"],"model":name,"year":m["year"],"price":m["price"],"daysWaiting":p["days"]}));break;
 }}
 }
    Ok(
        json!({"scoredModels":pts.len(),"awaiting":awaiting,"needsFrontierTag":needs,"arenaPublishedOn":chart["publishedOn"]}),
    )
}
fn reason(pin: &Value, market: &Value, now: DateTime<Utc>) -> Option<&'static str> {
    let passed = text(&pin["utcStartDateTime"])
        .parse::<DateTime<Utc>>()
        .ok()?
        .date_naive()
        < now.date_naive();
    let outcomes = list(&market["outcomes"]);
    if outcomes.is_empty() {
        return None;
    }
    if market["closed"] == true {
        return (passed
            || outcomes
                .iter()
                .any(|p| p["probability"].as_f64().unwrap_or(0.) >= 0.99))
        .then_some("resolved");
    }
    if passed {
        return Some("missed");
    }
    let date=regex::Regex::new(r"(?i)^(?:(?:on or )?(?:before|by|after)\s+)?(?:(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|jun(?:e)?|jul(?:y)?|aug(?:ust)?|sep(?:tember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)(?:\s+\d{1,2}(?:st|nd|rd|th)?)?(?:,?\s*\d{4})?|q[1-4]\s*\d{4}|(?:end of\s+)?20\d\d)$").ok()?;
    if outcomes.len() > 1
        && outcomes
            .iter()
            .all(|o| date.is_match(text(&o["label"]).trim()))
    {
        return Some("ladder");
    }
    let stale = text(&pin["utcUpdatedDateTime"])
        .parse::<DateTime<Utc>>()
        .map_or(true, |t| now - t > chrono::Duration::hours(12));
    (stale
        && regex::Regex::new(r"\d(?:\.\d+)?\s?%")
            .ok()?
            .is_match(text(&pin["title"])))
    .then_some("odds")
}
async fn dates(db: &Client, v: &Value) -> Result<Value> {
    let all = rows(db, include_str!("dates.sql"), &[&ids(v, "exclude")?]).await?;
    let fixture = env::var("CHRONOPIN_PREDICTIONS_FILE")
        .ok()
        .map(|f| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(f)?)?) })
        .transpose()?;
    let pins = list(&all);
    let mut out = vec![];
    for pin in pins.iter().take(150) {
        for raw in std::iter::once(&pin["sourceUrl"])
            .chain(list(&pin["references"]).iter().map(|r| &r["url"]))
            .filter_map(Value::as_str)
        {
            if crate::sources::market_key(raw).is_none() {
                continue;
            }
            let market = if let Some(f) = &fixture {
                Some(f["odds"][raw].clone())
            } else {
                crate::sources::prediction_odds(raw).await
            };
            let Some(mut market) = market.filter(|m| !list(&m["outcomes"]).is_empty()) else {
                continue;
            };
            let Some(why) = reason(pin, &market, Utc::now()) else {
                break;
            };
            if let Some(items) = market["outcomes"].as_array_mut() {
                items.truncate(15);
            }
            let mut result = pin.clone();
            result.as_object_mut().unwrap().remove("references");
            result["reason"] = json!(why);
            result["market"] = market;
            out.push(result);
            break;
        }
    }
    out.sort_by_key(|r| match text(&r["reason"]) {
        "missed" => 0,
        "ladder" => 1,
        "resolved" => 2,
        _ => 3,
    });
    let found = out.len();
    out.truncate(bounded(v, "limit", 25, 1, 60) as usize);
    Ok(json!({"candidates":pins.len(),"read":pins.len().min(150),"found":found,"pins":out}))
}
async fn restaurants(db: &Client, since: DateTime<Utc>) -> Result<Value> {
    let cities: BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../../pages/data/restaurants.json"))?;
    let names = cities
        .values()
        .filter_map(|r| r.first())
        .collect::<Vec<_>>();
    let records=rows(db,r#"SELECT c.enabled,c.profile->'tile' AS tile,c.profile->>'pinSourceUrl' AS url,p.id FROM "RestaurantContent" c LEFT JOIN "Pin" p ON p."sourceUrl"=c.profile->>'pinSourceUrl' AND p."utcDeletedDateTime" IS NULL"#,&[]).await?;
    let tiles = list(&records)
        .iter()
        .map(|t| (text(&t["url"]), t))
        .collect::<BTreeMap<_, _>>();
    let urls = tiles
        .iter()
        .filter(|(_, t)| t["enabled"] == true && t["tile"]["kind"] == "opening")
        .map(|(url, _)| *url)
        .collect::<Vec<_>>();
    let openings = rows(db, include_str!("regions.sql"), &[&names, &urls]).await?;
    let specials=db.query(r#"SELECT "regionSlug",count(*) FROM "RestaurantSpecialVenue" WHERE enabled AND "regionSlug" IS NOT NULL GROUP BY 1"#,&[]).await?.into_iter().map(|r|(r.get::<_,String>(0),r.get::<_,i64>(1))).collect::<BTreeMap<_,_>>();
    let mut output = vec![];
    for (slug, region) in &cities {
        let Some(name) = region.first() else { continue };
        let target = if region.last().is_some_and(|n| n == "China") {
            35
        } else {
            12
        };
        let mut ids = BTreeSet::new();
        let mut fresh = vec![];
        let mut new = 0;
        let mut upcoming = 0;
        let catalog = tiles
            .values()
            .filter(|t| t["enabled"] == true && t["tile"]["regionSlug"] == slug.as_str())
            .collect::<Vec<_>>();
        let top = catalog
            .iter()
            .filter(|t| t["tile"]["kind"] == "top" && t["id"].is_number())
            .count() as i64;
        let checked = catalog
            .iter()
            .filter_map(|t| t["tile"]["checkedAt"].as_str())
            .max();
        let discounts = *specials.get(slug).unwrap_or(&0);
        for p in list(&openings) {
            let tile = tiles.get(text(&p["sourceUrl"]));
            if tile.is_some_and(|t| t["enabled"] != true) {
                continue;
            }
            let entry = tile.map(|t| &t["tile"]).unwrap_or(&Value::Null);
            if entry.is_object() {
                if entry["kind"] != "opening" || entry["regionSlug"] != slug.as_str() {
                    continue;
                }
            } else if p["opening"] != true || !text(&p["region"]).eq_ignore_ascii_case(name) {
                continue;
            }
            if !ids.insert(p["id"].as_i64()) {
                continue;
            }
            if text(&p["created"])
                .parse::<DateTime<Utc>>()
                .is_ok_and(|t| t > since)
            {
                fresh.push(json!({"id":p["id"],"title":p["title"],"created":p["created"]}));
            }
            if let Ok(date) = text(&p["day"]).parse::<chrono::NaiveDate>() {
                let age = (Utc::now().date_naive() - date).num_days();
                if age < 0
                    || age <= 90
                        && !(p["dateConfidence"] == "confirmed"
                            || entry["openingConfirmed"] == true && entry["day"] == p["day"])
                {
                    upcoming += 1
                } else if age <= 90 {
                    new += 1
                }
            }
        }
        let counts = [upcoming, new, top, discounts];
        let gaps = counts.map(|n| (target - n).max(0));
        if gaps.iter().sum::<i64>() == 0 && fresh.is_empty() {
            continue;
        }
        let tabs = |[upcoming, new, top, discounts]: [i64; 4]| json!({"upcoming":upcoming,"new":new,"top":top,"discounts":discounts});
        output.push((fresh.is_empty(),-gaps.iter().sum::<i64>(),json!({"slug":slug,"region":name,"page":format!("/restaurants/{slug}"),"newPins":fresh,"openingPins":ids.len(),"catalogEntries":catalog.len(),"checkedAt":checked,"counts":tabs(counts),"needed":tabs(gaps),"targetPerTab":target})));
    }
    output.sort_by_key(|p| (p.0, p.1));
    Ok(Value::Array(
        output.into_iter().map(|(_, _, v)| v).collect(),
    ))
}
#[test]
fn market_dates() {
    let now = "2028-01-01T00:00:00Z".parse().unwrap();
    let mut p = json!({"utcStartDateTime":"2028-01-15T00:00:00Z","title":"57% chance"});
    let mut m =
        json!({"closed":false,"outcomes":[{"label":"Q1 2029"},{"label":"Before December 12"}]});
    assert_eq!(reason(&p, &m, now), Some("ladder"));
    m["outcomes"][0]["label"] = json!("No");
    assert_eq!(reason(&p, &m, now), Some("odds"));
    m["closed"] = json!(true);
    assert_eq!(reason(&p, &m, now), None);
    p["utcStartDateTime"] = json!("2027-01-01T00:00:00Z");
    assert_eq!(reason(&p, &m, now), Some("resolved"));
    m["closed"] = json!(false);
    assert_eq!(reason(&p, &m, now), Some("missed"));
}
