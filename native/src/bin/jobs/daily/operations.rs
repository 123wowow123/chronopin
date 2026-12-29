use super::*;
use crate::remote_admin::Admin;
fn curator(v: &Value) -> Result<String> {
    let name = string(v, "curator")?.trim_start_matches('@').to_lowercase();
    if !regions::CURATORS.contains(&name.as_str()) {
        return Err("Unknown curator".into());
    }
    Ok(name)
}
fn create(v: &Value) -> Result<Value> {
    let mut item = v["pin"].clone();
    for k in ["title", "utcStartDateTime", "sourceUrl"] {
        string(&item, k)?;
    }
    let map = item.as_object_mut().ok_or("Expected pin")?;
    for key in ["userId", "id", "user", "userName"] {
        map.remove(key);
    }
    item["userName"] = json!(curator(v)?);
    Ok(json!({"pins":[item]}))
}
fn metrics(html: &str) -> (usize, usize) {
    let plain = |s: &str| {
        scraper::Html::parse_fragment(s)
            .root_element()
            .text()
            .collect::<String>()
            .trim()
            .chars()
            .count()
    };
    let table = regex::Regex::new(r"(?is)<table\b.*?</table>").unwrap();
    let block = regex::Regex::new(r"(?i)</?(?:p|li|ul|ol|h3|h4|blockquote)\b[^>]*>|\n").unwrap();
    (
        plain(html),
        block
            .split(&table.replace_all(html, "\n"))
            .filter(|s| plain(s) > 450)
            .count(),
    )
}
fn patch(pin: &Value, update: &Value) -> Result<Value> {
    let mut p = update.clone();
    let obj = p
        .as_object_mut()
        .filter(|o| !o.is_empty())
        .ok_or("Expected nonempty patch")?;
    for k in ["id", "userId", "userName", "user"] {
        if obj.contains_key(k) {
            return Err("Cannot change author or id".into());
        }
    }
    if let Some(html) = update["longFormSummary"].as_str() {
        let markets = std::iter::once(&pin["sourceUrl"]).chain(
            pin["references"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| &r["url"]),
        );
        if markets
            .filter_map(Value::as_str)
            .any(|s| s.contains("polymarket.com/") || s.contains("kalshi.com/"))
        {
            let before = metrics(pin["longFormSummary"].as_str().unwrap_or_default());
            let after = metrics(html);
            if after.1 > before.1 || after.0 > 3000 && after.0 > before.0 {
                return Err("Shorten the prediction market summary or split long blocks".into());
            }
        }
    }
    if let Some(add) = obj.remove("addReferences") {
        let mut refs = update
            .get("references")
            .unwrap_or(&pin["references"])
            .as_array()
            .cloned()
            .unwrap_or_default();
        for r in add.as_array().ok_or("Expected references")? {
            let url = string(r, "url")?;
            if !refs.iter().any(|known| known["url"] == url) {
                refs.push(r.clone());
            }
        }
        obj.insert("references".into(), Value::Array(refs));
    }
    if obj.contains_key("addMedia") || obj.contains_key("removeMediumIds") {
        let remove = ids(update, "removeMediumIds")?;
        obj.remove("removeMediumIds");
        let mut media = update
            .get("media")
            .unwrap_or(&pin["media"])
            .as_array()
            .cloned()
            .unwrap_or_default();
        media.retain(|r| !remove.iter().any(|id| r["id"] == *id));
        if let Some(add) = obj.remove("addMedia") {
            media.extend_from_slice(add.as_array().ok_or("Expected media")?);
        }
        obj.insert("media".into(), Value::Array(media));
    }
    Ok(p)
}
async fn decide(db: &mut Client, run: i32, v: &Value) -> Result<Value> {
    let a = pin_id(v)?;
    let b = pin_id(&json!({"pinId":v["otherPinId"]}))?;
    if a == b {
        return Err("Expected two different pins".into());
    }
    let (a, b) = (a.min(b), a.max(b));
    let decision = string(v, "decision")?;
    let reason = cut(string(v, "reasoning")?, 2000);
    let status = match decision {
        "same" => "confirmed",
        "different" => "rejected",
        "unsure" => "suggested",
        _ => return Err("Invalid decision".into()),
    };
    let tx = db.transaction().await?;
    budget(&tx, run, "decide_duplicate").await?;
    let count=tx.execute(r#"UPDATE "PinDuplicate" d SET status=$3::text,verdict=$4,"verdictReasoning"=$5,"utcVerifiedDateTime"=now(),"utcDecidedDateTime"=CASE WHEN $3::text='suggested' THEN NULL ELSE now() END FROM "Pin" a,"Pin" b WHERE d."pinId"=$1 AND d."otherPinId"=$2 AND d.status='suggested' AND a.id=$1 AND b.id=$2 AND a."utcDeletedDateTime" IS NULL AND b."utcDeletedDateTime" IS NULL"#,&[&a,&b,&status,&decision,&reason]).await.map_err(|e|format!("Duplicate update failed: {}",e.as_db_error().map(|e|e.message()).unwrap_or("query error")))?;
    if count != 1 {
        return Err("Pair missing or already decided".into());
    }
    if status == "confirmed" {
        crate::sources::confirmed_pair(&tx, a, b).await?;
    }
    log(
        &tx,
        run,
        "decide_duplicate",
        Some(a),
        &format!("{a}/{b} {decision} {reason}"),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"pinId":a,"otherPinId":b,"verdict":decision,"status":status}))
}
pub(super) async fn call(db: &mut Client, run: i32, tool: &str, v: &Value) -> Result<Value> {
    if tool == "decide_duplicate" {
        return decide(db, run, v).await;
    }
    let api = Admin::new(
        &env::var("CHRONOPIN_JOBS_ORIGIN")
            .map_err(|_| "Set CHRONOPIN_JOBS_ORIGIN to the API serving this job database")?,
        None,
    )?;
    if tool == "stock_outlook_evidence" {
        return api.call("GET", "/api/admin/stock-outlook", None).await;
    }
    if tool == "scrape_url" {
        curator(v)?;
        let mut draft = api
            .call(
                "POST",
                "/api/scrape",
                Some(&json!({"url":string(v,"url")?,"note":v["note"]})),
            )
            .await?;
        if let Some(tasks) = draft["tasks"].as_array_mut() {
            for task in tasks {
                if let Some(map) = task.as_object_mut() {
                    map.remove("prompt");
                    map.remove("text");
                }
            }
        }
        return Ok(draft);
    }
    let tx = db.transaction().await?;
    budget(&tx, run, tool).await?;
    let (out, pin, detail) = match tool {
        "create_pin" => {
            let why = string(v, "why")?;
            let mut body = create(v)?;
            let handle = curator(v)?;
            let db_handle:String=tx.query_opt(r#"SELECT "userName"::text FROM "User" WHERE lower(ltrim("userName"::text,'@'))=$1 AND "utcDeletedDateTime" IS NULL ORDER BY ("userName"::text LIKE '@%') DESC LIMIT 1"#,&[&handle]).await?.ok_or("Unknown curator in this database")?.get(0);
            body["pins"][0]["userName"] = json!(db_handle);
            let response = api.call("POST", "/api/admin/pins", Some(&body)).await?;
            let saved = &response["results"][0];
            let pin = pin_id(&json!({"pinId":saved["id"]}))
                .map_err(|_| format!("Create failed: {}", saved["error"]))?;
            let source = string(&v["pin"], "sourceUrl")?;
            tx.query_opt(r#"SELECT id FROM "Pin" WHERE id=$1 AND "sourceUrl"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&pin,&source]).await?.ok_or("Job database and pin API differ")?;
            (saved.clone(), Some(pin), why)
        }
        "update_pin" => {
            let reason = string(v, "reason")?;
            let pin = pin_id(v)?;
            let path = format!("/api/pins/{pin}");
            let old = api.call("GET", &path, None).await?;
            let local=tx.query_opt(r#"SELECT "userId","sourceUrl",title FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&pin]).await?.ok_or("Missing pin")?;
            if old["id"] != pin
                || old["sourceUrl"] != json!(local.get::<_, Option<String>>(1))
                || old["title"] != local.get::<_, &str>(2)
            {
                return Err("Pin changed or job database and API differ".into());
            }
            let owner = local.get::<_, i32>(0);
            let changes = patch(&old, &v["patch"])?;
            let saved = api.call("PUT", &path, Some(&changes)).await?;
            if saved["id"] != pin {
                return Err("Pin save failed".into());
            }
            tx.query_opt(
                r#"SELECT id FROM "Pin" WHERE id=$1 AND "userId"=$2"#,
                &[&pin, &owner],
            )
            .await?
            .ok_or("Owner changed unexpectedly")?;
            (saved, Some(pin), reason)
        }
        "ticker_alerts_update" => (
            api.call("POST", "/api/admin/ticker-alerts", Some(&json!({})))
                .await?,
            None,
            "Ticker alerts checked",
        ),
        "save_stock_outlook" | "save_stock_week_forecast" => {
            let (path, key, max) = if tool == "save_stock_outlook" {
                ("/api/admin/stock-outlook", "picks", 2)
            } else {
                ("/api/admin/stock-week-forecast", "forecasts", 60)
            };
            let list = v[key]
                .as_array()
                .filter(|l| !l.is_empty() && l.len() <= max)
                .ok_or("Invalid number of forecasts")?;
            (
                api.call("POST", path, Some(&json!({(key):list}))).await?,
                None,
                key,
            )
        }
        _ => return Err("Invalid API tool".into()),
    };
    log(&tx, run, tool, pin, detail).await?;
    tx.commit().await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn save_helpers_preserve_unrelated_data() {
        let pin = json!({"media":[{"id":1},{"id":2}],"references":[{"url":"a","title":"keep"}]});
        let merged=patch(&pin,&json!({"addMedia":[{"id":4}],"removeMediumIds":[2],"addReferences":[{"url":"a"},{"url":"b"},{"url":"b"}]})).unwrap();
        assert_eq!(
            merged,
            json!({"media":[{"id":1},{"id":4}],"references":[{"url":"a","title":"keep"},{"url":"b"}]})
        );
        assert_eq!(
            patch(&pin, &json!({"title":"hello"})).unwrap(),
            json!({"title":"hello"})
        );
        assert!(patch(&pin, &json!({"userId":1})).is_err());
    }
    #[test]
    fn no_curator_override() {
        let mut input = json!({"curator":"@TechDesk","pin":{"userId":1,"title":"x","sourceUrl":"https://example.org","utcStartDateTime":"2030-01-01"}});
        let value = create(&input).unwrap();
        assert!(value["pins"][0].get("userId").is_none());
        assert_eq!(value["pins"][0]["userName"], "techdesk");
        input["curator"] = json!("admin");
        assert!(create(&input).is_err());
    }
    #[test]
    fn summary_limits() {
        let pin = json!({"sourceUrl":"https://kalshi.com/foo"});
        assert!(patch(&pin, &json!({"longFormSummary":"x".repeat(460)})).is_err());
        assert!(patch(&pin,&json!({"longFormSummary":format!("<table><tr><td>{}</td></tr></table>","x".repeat(460))})).is_ok());
    }
}
