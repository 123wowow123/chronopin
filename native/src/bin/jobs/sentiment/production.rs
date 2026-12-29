use super::*;
use crate::remote_admin::Admin;
const ENDPOINT: &str = "/api/pins/sentiments";
pub(super) fn flags(args: &[String]) -> Result<(Flags, Vec<String>)> {
    let mut files = vec![];
    let mut keep = vec![];
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--token-file" {
            files.push(
                iter.next()
                    .filter(|n| !n.starts_with("--"))
                    .ok_or("Missing token file")?
                    .clone(),
            );
        } else if let Some(path) = arg.strip_prefix("--token-file=") {
            files.push(path.to_owned());
        } else {
            keep.push(arg.clone());
        }
    }
    let f = parse(
        &keep,
        &["dry-run", "products", "prod", "send"],
        &[
            "export",
            "apply",
            "limit",
            "workers",
            "base",
            "responses",
            "needed",
        ],
    )?;
    if f.contains_key("prod") {
        if ["products", "workers", "responses", "apply", "limit"]
            .iter()
            .any(|k| f.contains_key(*k))
        {
            return Err("--prod only accepts remote or export options".into());
        }
        if f.contains_key("send")
            && (f.contains_key("needed") || f.contains_key("dry-run") || f.contains_key("export"))
        {
            return Err("Use --send only on a fresh API lookup without preview flags".into());
        }
    } else if !files.is_empty()
        || ["base", "send", "needed"]
            .iter()
            .any(|k| f.contains_key(*k))
    {
        return Err("Remote options require --prod".into());
    } else if f.contains_key("responses")
        && ["dry-run", "apply", "export"]
            .iter()
            .any(|k| f.contains_key(*k))
    {
        return Err("Use --responses separately".into());
    }
    Ok((f, files))
}
fn proposal(request: &Value, local: &Value) -> Option<Value> {
    let hash = request["textHash"]
        .as_str()
        .filter(|h| (12..=64).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    if !local["textHash"].as_str()?.starts_with(hash) || id(&request["id"])? != id(&local["pinId"])?
    {
        return None;
    }
    let mut v = json!({"id":request["id"],"textHash":hash,"sentiment":score(&local["sentiment"])?});
    if local["productHash"] == local["textHash"] {
        v["product"] = local["product"].as_str().unwrap_or("").into();
    }
    Some(v)
}
fn retry(rows: &[Value], response: &Value) -> Result<Vec<Value>> {
    let refused = response["refused"]
        .as_array()
        .ok_or("Missing refused scores")?;
    if response["saved"].as_u64()
        != Some(
            rows.len()
                .checked_sub(refused.len())
                .ok_or("Invalid batch response")? as u64,
        )
    {
        return Err("Score counts do not match".into());
    }
    Ok(rows
        .iter()
        .filter(|r| {
            refused
                .iter()
                .any(|v| v["id"] == r["id"] && v["reason"] == "not your pin")
        })
        .cloned()
        .collect())
}
pub(super) async fn sync(db: &Client, f: &Flags, files: Vec<String>) -> Result<()> {
    let mut targets = vec![];
    let needed: Value = if let Some(path) = f.get("needed") {
        serde_json::from_reader(fs::File::open(path)?)?
    } else {
        let base = f
            .get("base")
            .map(String::as_str)
            .unwrap_or("https://www.chronopin.com");
        if files.is_empty() {
            targets.push(Admin::new(base, None)?);
        }
        for file in files {
            targets.push(Admin::new(base, Some(fs::read_to_string(file)?))?);
        }
        targets[0].call("GET", ENDPOINT, None).await?
    };
    let requests = needed
        .as_array()
        .ok_or("Expected an array of missing pin scores")?;
    let mut local = BTreeMap::new();
    let ids = requests
        .iter()
        .filter_map(|r| id(&r["id"]))
        .collect::<Vec<_>>();
    for r in db
        .query(
            r#"SELECT "pinId",to_jsonb(s) FROM "PinSentiment" s WHERE "pinId"=ANY($1::integer[])"#,
            &[&ids],
        )
        .await?
    {
        local.insert(r.get::<_, i32>(0), r.get::<_, Value>(1));
    }
    let mut scores = requests
        .iter()
        .filter_map(|r| proposal(r, local.get(&id(&r["id"])?)?))
        .collect::<Vec<_>>();
    println!(
        "{} requested, {} from the same text",
        requests.len(),
        scores.len()
    );
    if let Some(path) = f.get("export") {
        export(path, &json!(scores))?;
    }
    if !f.contains_key("send") {
        return Ok(());
    }
    for target in targets {
        let mut next = vec![];
        for batch in scores.chunks(200) {
            let reply = target.call("PUT", ENDPOINT, Some(&json!(batch))).await?;
            next.extend(retry(batch, &reply)?);
            println!("{} saved, {} refused", reply["saved"], reply["refused"]);
        }
        scores = next;
        if scores.is_empty() {
            break;
        }
    }
    if !scores.is_empty() {
        eprintln!("{} pins refused by all supplied accounts", scores.len())
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn score_identity() {
        let request = json!({"id":12,"textHash":"012345678901"});
        let mut local = json!({"pinId":12,"sentiment":0.55,"textHash":"012345678901aa","product":"Tablet","productHash":"old"});
        assert!(proposal(&request, &local).unwrap().get("product").is_none());
        local["productHash"] = local["textHash"].clone();
        assert_eq!(proposal(&request, &local).unwrap()["product"], "Tablet");
        local["textHash"] = "old".into();
        assert!(proposal(&request, &local).is_none());
    }
    #[test]
    fn retry_only_ownership_refusals() -> Result<()> {
        let r = retry(
            &[json!({"id":1}), json!({"id":2}), json!({"id":3})],
            &json!({"saved":1,"refused":[{"id":2,"reason":"text changed"},{"id":3,"reason":"not your pin"}]}),
        )?;
        assert_eq!(r, vec![json!({"id":3})]);
        let opts = |s: &str| flags(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(
            opts("--prod --token-file a --token-file=b")?.1,
            vec!["a", "b"]
        );
        assert!(opts("--prod --needed cache --send").is_err());
        assert!(opts("--prod --dry-run --send").is_err());
        Ok(())
    }
}
