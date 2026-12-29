use super::*;
use crate::imports::{self, shared};
use tokio_postgres::Transaction;

pub(super) async fn gaps(db: &Client, tool: &str, v: &Value) -> Result<Value> {
    let skip = ids(v, "skip")?;
    let limit = bounded(
        v,
        "limit",
        if tool == "product_sales_status" { 8 } else { 5 },
        1,
        30,
    ) as usize;
    let sql = match tool {
        "product_competitor_gaps" => include_str!("productCompetitors.sql"),
        "product_sales_status" => include_str!("productSales.sql"),
        "factory_profile_gaps" => include_str!("factoryProfiles.sql"),
        "model_rubric_gaps" => include_str!("modelRubrics.sql"),
        _ => return Err("Unknown catalog".into()),
    };
    let mut items = vec![];
    let flags = [
        "released",
        "releases",
        "launches",
        "launched",
        "rolls out",
        "unveils",
        "previewed",
        "announces",
        "announced",
    ];
    let reject = regex::Regex::new(
        r"\b(retire[sd]?|shut(s| down)|image|tts|speech|audio|live|lyria|embedding)\b",
    )?;
    let video = regex::Regex::new(
        r"\b(seedance|sora|kling|veo|grok imagine|wan|hailuo|runway|luma|pika)\b",
    )?;
    for row in db.query(sql, &[&skip]).await? {
        let mut item: Value = row.get(0);
        item["pinId"] = item["id"].take();
        item.as_object_mut().unwrap().remove("id");
        item["start"] = json!(
            item["start"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(10)
                .collect::<String>()
        );
        if tool == "model_rubric_gaps" {
            let title = item["title"].as_str().unwrap_or("").to_lowercase();
            if item["predicted"] == true
                || !flags.iter().any(|x| title.contains(x))
                || reject.is_match(&title)
            {
                continue;
            }
            let is_video = video.is_match(&title);
            let mut needs = vec![];
            for (key, need) in [
                (if is_video { "hasVideo" } else { "hasLlm" }, "rubric"),
                ("hasTables", "tables"),
                ("hasImage", "media"),
            ] {
                if item[key] != true {
                    needs.push(need);
                }
            }
            if needs.is_empty() {
                continue;
            }
            item["needs"] = json!(needs);
            item["kind"] = json!(if is_video { "video" } else { "llm" });
        }
        if tool == "product_sales_status" {
            item["rows"] = item["n"].take();
            item["lastChecked"] = item["checked"].take();
        }
        items.push(item)
    }
    let remaining = items.len().saturating_sub(limit);
    if tool == "product_sales_status" {
        let (mut refresh, mut candidates): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|v| v["rows"] != 0);
        refresh.sort_by(|a, b| a["lastChecked"].as_str().cmp(&b["lastChecked"].as_str()));
        candidates.sort_by(|a, b| b["start"].as_str().cmp(&a["start"].as_str()));
        refresh.truncate(limit);
        candidates.truncate(limit - refresh.len());
        return Ok(json!({"refresh":refresh,"candidates":candidates,"remaining":remaining}));
    }
    items.truncate(limit);
    Ok(json!({"gaps":items,"remaining":remaining}))
}
async fn previous(tx: &Transaction<'_>, table: &str, pin: i32) -> Result<Value> {
    Ok(tx
        .query_opt(
            &format!(r#"SELECT to_jsonb(t) FROM "{table}" t WHERE "pinId"=$1 FOR UPDATE"#),
            &[&pin],
        )
        .await?
        .map(|r| r.get(0))
        .unwrap_or_default())
}
fn merged_reviews(old: &Value, reviews: &Value, critic: bool) -> Result<Value> {
    let mut merged = old.as_array().cloned().unwrap_or_default();
    let incoming = reviews
        .as_array()
        .filter(|r| !r.is_empty())
        .ok_or("Supply at least one review")?;
    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::America::Los_Angeles)
        .date_naive();
    for r in incoming {
        if !string(r, "url")?.starts_with("https://")
            || !r["sentiment"]
                .as_f64()
                .is_some_and(|x| (-1.0..=1.0).contains(&x))
        {
            return Err("Expected a scored HTTPS source".into());
        }
        string(r, "title")?;
        string(r, "quote")?;
        let mut review = r.clone();
        if let Some(s) = r["publishedDate"].as_str().filter(|s| !s.is_empty()) {
            if s < "1800-01-01" || s.parse::<chrono::NaiveDate>()? > today {
                return Err("Invalid publication date".into());
            }
        }
        if let Some(existing) = merged.iter_mut().find(|m| m["url"] == r["url"]) {
            if review["publishedDate"].as_str().unwrap_or("").is_empty() {
                review["publishedDate"] = existing["publishedDate"].clone();
            }
            *existing = review;
        } else {
            merged.push(review);
        }
    }
    shared::reviews(&json!(merged), &Value::Null, critic)
}
async fn upsert(tx: &Transaction<'_>, pin: i32, table: &str, data: Value) -> Result<()> {
    // Only pass a record built by the corresponding validator, never raw tool keys.
    let mut keys = vec![];
    let mut updates = vec![];
    for name in data.as_object().ok_or("Expected record")?.keys() {
        if !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("Invalid column".into());
        }
        keys.push(format!(r#""{name}""#));
        updates.push(format!(r#""{name}"=excluded."{name}""#));
    }
    let cols = keys.join(",");
    let edits = updates.join(",");
    tx.execute(&format!(r#"INSERT INTO "{table}" ("pinId",{cols}) SELECT $1,{cols} FROM jsonb_populate_record(NULL::"{table}",$2)
 ON CONFLICT ("pinId") DO UPDATE SET {edits},"checkedAt"=now()"#),&[&pin,&data]).await?;
    Ok(())
}
pub(super) async fn save(db: &mut Client, run: i32, tool: &str, v: &Value) -> Result<Value> {
    let pin = pin_id(v)?;
    let tx = db.transaction().await?;
    budget(&tx, run, tool).await?;
    let title:String=tx.query_one(r#"SELECT title::text FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&pin]).await?.get(0);
    let mut result = json!({"pinId":pin,"saved":true,"production":false});
    match tool {
        "save_pin_sales" => {
            if v["figures"].as_array().is_none_or(Vec::is_empty) {
                return Err("Missing figures".into());
            }
            shared::sales(&tx, pin, &v["figures"]).await?;
            result["rows"] = json!(v["figures"].as_array().unwrap().len());
        }
        "save_product_competitors" => {
            if v["competitors"].as_array().is_none_or(Vec::is_empty) {
                return Err("Missing competitors".into());
            }
            result["rows"] = json!(
                shared::competitors(&tx, pin, &v["competitors"])
                    .await?
                    .len()
            );
        }
        "save_product_blurb" => {
            if string(v, "blurb")?.chars().count() > 220 {
                return Err("Keep blurb to 220 characters".into());
            }
            imports::save_blurb(&tx, &imports::validate_blurb(v)?).await?;
        }
        "save_researched_reviews" => {
            let table = string(v, "table")?;
            let spec = shared::review_table(table)?;
            let old = previous(&tx, spec.1, pin).await?;
            let critic = table == "PinCriticReview";
            if old["source"] == "hand" || (!critic && old.is_null()) {
                return Err("Protected or missing rubric".into());
            }
            let reviews = merged_reviews(&old["reviews"], &v["reviews"], critic)?;
            let basis = string(v, "basis")?;
            if basis.chars().count() > 1000 {
                return Err("Research basis exceeds 1000 characters".into());
            }
            if critic && old.is_null() {
                tx.execute(r#"INSERT INTO "PinCriticReview" ("pinId",reviews,source,basis) VALUES($1,$2,'session',$3)"#,&[&pin,&reviews,&basis]).await?;
            } else {
                tx.execute(&format!(r#"UPDATE "{}" SET reviews=$2, basis=coalesce(basis,$3),"checkedAt"=now() WHERE "pinId"=$1"#,spec.1),&[&pin,&reviews,&basis]).await?;
            }
            result["reviews"] = json!(reviews.as_array().unwrap().len());
        }
        "save_model_rubric" => {
            let table = match string(v, "kind")? {
                "llm" => "PinLlmPerf",
                "video" => "PinVideoPerf",
                _ => return Err("Unknown model kind".into()),
            };
            let old = previous(&tx, table, pin).await?;
            let mut body = v["scores"].clone();
            if !body.is_object() {
                return Err("Missing scores".into());
            }
            for key in ["basis", "sourceUrl", "reviews"] {
                body[key] = v[key].clone();
            }
            body["source"] = json!("session");
            let row = shared::rubric(table, &body, &old)?;
            if !crate::rubrics::store(&tx, table, pin, row).await? {
                return Err("Protected manual record".into());
            }
        }
        "save_model_tables" => {
            if v.get("tables").is_none() && v.get("charts").is_none() {
                return Err("Provide charts or tables".into());
            }
            let old = previous(&tx, "PinPerf", pin).await?;
            let mut input = v.clone();
            for k in ["charts", "tables"] {
                if input.get(k).is_none() {
                    input[k] = old[k].clone();
                }
            }
            upsert(
                &tx,
                pin,
                "PinPerf",
                shared::check("performance", &input, &old)?,
            )
            .await?;
        }
        "save_model_training" => upsert(&tx, pin, "PinModelTraining", shared::training(v)?).await?,
        "save_factory_profile" => {
            let mut profile = v["profile"].clone();
            if !profile.is_object() {
                return Err("Expected factory profile".into());
            }
            profile["assessmentDate"] = json!(chrono::Utc::now().date_naive());
            profile["source"] = json!("session");
            profile["rubricYear"] = json!(2026);
            let old = previous(&tx, "PinFactory", pin).await?;
            let data = shared::check("factory", &profile, &old)?;
            let urls=tx.query(r#"SELECT "sourceUrl" FROM "Pin" WHERE id=$1 UNION SELECT url FROM "PinReference" WHERE "pinId"=$1"#,&[&pin]).await?.into_iter().filter_map(|r|r.get::<_,Option<String>>(0)).collect::<Vec<_>>();
            check_urls(&profile, &urls)?;
            upsert(&tx, pin, "PinFactory", data).await?;
        }
        "save_market_impact" => {
            upsert(
                &tx,
                pin,
                "PinMarketImpact",
                shared::check("market-impact", v, &Value::Null)?,
            )
            .await?
        }
        "save_pin_forecast" => {
            upsert(
                &tx,
                pin,
                "PinForecast",
                shared::check("forecast", v, &Value::Null)?,
            )
            .await?
        }
        _ => return Err("Unknown catalog write".into()),
    }
    log(&tx, run, tool, Some(pin), &title).await?;
    tx.commit().await?;
    Ok(result)
}
fn check_urls(v: &Value, known: &[String]) -> Result<()> {
    match v {
        Value::Array(a) => {
            for x in a {
                check_urls(x, known)?;
            }
        }
        Value::Object(m) => {
            for (k, x) in m {
                if k == "url"
                    && x.as_str()
                        .is_some_and(|url| !known.iter().any(|s| s == url))
                {
                    return Err("Add the evidence URL as a pin reference first".into());
                }
                check_urls(x, known)?;
            }
        }
        _ => (),
    }
    Ok(())
}
#[test]
fn checked_reviews() {
    let old =
        json!([{"url":"https://example.org/story","title":"First","publishedDate":"2022-01-01"}]);
    let mut fresh = json!([{"url":"https://example.org/story","title":"Second","sentiment":0.4,"quote":"Text"}]);
    let merged = merged_reviews(&old, &fresh, true).unwrap();
    assert_eq!(merged[0]["publishedDate"], "2022-01-01");
    fresh[0]["publishedDate"] = json!("3000-01-01");
    assert!(merged_reviews(&old, &fresh, true).is_err());
}
