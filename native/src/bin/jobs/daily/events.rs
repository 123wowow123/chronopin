use super::*;
use crate::calendar::events as calendar;
use std::sync::{LazyLock, Mutex};
type Evidence = BTreeMap<(i32, i32), Value>;
static PAGES: LazyLock<Mutex<Evidence>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
pub(super) async fn call(db: &mut Client, run: i32, tool: &str, v: &Value) -> Result<Value> {
    if tool == "pending_event_info" {
        let batch = calendar::pending(db, bounded(v, "limit", 2, 1, 4) as usize).await?;
        let mut pages = PAGES.lock().map_err(|_| "Page store unavailable")?;
        for task in batch["pins"].as_array().ok_or("Missing batch")? {
            if pages.len() >= 100 {
                pages.pop_first();
            }
            pages.insert((run, pin_id(task)?), task.clone());
        }
        return Ok(batch);
    }
    let tasks = v["readings"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or("Expected readings")?;
    let mut results = vec![];
    for answer in tasks {
        let id = pin_id(answer)?;
        let task = PAGES
            .lock()
            .map_err(|_| "Page store unavailable")?
            .get(&(run, id))
            .cloned();
        let Some(task) = task else {
            results.push(
                json!({"pinId":id,"stored":"not handed out by pending_event_info in this run"}),
            );
            continue;
        };
        let info = match calendar::reading(&task, answer) {
            Ok(info) => info,
            Err(e) => {
                results.push(json!({"pinId":id,"stored":format!("rejected: {e}")}));
                continue;
            }
        };
        let tx = db.transaction().await?;
        budget(&tx, run, tool).await?;
        let changed = calendar::persist(&tx, id, &info).await?;
        if changed {
            log(&tx, run, tool, Some(id), "Reviewed supplied event pages").await?;
        }
        tx.commit().await?;
        PAGES
            .lock()
            .map_err(|_| "Page store unavailable")?
            .remove(&(run, id));
        results.push(
            json!({"pinId":id,"stored":if changed{"saved"}else{"kept manual edit or unavailable"}}),
        );
    }
    Ok(json!({"results":results}))
}
pub(super) async fn storms(db: &mut Client, run: i32, v: &Value) -> Result<Value> {
    let mut f = Flags::new();
    f.insert("days".into(), bounded(v, "days", 30, 1, 60).to_string());
    if let Ok(dir) = env::var("CHRONOPIN_STORM_DIR") {
        f.insert("fixtures".into(), dir);
    }
    let dry = v["dry"] == true;
    let api = if dry {
        None
    } else {
        Some(crate::remote_admin::Admin::new(
            &env::var("CHRONOPIN_JOBS_ORIGIN")?,
            None,
        )?)
    };
    let mut created = vec![];
    let mut updated = vec![];
    let mut due = vec![];
    let mut skipped = 0;
    for (mut body, _) in crate::geodata::events::proposals(&f, "events:storms").await? {
        let url = string(&body, "sourceUrl")?;
        let existing=db.query(r#"SELECT p.id,to_jsonb(f) FROM "Pin" p LEFT JOIN "PinFlightPath" f ON f."pinId"=p.id WHERE p."sourceUrl"=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&url]).await?;
        if existing.len() > 1 {
            skipped += 1;
            continue;
        }
        let old = existing.first();
        let points = body["flightPath"]["points"].as_array().map_or(0, Vec::len);
        let ended = !body["utcEndDateTime"].is_null();
        if let Some(row) = old {
            let path = row.get::<_, Option<Value>>(1).unwrap_or_default();
            if path["points"] == body["flightPath"]["points"]
                || path["points"].as_array().is_some_and(|p| p.len() > points)
            {
                skipped += 1;
                continue;
            }
        }
        let mut id = old.map(|r| r.get::<_, i32>(0));
        let title = body["title"].clone();
        if let Some(admin) = &api {
            let tx = db.transaction().await?;
            budget(&tx, run, "storm_tracks").await?;
            let saved = if let Some(n) = id {
                let path = format!("/api/pins/{n}");
                let current = admin.call("GET", &path, None).await?;
                if current["sourceUrl"] != url {
                    return Err("Storm API and job DB differ".into());
                }
                admin.call("PUT",&path,Some(&json!({"flightPath":body["flightPath"],"utcEndDateTime":body["utcEndDateTime"],"description":body["description"],"title":title}))).await?
            } else {
                if let Ok(name) = env::var("CHRONOPIN_STORM_CURATOR") {
                    body["userName"] = json!(name.trim_start_matches('@'));
                    admin
                        .call("POST", "/api/admin/pins", Some(&json!({"pins":[body]})))
                        .await?["results"][0]
                        .clone()
                } else {
                    admin.call("POST", "/api/pins", Some(&body)).await?
                }
            };
            let n = pin_id(&json!({"pinId":saved["id"]}))?;
            log(
                &tx,
                run,
                "storm_tracks",
                Some(n),
                &format!("{points} track points"),
            )
            .await?;
            tx.commit().await?;
            due.push(n);
            id = Some(n);
        }
        let item = json!({"id":id,"title":title,"points":points,"ended":ended});
        if old.is_some() {
            updated.push(item);
        } else {
            created.push(item);
        }
    }
    Ok(
        json!({"created":created,"updated":updated,"translationsDue":due,"skipped":skipped,"dry":dry}),
    )
}
