use super::*;
use admin::{attach, encode, get, id, table};
use remote_admin::Admin;
use std::{collections::BTreeSet, time::Duration};
fn valid(item: &Value) -> Result<()> {
    let key = string(item, "key")?;
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err("Invalid travel key".into());
    }
    let pin = &item["pin"];
    if ["id", "userName", "userId", "media"]
        .iter()
        .any(|k| pin.get(k).is_some())
        || !values::http(string(pin, "sourceUrl")?)
    {
        return Err(
            "Travel additions require source URL identity and database-assigned IDs".into(),
        );
    }
    for k in ["title", "address", "utcStartDateTime"] {
        string(pin, k)?;
    }
    chrono::DateTime::parse_from_rfc3339(string(pin, "utcStartDateTime")?)?;
    let spec = *values::SPECS
        .iter()
        .find(|s| s.0 == "hotel")
        .ok_or("No hotel spec")?;
    values::validate(spec, &item["hotel"], &Value::Null)
        .map_err(|e| format!("Invalid resort scores for {key}: {e}"))?;
    if item["factory"]["rubricYear"] != 2026
        || !item["factory"]["milestones"].is_array()
        || rows(&item["shelves"])?.is_empty()
    {
        return Err("Expected a resort project and shelves".into());
    }
    for m in rows(&item["media"])? {
        string(m, "key")?;
        string(m, "credit")?;
        if !values::http(string(m, "sourceUrl")?) || !values::http(string(m, "imageSourceUrl")?) {
            return Err("Bad image source".into());
        }
        if m["blobUrl"].is_string()
            && !(string(m, "sha256")?.len() == 64
                && string(m, "sha256")?.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("Expected image digest".into());
        }
    }
    Ok(())
}
fn merge(existing: &mut Vec<Value>, item: &Value) {
    let mut record = json!({"sourceUrl":item["pin"]["sourceUrl"]});
    for field in [
        "shelves",
        "destination",
        "pricePerNight",
        "topActivities",
        "priceSource",
        "priceBasis",
        "bestTimeToGo",
    ] {
        if let Some(value) = item.get(field) {
            record[field] = value.clone()
        }
    }
    if let Some(old) = existing
        .iter_mut()
        .find(|v| v["sourceUrl"] == record["sourceUrl"])
    {
        *old = record
    } else {
        existing.push(record)
    }
}
fn resume(record: &Value, origin: &str, source: &str, pin: i64) -> Result<()> {
    if record["origin"] != origin || record["sourceUrl"] != source || record["id"] != pin {
        return Err(format!("Existing pin {pin} does not match recorded batch").into());
    }
    Ok(())
}
async fn photo(m: &Value, day: &str, f: &Flags) -> Result<Value> {
    let mut p = json!({"url":m["blobUrl"],"credit":m["credit"],"sourcePage":m["sourceUrl"],"sha256":m["sha256"],"width":m["width"],"height":m["height"]});
    if p["url"].is_null() {
        let bytes = photos::fetch(string(m, "imageSourceUrl")?, f).await?;
        let data = photos::webp(&media::decode(bytes)?, 1600, u32::MAX)?;
        p["sha256"] = json!(photos::hash(&data));
        let result = photos::upload(
            f,
            &format!("travel/{day}/{}", string(m, "key")?),
            data,
            false,
        )
        .await?;
        p["url"] = result["src"].clone();
        p["width"] = result["width"].clone();
        p["height"] = result["height"].clone();
    } else {
        photos::verify(&mut p, f).await?
    }
    Ok(p)
}
fn compare(saved: &Value, expected: &Value, fields: &[&str]) -> Result<()> {
    for k in fields {
        if saved[k] != expected[k]
            && !saved[k]
                .as_f64()
                .zip(expected[k].as_f64())
                .is_some_and(|(a, b)| (a - b).abs() < 1e-8)
        {
            return Err(format!("Readback disagrees on {k}").into());
        }
    }
    Ok(())
}
async fn publish(
    api: &Admin,
    origin: &str,
    item: &Value,
    images: &[Value],
    state: &Path,
) -> Result<i64> {
    let pin = &item["pin"];
    let url = string(pin, "sourceUrl")?;
    let existing = table(api, "Pin", &encode("sourceUrl", url)).await?;
    let pin_id = match existing.as_slice() {
        [] => {
            if state.exists() {
                return Err(
                    "Previously posted pin is missing. Review its identity before proceeding."
                        .into(),
                );
            }
            let status = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(6))
                .build()?
                .get(origin)
                .send()
                .await?
                .status();
            if !status.is_success() {
                return Err("Homepage preflight failed".into());
            }
            let posted = api
                .call(
                    "POST",
                    "/api/admin/pins",
                    Some(&json!({"userName":"@TravelDesk","pins":[pin]})),
                )
                .await?;
            let pin_id = id(&posted["results"][0])?;
            save(state, &json!({"origin":origin,"sourceUrl":url,"id":pin_id}))?;
            tokio::time::sleep(Duration::from_millis(1200)).await;
            pin_id
        }
        [one] if one["utcDeletedDateTime"].is_null() => {
            let pin_id = id(one)?;
            resume(&read(state)?, origin, url, pin_id)?;
            pin_id
        }
        _ => return Err("Ambiguous or archived source URL".into()),
    };
    let base = format!("/api/pins/{pin_id}");
    let stored = get(api, &base).await?;
    compare(
        &stored,
        pin,
        &["sourceUrl", "title", "address", "latitude", "longitude"],
    )?;
    if stored["user"]["userName"] != "@TravelDesk"
        || chrono::DateTime::parse_from_rfc3339(string(&stored, "utcStartDateTime")?)?
            != chrono::DateTime::parse_from_rfc3339(string(pin, "utcStartDateTime")?)?
    {
        return Err("Travel curator or start date differs".into());
    }
    for tag in rows(&pin["tags"])? {
        if !rows(&stored["tags"])?.iter().any(|v| v["name"] == *tag) {
            return Err("Travel tag missing".into());
        }
    }
    for r in rows(&pin["references"])? {
        if !rows(&stored["references"])?
            .iter()
            .any(|v| v["url"] == r["url"])
        {
            return Err("Travel citation missing".into());
        }
    }
    for p in images {
        attach(api, pin_id, p).await?;
    }
    for kind in ["hotel", "factory"] {
        api.call("PUT", &format!("{base}/{kind}"), Some(&item[kind]))
            .await?;
    }
    api.call(
        "POST",
        "/api/admin/pins/expire",
        Some(&json!({"ids":[pin_id]})),
    )
    .await?;
    let hotel = get(api, &format!("{base}/hotel")).await?;
    compare(
        &hotel,
        &item["hotel"],
        &[
            "rooms",
            "service",
            "location",
            "cleanliness",
            "value",
            "acclaim",
            "basis",
            "sourceUrl",
        ],
    )?;
    let reviews = rows(&hotel["reviews"])?;
    if reviews.len() != rows(&item["hotel"]["reviews"])?.len() {
        return Err("Review count differs".into());
    }
    for (a, b) in reviews.iter().zip(rows(&item["hotel"]["reviews"])?) {
        compare(a, b, &["url", "quote", "title", "publishedDate"])?
    }
    compare(
        &get(api, &format!("{base}/factory")).await?,
        &item["factory"],
        &["milestones"],
    )?;
    Ok(pin_id)
}
pub(super) async fn run(root: &Path, f: &Flags) -> Result<()> {
    let apply = f.contains_key("apply");
    if apply
        && (f.contains_key("snapshot")
            || f.contains_key("fixtures")
            || f.contains_key("dir")
            || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1"))
    {
        return Err(
            "Publishing requires live public image readback and explicit API access".into(),
        );
    }
    let path = f
        .get("catalog")
        .or_else(|| f.get("file"))
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/hotels/travel-expansion-2026-11-22.json"));
    let day = regex::Regex::new(r"\d{4}-\d{2}-\d{2}")?
        .find(
            path.file_name()
                .and_then(|s| s.to_str())
                .ok_or("Missing catalog name")?,
        )
        .map(|m| m.as_str())
        .unwrap_or("2026-11-22");
    let batch = read(&path)?;
    let mut sources = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let runtime = root.join("src/server/data/travelResorts.json");
    let mut shelves = if runtime.exists() {
        rows(&read(runtime)?)?.clone()
    } else {
        vec![]
    };
    for item in rows(&batch)? {
        valid(item)?;
        if !sources.insert(string(&item["pin"], "sourceUrl")?) || !keys.insert(string(item, "key")?)
        {
            return Err("Repeated key or source".into());
        }
        merge(&mut shelves, item)
    }
    let origin = remote_admin::origin(
        f.get("base")
            .map(String::as_str)
            .unwrap_or("http://localhost:3000"),
    )?
    .to_string();
    let snapshot = f.get("snapshot").map(read).transpose()?;
    let api = if snapshot.is_none() {
        Some(Admin::new(
            &origin,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    } else {
        None
    };
    let mut plans = vec![];
    let state = if apply {
        let state = PathBuf::from(
            f.get("state")
                .ok_or("Pass --state DIR for resumable travel additions")?,
        );
        if Path::new(f.get("out").ok_or("Pass --out FILE for shelf proposals")?).exists() {
            return Err("Output file exists".into());
        }
        fs::create_dir_all(&state)?;
        Some(state)
    } else {
        None
    };
    for item in rows(&batch)? {
        let source = string(&item["pin"], "sourceUrl")?;
        let key = string(item, "key")?;
        let previous = if let Some(api) = &api {
            table(api, "Pin", &encode("sourceUrl", source)).await?
        } else {
            rows(&snapshot.as_ref().ok_or("Missing snapshot")?["pins"])?
                .iter()
                .filter(|p| p["sourceUrl"] == source)
                .cloned()
                .collect()
        };
        if previous.len() > 1 || previous.iter().any(|p| !p["utcDeletedDateTime"].is_null()) {
            return Err(format!("Ambiguous or archived source for {key}").into());
        }
        if let Some(dir) = &state
            && let Some(p) = previous.first()
        {
            resume(
                &read(dir.join(format!("{key}.json")))?,
                &origin,
                source,
                id(p)?,
            )?
        }
        let mut images = vec![];
        if apply || f.contains_key("fixtures") {
            for m in rows(&item["media"])? {
                images.push(photo(m, day, f).await?);
            }
        }
        plans.push(json!({"key":key,"sourceUrl":source,"existing":previous.first().map(id).transpose()?,"images":images}));
    }
    if let (Some(api), Some(dir)) = (api, state) {
        for (item, plan) in rows(&batch)?.iter().zip(plans.iter_mut()) {
            let path = dir.join(format!("{}.json", string(item, "key")?));
            let id = publish(&api, &origin, item, rows(&plan["images"])?, &path).await?;
            plan["verifiedId"] = json!(id);
        }
    }
    if let Some(path) = f.get("out") {
        save(path, &json!({"plans":plans,"travelResorts":shelves}))?
    } else {
        println!("{}", Value::Array(plans))
    }
    Ok(())
}
#[test]
fn travel_identity_and_catalogs() -> Result<()> {
    let state = json!({"origin":"https://example.org/","sourceUrl":"https://hotel.invalid","id":6});
    resume(&state, "https://example.org/", "https://hotel.invalid", 6)?;
    assert!(resume(&state, "https://example.org/", "https://hotel.invalid", 8).is_err());
    assert!(resume(&state, "https://example.net/", "https://hotel.invalid", 6).is_err());
    let mut shelf = vec![];
    let mut item = json!({"pin":{"sourceUrl":"https://example.org"},"destination":"A"});
    merge(&mut shelf, &item);
    item["destination"] = json!("B");
    merge(&mut shelf, &item);
    assert_eq!(shelf.len(), 1);
    assert_eq!(shelf[0]["destination"], "B");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("scripts/hotels");
    if dir.exists() {
        for path in fs::read_dir(dir)? {
            let p = path?.path();
            if p.file_name()
                .and_then(|x| x.to_str())
                .is_some_and(|s| s.starts_with("travel-expansion-") && s.ends_with(".json"))
            {
                for item in rows(&read(p)?)? {
                    valid(item)?
                }
            }
        }
    }
    Ok(())
}
