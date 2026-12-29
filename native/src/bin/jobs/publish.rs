use super::*;
use crate::remote_admin::Admin;
use std::collections::BTreeSet;
use std::os::unix::fs::OpenOptionsExt;
struct Remote {
    api: Option<Admin>,
    cache: Value,
    ids: BTreeMap<String, Option<i32>>,
}
impl Remote {
    async fn pin(&mut self, url: &str) -> Result<Option<i32>> {
        if url.is_empty() {
            return Ok(None);
        }
        if let Some(id) = self.ids.get(url) {
            return Ok(*id);
        }
        let candidates = if let Some(api) = &self.api {
            let source =
                percent_encoding::utf8_percent_encode(url, percent_encoding::NON_ALPHANUMERIC);
            let reply = api
                .call(
                    "GET",
                    &format!(
                        "/api/admin/db/Pin?sourceUrl={source}&utcDeletedDateTime.null=true&limit=5"
                    ),
                    None,
                )
                .await?;
            reply["rows"].clone()
        } else {
            self.cache["pins"][url].clone()
        };
        let id = match candidates.as_array().map(Vec::as_slice) {
            Some([one]) => one["id"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&n| n > 0),
            _ => None,
        };
        self.ids.insert(url.to_owned(), id);
        Ok(id)
    }
    async fn row(&self, table: &str, id: i32) -> Result<Value> {
        let mut row = if let Some(api) = &self.api {
            let v = api
                .call(
                    "GET",
                    &format!("/api/admin/db/{table}?pinId={id}&limit=1"),
                    None,
                )
                .await?;
            v["rows"][0].clone()
        } else {
            self.cache[table][id.to_string()].clone()
        };
        if let Some(raw) = row["reviews"].as_str() {
            row["reviews"] = serde_json::from_str(raw)?;
        }
        Ok(row)
    }
}
fn merge_critic(remote: &Value, local: &Value) -> Option<Value> {
    if remote["source"] == "hand" {
        return None;
    }
    let mut have = remote["reviews"].as_array().cloned().unwrap_or_default();
    let mut known: BTreeSet<String> = have
        .iter()
        .filter_map(|v| v["url"].as_str().map(String::from))
        .collect();
    for r in local["reviews"].as_array()? {
        if let Some(u) = r["url"].as_str()
            && known.insert(u.to_owned())
        {
            have.push(r.clone());
        }
    }
    Some(json!({"reviews":have,"basis":local["basis"],"source":"session"}))
}
fn merge_scores(remote: &Value, local: &Value) -> Option<Value> {
    let mut out = remote["reviews"].clone();
    let mut changed = false;
    for r in out.as_array_mut()? {
        if r["sentiment"].is_null()
            && let Some(score) = local["reviews"].as_array()?.iter().find(|v| {
                r["url"].is_string() && v["url"] == r["url"] && v["sentiment"].is_number()
            })
        {
            r["sentiment"] = score["sentiment"].clone();
            changed = true;
        }
    }
    changed.then(|| json!({"reviews":out}))
}
fn job(method: &str, path: &str, body: Value) -> Value {
    json!({"method":method,"path":path,"body":body})
}
async fn review_plan(
    db: &Client,
    api: &mut Remote,
    cmd: &str,
    plan: &mut Vec<Value>,
) -> Result<usize> {
    let mut skipped = 0;
    let tables = match cmd {
        "hotels:rubric:prod" => vec!["PinHotel"],
        "reviews:critic:prod" => vec!["PinCriticReview"],
        _ => sentiment::TABLES.to_vec(),
    };
    for table in tables {
        let q = format!(
            r#"SELECT p."sourceUrl",to_jsonb(t)-'pinId'-'checkedAt' FROM "{table}" t JOIN "Pin" p ON p.id=t."pinId" WHERE p."utcDeletedDateTime" IS NULL ORDER BY p.id"#
        );
        for r in db.query(&q, &[]).await? {
            let data: Value = r.get(1);
            if cmd == "reviews:sentiment:prod"
                && !data["reviews"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|v| v["sentiment"].is_number()))
            {
                continue;
            }
            let url = r.get::<_, Option<&str>>(0).unwrap_or_default();
            let Some(id) = api.pin(url).await? else {
                skipped += 1;
                continue;
            };
            if cmd == "hotels:rubric:prod" {
                plan.push(job("PUT", &format!("/api/pins/{id}/hotel"), data));
                continue;
            }
            let remote = api.row(table, id).await?;
            if cmd == "reviews:critic:prod" {
                if let Some(mut body) = merge_critic(&remote, &data) {
                    body["pinId"] = json!(id);
                    plan.push(job("POST", "/api/admin/db/PinCriticReview?upsert=1", body))
                } else {
                    skipped += 1
                }
            } else if let Some(body) = merge_scores(&remote, &data) {
                plan.push(job(
                    "PATCH",
                    &format!("/api/admin/db/{table}?pinId={id}"),
                    body,
                ))
            } else if remote.is_null() {
                skipped += 1
            }
        }
    }
    Ok(skipped)
}
async fn competitors(db: &Client, api: &mut Remote, plan: &mut Vec<Value>) -> Result<usize> {
    let mut skipped = 0;
    for r in db.query(r#"SELECT p."sourceUrl",jsonb_agg(jsonb_build_object('rank',c.rank,'name',c.name,'maker',c.maker,'summary',c.summary,'sourceUrl',c."sourceUrl",'rivalSource',r."sourceUrl") ORDER BY c.rank)
FROM "PinCompetitor" c JOIN "Pin" p ON p.id=c."pinId" AND p."utcDeletedDateTime" IS NULL LEFT JOIN "Pin" r ON r.id=c."competitorPinId" AND r."utcDeletedDateTime" IS NULL GROUP BY p.id ORDER BY p.id"#,&[]).await?{
let Some(id)=api.pin(r.get::<_,Option<&str>>(0).unwrap_or_default()).await?else{skipped+=1;continue};
let mut body:Value=r.get(1);
for entry in body.as_array_mut().ok_or("Missing competitor list")?{
let link=entry.as_object_mut().unwrap().remove("rivalSource").unwrap_or_default();
entry["competitorPinId"]=json!(api.pin(link.as_str().unwrap_or_default()).await?);
}
plan.push(job("PUT",&format!("/api/pins/{id}/competitors"),body))
}
    Ok(skipped)
}
async fn dining(
    db: &Client,
    api: &mut Remote,
    plan: &mut Vec<Value>,
    file: PathBuf,
) -> Result<usize> {
    let mut skipped = 0;
    let entries: Vec<Value> = serde_json::from_reader(fs::File::open(file)?)?;
    for item in entries {
        let local_id = item["pinId"].as_i64().and_then(|n| i32::try_from(n).ok());
        let local_url = item["pinSourceUrl"].as_str();
        let rows=db.query(r#"SELECT "sourceUrl" FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND (CASE WHEN $2::text IS NULL THEN id=$1 ELSE "sourceUrl"=$2 END) LIMIT 2"#,&[&local_id,&local_url]).await?;
        let [local] = rows.as_slice() else {
            skipped += 1;
            continue;
        };
        let Some(id) = api
            .pin(local.get::<_, Option<&str>>(0).unwrap_or_default())
            .await?
        else {
            skipped += 1;
            continue;
        };
        plan.push(job(
            "PUT",
            &format!("/api/pins/{id}/dining"),
            rubrics::body("dining", &item, None)?,
        ));
        if let Some(sources) = item["sources"].as_array().filter(|items| !items.is_empty()) {
            let refs=sources.iter().map(|s|json!({"url":s["url"],"title":s["title"],"reasoning":s["reasoning"],"confidence":90})).collect::<Vec<_>>();
            plan.push(job(
                "POST",
                &format!("/api/pins/{id}/references"),
                json!({"references":refs}),
            ));
            let wikis = sources
                .iter()
                .filter(|s| s["wiki"].is_object())
                .map(|s| {
                    let mut v = s.clone();
                    v["generatedBy"] = json!("process:dining-rubric");
                    v
                })
                .collect::<Vec<_>>();
            if !wikis.is_empty() {
                plan.push(job(
                    "POST",
                    "/api/admin/source-wikis",
                    json!({"wikis":wikis}),
                ))
            }
        }
    }
    Ok(skipped)
}
fn industry_plan(dir: &Path, ornn_only: bool) -> Result<Vec<Value>> {
    let records: Vec<Value> = serde_json::from_reader(fs::File::open(dir.join("forecasts.json"))?)?;
    let mut jobs = vec![];
    for mut row in records {
        if ornn_only && row["slug"] != "ornn-gpu-rental-price" {
            continue;
        }
        for (name, value) in [
            ("prefix", json!("")),
            ("suffix", json!("")),
            ("earlier", json!([])),
            ("live", json!([])),
        ] {
            if row[name].is_null() {
                row[name] = value
            }
        }
        industry::validate_forecast(&row)?;
        jobs.push(job("PUT", "/api/admin/industry-forecasts", row))
    }
    if ornn_only {
        if jobs.len() != 1 {
            return Err("Expected one Ornn forecast".into());
        }
        return Ok(jobs);
    }
    let file = dir.join("btos.json");
    if file.exists() {
        let data: Vec<Value> = serde_json::from_reader(fs::File::open(file)?)?;
        if !data.is_empty() {
            jobs.push(job(
                "PUT",
                "/api/admin/industry-forecasts",
                json!({"slug":"us-ai-adoption","snapshot":data}),
            ))
        }
    }
    Ok(jobs)
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["dry", "dry-run", "apply"],
        if cmd == "markets:mirror-photos" {
            &[
                "input",
                "ids",
                "public-url",
                "cache",
                "out",
                "token-file",
                "base",
                "dir",
            ]
        } else {
            &["file", "cache", "out", "token-file", "base", "dir"]
        },
    )?;
    let apply = f.contains_key("apply") && !f.contains_key("dry") && !f.contains_key("dry-run");
    if apply && f.contains_key("cache") {
        return Err("Cannot publish using cached remote identifiers".into());
    }
    let industry = matches!(cmd, "industry:forecasts:prod" | "industry:ornn-row");
    let api = if !f.contains_key("cache") && (apply || !industry) {
        let token = f.get("token-file").map(fs::read_to_string).transpose()?;
        let base = f
            .get("base")
            .cloned()
            .or_else(|| env::var("JOBS_PROD_BASE").ok())
            .ok_or("Specify --base or JOBS_PROD_BASE")?;
        Some(Admin::new(&base, token)?)
    } else {
        None
    };
    let cache = f
        .get("cache")
        .map(|s| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(s)?)?) })
        .transpose()?
        .unwrap_or_default();
    let mut remote = Remote {
        api,
        cache,
        ids: BTreeMap::new(),
    };
    let mut plan = vec![];
    let skipped = match cmd {
        "markets:mirror-photos" => mirror(db, &mut remote, &mut plan, &f, apply).await?,
        "industry:forecasts:prod" | "industry:ornn-row" => {
            plan = industry_plan(
                &f.get("dir")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| root.join("scripts/industry")),
                cmd == "industry:ornn-row",
            )?;
            0
        }
        "products:competitors:prod" => competitors(db, &mut remote, &mut plan).await?,
        "restaurants:dining:prod" => {
            dining(
                db,
                &mut remote,
                &mut plan,
                f.get("file")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| root.join("scripts/restaurants/diningRubric.json")),
            )
            .await?
        }
        _ => review_plan(db, &mut remote, cmd, &mut plan).await?,
    };
    if let Some(path) = f.get("out") {
        let file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        serde_json::to_writer_pretty(file, &plan)?;
    }
    if apply {
        let api = remote.api.ok_or("Missing API connection")?;
        for item in &plan {
            let result = api
                .call(
                    item["method"].as_str().unwrap(),
                    item["path"].as_str().unwrap(),
                    Some(&item["body"]),
                )
                .await?;
            if result["results"]
                .as_array()
                .is_some_and(|a| a.iter().any(|r| r["status"] == "error"))
            {
                return Err("One or more source pages failed".into());
            }
        }
    }
    println!(
        "{} requests {}, {skipped} missing, ambiguous or protected",
        plan.len(),
        if apply { "sent" } else { "planned" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_reviews() {
        let remote = json!({"reviews":[{"url":"a","sentiment":-0.3},{"url":"b"}]});
        let local = json!({"reviews":[{"url":"a","sentiment":0.3},{"url":"b","sentiment":0.4},{"url":"c","sentiment":0.8}]});
        let body = merge_scores(&remote, &local).unwrap();
        assert_eq!(
            body["reviews"],
            json!([{"url":"a","sentiment":-0.3},{"url":"b","sentiment":0.4}])
        );
        let saved = merge_critic(&remote, &local).unwrap();
        assert_eq!(saved["reviews"].as_array().unwrap().len(), 3);
        assert!(merge_critic(&json!({"source":"hand"}), &local).is_none());
    }
}

fn mirror_key(image: &str) -> Result<String> {
    let (_, file) = image
        .rsplit_once("/outcome-photos/")
        .ok_or("Not a stored outcome photo")?;
    if file.is_empty()
        || file.contains("..")
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err("Invalid photo name".into());
    }
    Ok(format!("outcome-photos/{file}"))
}
async fn mirror(
    db: &Client,
    remote: &mut Remote,
    plan: &mut Vec<Value>,
    f: &Flags,
    apply: bool,
) -> Result<usize> {
    let input = f
        .get("input")
        .ok_or("Use --input with a local thumbnail directory")?;
    let source = media::store(&Flags::from([("dir".into(), input.clone())]), false)?;
    let prefix = f
        .get("public-url")
        .ok_or("Use --public-url for target thumb storage")?
        .trim_end_matches('/');
    let base = media::activity_photos::https(prefix)?;
    if base.query().is_some() || base.fragment().is_some() {
        return Err("Invalid public URL".into());
    }
    let ids = f
        .get("ids")
        .ok_or("Use --ids")?
        .split(',')
        .map(|s| s.trim().parse::<i32>())
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let mut keys = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for id in ids {
        let url: String = db
            .query_one(
                r#"SELECT "sourceUrl" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
                &[&id],
            )
            .await?
            .try_get(0)?;
        let target = remote
            .pin(&url)
            .await?
            .ok_or("Missing or ambiguous target")?;
        if !targets.insert(target) {
            return Err("Duplicate remote pin".into());
        }
        let mut photos = vec![];
        for row in db.query(r#"SELECT jsonb_build_object('label',label,'person',person,'kind',kind,'imageUrl',"imageUrl",'authorName',"authorName",'authorUrl',"authorUrl") FROM "PinOutcomePhoto" WHERE "pinId"=$1 ORDER BY label"#,&[&id]).await?{
 let mut item:Value=row.try_get(0)?;
 let key=mirror_key(item["imageUrl"].as_str().ok_or("Missing photo URL")?)?;
 item["imageUrl"]=json!(format!("{prefix}/{key}"));
 keys.insert(key);photos.push(item);
 }
        if photos.is_empty() {
            return Err("No outcome photos".into());
        }
        for rows in photos.chunks(30) {
            plan.push(job(
                "PUT",
                &format!("/api/pins/{target}/outcome-photos"),
                json!({"photos":rows}),
            ));
        }
    }
    let storage = apply.then(|| media::store(f, false)).transpose()?;
    for key in keys {
        let bytes = source.read(&key).await?;
        if image::guess_format(&bytes)? != image::ImageFormat::Jpeg {
            return Err("Expected JPEG thumbnail".into());
        }
        media::decode(bytes.clone())?;
        if let Some(store) = &storage {
            store.save(&key, bytes.clone(), "image/jpeg", false).await?;
            if store.read(&key).await? != bytes {
                return Err(format!("Target mismatch for {key}").into());
            }
        }
    }
    Ok(0)
}
#[test]
fn safe_mirror_keys() {
    assert!(mirror_key("https://example.org/thumb/outcome-photos/1-a.jpg").is_ok());
    for raw in ["../abc", "a/b", "evil%2fpath", "..", ""] {
        assert!(mirror_key(&format!("https://example.org/outcome-photos/{raw}")).is_err());
    }
}
