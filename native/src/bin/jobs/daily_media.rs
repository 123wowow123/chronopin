//! Local scheduled media tasks. Operators supply storage and any replay files
//! through the job environment. Tool arguments cannot choose filesystem paths.
use super::*;
use crate::{entertainment, imports, media, sources};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use tokio_postgres::Transaction;

fn photo(v: &Value, prefix: &str) -> Result<Value> {
    let text = |k: &str, n: usize| {
        v[k].as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= n)
            .ok_or_else(|| format!("Missing or invalid {k}"))
    };
    let kind = v["kind"].as_str().unwrap_or("person");
    if !matches!(kind, "person" | "cover" | "logo") {
        return Err("Invalid photo kind".into());
    }
    let mut row = json!({"label":text("label",200)?,"person":text("person",200)?,"kind":kind,"authorName":text("authorName",300)?,"authorUrl":text("authorUrl",2000)?});
    media::activity_photos::https(row["authorUrl"].as_str().unwrap())?;
    if v["imageSource"].is_string() {
        let source = text("imageSource", 2000)?;
        media::activity_photos::https(source)?;
        row["imageSource"] = source.into();
    } else {
        let url = text("imageUrl", 2000)?;
        let file = url
            .strip_prefix(prefix)
            .ok_or("Expected a stored outcome image")?;
        if file.is_empty()
            || file.contains("..")
            || !file
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err("Invalid stored image name".into());
        }
        row["imageUrl"] = url.into();
    }
    Ok(row)
}
async fn store_image(pin: i32, row: &mut Value, prefix: &str) -> Result<()> {
    let Some(url) = row["imageSource"].as_str() else {
        return Ok(());
    };
    const MAX: usize = 12_000_000;
    let data = if let Some(dir) = env::var_os("CHRONOPIN_OUTCOME_FIXTURES") {
        let path = PathBuf::from(dir).join(hex::encode(Sha256::digest(url.as_bytes())));
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() > MAX as u64 {
            return Err("Invalid image fixture".into());
        }
        fs::read(path)?
    } else {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Offline image unavailable".into());
        }
        media::activity_photos::download(media::activity_photos::https(url)?, MAX)
            .await?
            .1
    };
    let data = imports::photos::normalize(data, row["kind"].as_str().unwrap(), false)?;
    let name = format!("{pin}-{}.jpg", hex::encode(Sha256::digest(&data)));
    let mut opts = crate::Flags::new();
    if let Ok(path) = env::var("CHRONOPIN_THUMB_DIR") {
        opts.insert("dir".into(), path);
    }
    let store = media::store(&opts, false)?;
    let key = format!("outcome-photos/{name}");
    if !store.save(&key, data.clone(), "image/jpeg", false).await?
        && store.read(&key).await? != data
    {
        return Err("Stored photo did not match".into());
    }
    row["imageUrl"] = format!("{prefix}{name}").into();
    Ok(())
}
async fn action(
    tx: &Transaction<'_>,
    id: i32,
    tool: &str,
    pin: Option<i32>,
    detail: String,
) -> Result<()> {
    let mut event = json!({"tool":tool,"detail":detail,"at":chrono::Utc::now().to_rfc3339()});
    if let Some(n) = pin {
        event["pinId"] = n.into();
    }
    if tx
        .execute(
            r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,
            &[&id, &json!([event])],
        )
        .await?
        != 1
    {
        return Err("Job already closed".into());
    }
    Ok(())
}
async fn photos(db: &mut Client, id: i32, tool: &str, v: &Value) -> Result<Value> {
    let pin = v["pinId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or("Expected pinId")?;
    let prefix = format!(
        "{}/outcome-photos/",
        env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
            .unwrap_or_else(|_| "https://img.chronopin.com/thumb".into())
            .trim_end_matches('/')
    );
    let base = media::activity_photos::https(&prefix)?;
    if base.query().is_some() || base.fragment().is_some() || prefix.len() > 1900 {
        return Err("Invalid storage URL".into());
    }
    let mut rows = v["photos"]
        .as_array()
        .filter(|r| (1..=30).contains(&r.len()))
        .ok_or("Expected 1 to 30 photos")?
        .iter()
        .map(|v| photo(v, &prefix))
        .collect::<Result<Vec<_>>>()?;
    let mut labels = BTreeSet::new();
    if !rows
        .iter()
        .all(|r| labels.insert(r["label"].as_str().unwrap().to_lowercase()))
    {
        return Err("Duplicate outcome label".into());
    }
    const PIN: &str = r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#;
    db.query_one(PIN, &[&pin]).await?;
    let mut ready = vec![];
    let mut failed = vec![];
    for r in &mut rows {
        match store_image(pin, r, &prefix).await {
            Ok(()) => ready.push(r),
            Err(e) => failed.push(json!({"label":r["label"],"reason":e.to_string()})),
        }
    }
    if ready.is_empty() {
        return Err(format!("No photos saved: {}", json!(failed)).into());
    }
    let tx = db.transaction().await?;
    tx.query_one(&format!("{PIN} FOR UPDATE"), &[&pin]).await?;
    for r in &ready {
        imports::photos::save_outcome(&tx, pin, r).await?;
    }
    action(
        &tx,
        id,
        tool,
        Some(pin),
        format!("{} picture(s), {} failed", ready.len(), failed.len()),
    )
    .await?;
    tx.commit().await?;
    Ok(json!({"pinId":pin,"photos":ready.len(),"production":false,"failed":failed}))
}
async fn sample(db: &Client, app: &Value, cache: &Value) -> Result<()> {
    let aid = app["appId"].as_i64().ok_or("Expected appId")? as i32;
    let record = &cache[aid.to_string()];
    if app["kind"] == "game" && record["comingSoon"] != false {
        return Ok(());
    }
    let players = if let Some(n) = record["players"].as_i64() {
        n
    } else if env::var_os("CHRONOPIN_STEAM_CACHE").is_some()
        || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1")
    {
        return Ok(());
    } else {
        let url = media::activity_photos::https(&format!(
            "https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={aid}"
        ))?;
        let (_, bytes) = media::activity_photos::download(url, 128 * 1024).await?;
        let v: Value = serde_json::from_slice(&bytes)?;
        if v["response"]["result"] != 1 {
            return Ok(());
        }
        v["response"]["player_count"]
            .as_i64()
            .ok_or("Missing player count")?
    };
    let n = i32::try_from(players)?;
    db.execute(r#"INSERT INTO "SteamPlayerDay" AS d ("appId",day,peak,total,samples,"lastSampledAt") VALUES ($1,(now() AT TIME ZONE 'UTC')::date,$2::integer,$2::integer,1,now())
 ON CONFLICT ("appId",day) DO UPDATE SET peak=greatest(d.peak,excluded.peak),total=d.total+excluded.total,samples=d.samples+1,"lastSampledAt"=excluded."lastSampledAt" WHERE d."lastSampledAt"<=now()-interval '55 minutes'"#,&[&aid,&n]).await?;
    Ok(())
}
async fn steam(db: &mut Client, days: i32) -> Result<Value> {
    let mut cache: Value = if let Some(path) = env::var_os("CHRONOPIN_STEAM_CACHE") {
        serde_json::from_reader(fs::File::open(path)?)?
    } else {
        json!({})
    };
    if !cache.is_object() {
        return Err("Expected Steam details by app ID".into());
    }
    let mut plan = entertainment::plan(
        db,
        "players:backfill",
        &mut cache,
        &[],
        i64::MAX,
        Some(days),
        false,
        0,
    )
    .await?;
    let mut attached = vec![];
    let mut failed = plan["failed"]
        .take()
        .as_array()
        .cloned()
        .unwrap_or_default();
    for pin in plan["pins"].as_array().unwrap() {
        match entertainment::apply_players(db, &json!({"pins":[pin]})).await {
            Ok(1) => {
                attached.push(pin);
                for app in pin["apps"].as_array().unwrap() {
                    if let Err(e) = sample(db, app, &cache).await {
                        failed.push(json!(format!("{}: {e}", pin["pinId"])))
                    }
                }
            }
            Ok(_) => {}
            Err(e) => failed.push(json!(format!("{}: {e}", pin["pinId"]))),
        }
    }
    Ok(
        json!({"local":{"checked":plan["checked"],"attached":attached,"review":plan["review"],"failed":failed},"production":null}),
    )
}
pub(super) async fn call(
    db: &mut Client,
    _root: &Path,
    id: i32,
    tool: &str,
    v: &Value,
) -> Result<Value> {
    let (result, detail) = match tool {
        "product_lifecycle_sync" => {
            let tx = db.transaction().await?;
            let x = imports::lifecycle(&tx).await?;
            action(
                &tx,
                id,
                tool,
                None,
                format!(
                    "local {} tagged / {} untagged of {}",
                    x["tagged"], x["untagged"], x["goods"]
                ),
            )
            .await?;
            tx.commit().await?;
            return Ok(json!({"local":x,"production":null}));
        }
        "steam_players_sync" => {
            let result = steam(db, v["days"].as_i64().unwrap_or(14).clamp(1, 365) as i32).await?;
            let detail = format!(
                "local {} attached of {}",
                result["local"]["attached"].as_array().unwrap().len(),
                result["local"]["checked"]
            );
            (result, detail)
        }
        "outcome_photo_status" => {
            let mut flags = crate::Flags::from([
                (
                    "limit".into(),
                    v["limit"].as_i64().unwrap_or(5).clamp(1, 10).to_string(),
                ),
                (
                    "kind".into(),
                    v["kind"].as_str().unwrap_or("person").to_string(),
                ),
            ]);
            let skip = v["skip"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .filter(|n| *n > 0 && *n <= i32::MAX as i64)
                .map(|n| n.to_string())
                .collect::<Vec<_>>();
            if !skip.is_empty() {
                flags.insert("skip".into(), skip.join(","));
            }
            for (var, k) in [
                ("CHRONOPIN_MARKET_ODDS", "odds"),
                ("CHRONOPIN_WIKIPEDIA_CACHE", "wiki"),
            ] {
                if let Ok(path) = env::var(var) {
                    flags.insert(k.into(), path);
                }
            }
            let result = sources::photo_gaps::scan(db, &flags).await?;
            let detail = format!(
                "{} gaps, {} remaining",
                result["gaps"].as_array().unwrap().len(),
                result["remaining"]
            );
            (result, detail)
        }
        "save_outcome_photos" => return photos(db, id, tool, v).await,
        _ => return Err("Unexpected media task".into()),
    };
    let tx = db.transaction().await?;
    action(&tx, id, tool, None, detail).await?;
    tx.commit().await?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_credit_and_host() {
        let prefix = "https://images.example.org/outcome-photos/";
        let mut v = json!({"label":"A","person":"Name","authorName":"Credit","authorUrl":"https://example.org/news","imageSource":"https://upload.wikimedia.org/image.jpg"});
        assert!(photo(&v, prefix).is_ok());
        v["imageSource"] = "https://127.0.0.1/x".into();
        assert!(photo(&v, prefix).is_err());
        v["imageSource"] = Value::Null;
        v["imageUrl"] = format!("{prefix}../other").into();
        assert!(photo(&v, prefix).is_err());
        v["imageUrl"] = format!("{prefix}already.jpg").into();
        assert!(photo(&v, prefix).is_ok());
        v["authorName"] = Value::Null;
        assert!(photo(&v, prefix).is_err());
    }
}
