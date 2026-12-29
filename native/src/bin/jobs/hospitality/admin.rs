use super::*;
use migration::source_key;
use remote_admin::Admin;
use std::collections::BTreeSet;
use url::form_urlencoded::Serializer;
pub(super) fn encode(k: &str, v: &str) -> String {
    Serializer::new(String::new()).append_pair(k, v).finish()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn source(v: &Value) -> Result<String> {
    Ok(source_key(string(&v["profile"], "pinSourceUrl")?))
}
fn lookup<'a>(records: &'a [Value], key: &str) -> Result<Option<&'a Value>> {
    let mut found = None;
    for row in records {
        if source(row)? == key && found.replace(row).is_some() {
            return Err(format!("Ambiguous branch {key}").into());
        }
    }
    Ok(found)
}
pub(super) fn id(v: &Value) -> Result<i64> {
    Ok(v["id"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or("Expected numeric ID")?)
}
pub(super) async fn get(api: &Admin, url: &str) -> Result<Value> {
    api.call("GET", url, None).await
}
pub(super) async fn table(api: &Admin, name: &str, query: &str) -> Result<Vec<Value>> {
    let mut all = vec![];
    loop {
        let page = get(
            api,
            &format!(
                "/api/admin/db/{name}?{query}&limit=1000&offset={}",
                all.len()
            ),
        )
        .await?;
        let items = rows(&page["rows"])?;
        all.extend_from_slice(items);
        if items.len() < 1000 {
            break;
        }
    }
    Ok(all)
}
async fn load(api: &Admin) -> Result<Value> {
    let specials = get(api, "/api/admin/restaurant-specials").await?;
    let mut content = vec![];
    loop {
        let page = get(
            api,
            &format!(
                "/api/admin/restaurant-content?limit=1000&offset={}",
                content.len()
            ),
        )
        .await?;
        let batch = rows(&page["content"])?;
        content.extend_from_slice(batch);
        if batch.len() < 1000 {
            break;
        }
    }
    Ok(json!({"specials":rows(&specials["venues"])?,"content":content,"pins":[]}))
}
async fn pins(api: &Admin, sources: BTreeSet<String>) -> Result<Vec<Value>> {
    let mut found = BTreeMap::new();
    let mut batch = Vec::new();
    for url in sources {
        for variant in [url.clone(), url.replacen("https:", "http:", 1)] {
            if variant.contains(',') {
                for row in table(api, "Pin", &encode("sourceUrl", &variant)).await? {
                    found.insert(id(&row)?, row);
                }
            } else {
                batch.push(variant)
            }
        }
    }
    for values in batch.chunks(20) {
        for row in table(api, "Pin", &encode("sourceUrl.in", &values.join(","))).await? {
            found.insert(id(&row)?, row);
        }
    }
    Ok(found.into_values().collect())
}
fn menu(snapshot: &Value, items: &[Value]) -> Result<Vec<Value>> {
    let mut found = BTreeSet::new();
    let mut plans = vec![];
    for kind in ["specials", "content"] {
        for v in rows(&snapshot[kind])?
            .iter()
            .filter(|v| v["enabled"] == true)
        {
            let key = source(v)?;
            let mut p = v["profile"].clone();
            let menus = if kind == "content" {
                p.pointer_mut("/menu/menus")
            } else {
                p.get_mut("menus")
            };
            let Some(menus) = menus.and_then(Value::as_array_mut) else {
                continue;
            };
            for menu in menus {
                for dish in menu["items"].as_array_mut().ok_or("Missing menu items")? {
                    for (i, item) in items.iter().enumerate() {
                        if item["itemName"] != dish["name"]
                            || source_key(string(item, "pinSourceUrl")?) != key
                        {
                            continue;
                        }
                        let review = &item["review"];
                        let url = string(review, "sourceUrl")?;
                        if !values::http(url) {
                            return Err("Invalid review link".into());
                        }
                        let mut reviews = list(dish, "reviews").to_vec();
                        reviews.retain(|x| x["sourceUrl"] != url);
                        reviews.push(review.clone());
                        dish["reviews"] = json!(reviews);
                        found.insert(i);
                    }
                }
            }
            if p != v["profile"] {
                let mut body = json!({"profile":p,"enabled":true,"revision":v["revision"]});
                if kind == "specials" {
                    body["regionSlug"] = v["regionSlug"].clone()
                }
                plans.push(json!({"path":format!("/api/admin/restaurant-{kind}/{}",id(v)?),"before":v,"body":body}));
            }
        }
    }
    if found.len() != items.len() {
        return Err(format!(
            "No matching dishes for {:?}",
            items
                .iter()
                .enumerate()
                .filter(|(i, _)| !found.contains(i))
                .map(|(_, v)| &v["itemName"])
                .collect::<Vec<_>>()
        )
        .into());
    }
    Ok(plans)
}
async fn update_menu(api: &Admin, plans: &[Value]) -> Result<()> {
    for plan in plans {
        let path = string(plan, "path")?;
        let b = &plan["body"];
        let current = get(api, path).await?;
        if current["revision"] != b["revision"] || current["enabled"] != true {
            return Err("Menu changed after planning".into());
        }
        api.call("PUT", path, Some(b)).await?;
        if get(api, path).await?["profile"] != b["profile"] {
            return Err("Menu readback failed".into());
        }
    }
    Ok(())
}
fn matches_branch(entry: &Value, source: &str) -> Result<()> {
    if source_key(source) != self::source(entry)? {
        return Err("Branch mismatch".into());
    }
    Ok(())
}
fn repaired(entry: &Value, saved: &Value) -> Result<Value> {
    let p = &saved["profile"];
    let o = &entry["opening"];
    let name = string(p, "name")?;
    let reason = string(o, "reason")?;
    let quote = string(o, "quote")?;
    let title = string(o, "sourceTitle")?;
    let url = string(o, "sourceUrl")?;
    let day = string(o, "day")?.parse::<chrono::NaiveDate>()?;
    string(o, "openedAt")?;
    if !values::http(url)
        || !url.starts_with("https://")
        || saved["enabled"] != true
        || !matches!(
            o["dateConfidence"].as_str(),
            Some("estimated" | "confirmed")
        )
        || (o["precision"] != "day" && o["dateConfidence"] != "estimated")
    {
        return Err("Expected reviewed opening evidence and enabled venue".into());
    }
    let branch = string(entry, "specialSourceUrl")?;
    matches_branch(saved, branch)?;
    let address = string(p, "address")?;
    let area = string(p, "neighborhood")?;
    let text = format!("{name}: {reason} Source excerpt: “{quote}”");
    let mut refs = vec![json!({"url":url,"title":title,"confidence":90,"reasoning":text})];
    let mut seen = BTreeSet::from([url]);
    for s in std::iter::once(&p["websiteUrl"])
        .chain(list(p, "specials").iter().map(|s| &s["sourceUrl"]))
        .filter_map(Value::as_str)
    {
        if seen.insert(s) {
            refs.push(json!({"url":s,"title":format!("{name}: published venue information and specials"),"confidence":90,"reasoning":format!("Branch specials checked {}",string(p,"checkedAt")?)}))
        }
    }
    let mut ratings = vec![];
    let r = &p["review"];
    if r.is_object() {
        ratings.push(
            json!({"source":r["provider"],"score":r["score"],"scoreMax":5,"url":r["sourceUrl"]}),
        )
    }
    use photos::escape;
    let summary = format!(
        r#"<p>{} is at {}.</p><p>{}<cite data-ref="{}"></cite></p>"#,
        escape(name),
        escape(address),
        escape(reason),
        escape(url)
    );
    Ok(
        json!({"pin":{"userName":"FoodDesk","title":format!("{name} — San Diego restaurant guide"),"productName":name,"description":format!("{name} in {area}. Published specials, menus and service conditions are shown in the restaurant details."),"sourceUrl":branch,"address":address,"latitude":p["location"]["latitude"],"longitude":p["location"]["longitude"],"utcStartDateTime":format!("{day}T00:00:00Z"),"allDay":true,"dateConfidence":o["dateConfidence"],"dateConfidenceReasoning":reason,"company":name,"categories":["Food"],"tags":["Restaurant","San Diego",area],"references":refs,"ratings":ratings,"longFormSummary":summary,"sourceWikis":[{"url":url,"title":title,"text":text,"generatedBy":"codex/session","wiki":{"title":title,"summary":format!("{name}: sourced branch opening history."),"body":text,"tags":["Restaurant","San Diego"]}}]}}),
    )
}
fn gallery(entry: &Value, content: &Value, special: &Value) -> Result<Vec<Value>> {
    let mut result = list(entry, "photos").to_vec();
    for row in [content, special]
        .into_iter()
        .filter(|v| v["enabled"] == true)
    {
        let t = &row["profile"]["tile"];
        let p = &row["profile"]["photo"];
        if t["image"].is_string() {
            result.push(json!({"url":t["image"],"credit":t["imageCredit"],"sourcePage":t["imageSourceUrl"],"note":t["imageNote"]}))
        }
        if p.is_object() {
            result.push(json!({"url":p["src"],"credit":p["credit"],"sourcePage":p["sourceUrl"],"note":p["alt"]}))
        }
    }
    let mut seen = BTreeSet::new();
    result.retain(|p| seen.insert(p["url"].to_string()));
    for p in &result {
        string(p, "credit")?;
        if !values::http(string(p, "sourcePage")?) || !values::http(string(p, "url")?) {
            return Err("Invalid photo provenance".into());
        }
    }
    Ok(result)
}
fn plan(snapshot: &Value, items: &[Value], repair: bool) -> Result<Vec<Value>> {
    let mut plans = vec![];
    let mut seen = BTreeSet::new();
    for item in items {
        let url = if repair {
            string(item, "specialSourceUrl")?
        } else {
            string(&item["pin"], "sourceUrl")?
        };
        let key = source_key(url);
        if !seen.insert(key.clone()) {
            return Err(format!("Duplicate source {url}").into());
        }
        let previous = lookup(rows(&snapshot["content"])?, &key)?;
        let venue = lookup(rows(&snapshot["specials"])?, &key)?;
        let entry = if repair {
            repaired(item, venue.ok_or("Missing venue")?)?
        } else {
            item.clone()
        };
        let pin = &entry["pin"];
        if !repair {
            let reason = pin["dateConfidenceReasoning"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if [
                "pin date is research",
                "pin date is guide",
                "is the guide verification date",
            ]
            .iter()
            .any(|s| reason.contains(s))
            {
                return Err("Opening cannot use a research date".into());
            }
            for k in ["content", "special"] {
                if k == "special" && entry[k].is_null() {
                    continue;
                }
                matches_branch(&entry[k], url)?;
                restaurants::profile(
                    &entry[k]["profile"],
                    k == "special",
                    entry[k]["regionSlug"].as_str(),
                )
                .map_err(|e| format!("Invalid {k} for {url}: {e}"))?;
            }
        }
        let mut matches = rows(&snapshot["pins"])?.iter().filter(|p| {
            p["sourceUrl"]
                .as_str()
                .is_some_and(|s| source_key(s) == key)
        });
        let old = matches.next();
        if matches.next().is_some() || old.is_some_and(|p| !p["utcDeletedDateTime"].is_null()) {
            return Err(format!("Ambiguous or archived pin {url}").into());
        }
        if repair
            && old.is_some_and(|p| {
                p["dateConfidence"] != pin["dateConfidence"]
                    || p["utcStartDateTime"].as_str().and_then(|d| d.get(..10))
                        != pin["utcStartDateTime"].as_str().and_then(|d| d.get(..10))
            })
        {
            return Err("Existing opening date differs".into());
        }
        let photos = gallery(
            &entry,
            if repair {
                &Value::Null
            } else {
                previous.unwrap_or(&entry["content"])
            },
            venue.unwrap_or(&entry["special"]),
        )?;
        plans.push(json!({"pin":pin,"existing":old,"photos":photos,"savedVenue":venue,"content":if previous.is_none(){&entry["content"]}else{&Value::Null},"special":if venue.is_none(){&entry["special"]}else{&Value::Null}}))
    }
    Ok(plans)
}
pub(super) async fn attach(api: &Admin, pin: i64, p: &Value) -> Result<()> {
    let url = string(p, "url")?;
    let found = table(api, "Medium", &encode("thumbName", url)).await?;
    let mid = if let Some(old) = found.first() {
        id(old)?
    } else {
        let author = string(p, "credit")?;
        let credit = p["note"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map_or_else(|| author.to_owned(), |note| format!("{author} · {note}"));
        let body = json!({"type":"1","thumbName":url,"originalUrl":url,"thumbWidth":p["width"],"originalWidth":p["width"],"thumbHeight":p["height"],"originalHeight":p["height"],"authorName":credit,"authorUrl":p["sourcePage"]});
        id(&api
            .call("POST", "/api/admin/db/Medium", Some(&body))
            .await?["rows"][0])?
    };
    let q = format!("pinId={pin}&mediumId={mid}&utcDeletedDateTime.null=true");
    if table(api, "PinMedium", &q).await?.is_empty() {
        api.call(
            "POST",
            "/api/admin/db/PinMedium",
            Some(&json!({"pinId":pin,"mediumId":mid})),
        )
        .await?;
    }
    if table(api, "PinMedium", &q).await?.len() != 1 {
        return Err("Missing or duplicate photo link".into());
    }
    Ok(())
}
async fn publish(api: &Admin, plans: &[Value]) -> Result<()> {
    for plan in plans {
        let v = &plan["savedVenue"];
        if v.is_object() {
            let fresh = get(api, &format!("/api/admin/restaurant-specials/{}", id(v)?)).await?;
            if fresh["revision"] != v["revision"] {
                return Err("Venue changed during planning".into());
            }
        }
        let pin = if plan["existing"].is_object() {
            id(&plan["existing"])?
        } else {
            let data = api
                .call("POST", "/api/admin/db/Pin", Some(&plan["pin"]))
                .await?;
            id(&data["results"][0])?
        };
        let readback = table(api, "Pin", &format!("id={pin}")).await?;
        let saved = readback.first().ok_or("Missing published pin")?;
        if source_key(string(saved, "sourceUrl")?) != source_key(string(&plan["pin"], "sourceUrl")?)
            || !saved["utcDeletedDateTime"].is_null()
        {
            return Err("Unexpected published pin".into());
        }
        for (k, path) in [("content", "content"), ("special", "specials")] {
            if plan[k].is_object() {
                api.call(
                    "POST",
                    &format!("/api/admin/restaurant-{path}"),
                    Some(&plan[k]),
                )
                .await?;
            }
        }
        for photo in rows(&plan["photos"])? {
            attach(api, pin, photo).await?
        }
        println!("Verified /pin/{pin}")
    }
    Ok(())
}
fn audit(snapshot: &Value) -> Result<Value> {
    let mut missing = vec![];
    let mut suspect = vec![];
    let pattern =
        regex::Regex::new("(?i)not.*opening|verification date|snapshot|content verification")?;
    let by_key = rows(&snapshot["pins"])?
        .iter()
        .filter(|p| p["utcDeletedDateTime"].is_null())
        .filter_map(|p| Some((source_key(p["sourceUrl"].as_str()?), p)))
        .collect::<BTreeMap<_, _>>();
    for r in rows(&snapshot["specials"])?
        .iter()
        .chain(rows(&snapshot["content"])?)
        .filter(|r| r["enabled"] == true)
    {
        let p = &r["profile"];
        let Some(pin) = by_key.get(&source(r)?) else {
            missing.push(p["pinSourceUrl"].clone());
            continue;
        };
        let date = p["checkedAt"]
            .as_str()
            .or_else(|| p["tile"]["checkedAt"].as_str());
        if date.is_some()
            && date == pin["utcStartDateTime"].as_str().and_then(|d| d.get(..10))
            && pattern.is_match(pin["dateConfidenceReasoning"].as_str().unwrap_or_default())
        {
            suspect.push(pin["id"].clone())
        }
    }
    Ok(json!({"missingPins":missing,"suspiciousOpeningDates":suspect,"sections":[]}))
}
async fn sections(api: &Admin, region: &str) -> Result<Vec<Value>> {
    let mut report = vec![];
    for (view, section) in [
        ("upcoming", ""),
        ("new", ""),
        ("top", ""),
        ("discounts", "available"),
        ("discounts", "next"),
    ] {
        let mut cards = vec![];
        let total = loop {
            let sort = if section == "next" {
                "starts"
            } else {
                "rating"
            };
            let page = get(
                api,
                &format!(
                    "/api/restaurants/guide?{}&view={view}&section={section}&offset={}&sort={sort}",
                    encode("region", region),
                    cards.len()
                ),
            )
            .await?;
            let total = page["total"].as_u64().ok_or("Missing guide total")? as usize;
            let found = rows(&page["items"])?;
            cards.extend_from_slice(found);
            if cards.len() >= total {
                break total;
            }
            if found.is_empty() || cards.len() > 100000 {
                return Err("Guide pagination stalled".into());
            }
        };
        let mut keys = BTreeSet::new();
        let mut external = vec![];
        let mut no_photos = vec![];
        for c in &cards {
            let href = c["restaurantHref"].as_str();
            if href.is_some_and(|s| !s.starts_with("/pin/")) {
                external.push(&c["name"])
            }
            if c["photo"]["src"].is_null() && c["image"].is_null() {
                no_photos.push(&c["name"])
            }
            keys.insert(href.map(str::to_owned).unwrap_or_else(|| {
                if !c["pinId"].is_null() {
                    c["pinId"].to_string()
                } else {
                    c["id"].to_string()
                }
            }));
        }
        report.push(json!({"region":region,"view":view,"section":section,"total":total,"fetched":cards.len(),"duplicates":cards.len()-keys.len(),"externalLinks":external,"noPhotos":no_photos}))
    }
    Ok(report)
}
pub(super) async fn run(root: &Path, cmd: &str, f: &Flags) -> Result<()> {
    let apply = f.contains_key("apply");
    let auditing = cmd.ends_with("audit-guides");
    let menu_job = cmd.ends_with("menu-reviews");
    let repair = cmd.ends_with("repair-specials");
    if apply && (auditing || f.contains_key("snapshot") || f.contains_key("fixtures")) {
        return Err("Cannot apply from snapshots, fixtures or audits".into());
    }
    if apply && menu_job && !f.contains_key("out") {
        return Err("Pass --out FILE for revision backups".into());
    }
    let api = if f.contains_key("snapshot") {
        None
    } else {
        Some(Admin::new(
            f.get("base")
                .map(String::as_str)
                .unwrap_or("http://localhost:3000"),
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    };
    let mut snapshot = match &api {
        Some(a) => load(a).await?,
        None => read(&f["snapshot"])?,
    };
    let mut report = if menu_job {
        let data = input(root, f, "scripts/restaurants/menuItemReviews.json")?;
        Value::Array(menu(&snapshot, rows(&data)?)?)
    } else if auditing {
        if let Some(a) = &api {
            let sources = rows(&snapshot["content"])?
                .iter()
                .chain(rows(&snapshot["specials"])?)
                .filter_map(|v| v["profile"]["pinSourceUrl"].as_str().map(str::to_owned))
                .collect();
            snapshot["pins"] = json!(pins(a, sources).await?);
        }
        let mut report = audit(&snapshot)?;
        if let Some(a) = &api {
            let regions: Value =
                serde_json::from_str(include_str!("../../../pages/data/restaurants.json"))?;
            let chosen = if let Some(region) = f.get("region") {
                vec![region]
            } else {
                regions
                    .as_object()
                    .ok_or("Invalid regions")?
                    .keys()
                    .collect()
            };
            let mut all = vec![];
            let mut errors = vec![];
            for region in chosen {
                match sections(a, region).await {
                    Ok(data) => all.extend(data),
                    Err(e) => errors.push(json!({"region":region,"error":e.to_string()})),
                }
            }
            report["sections"] = Value::Array(all);
            report["failures"] = Value::Array(errors);
        }
        report
    } else {
        let data = input(
            root,
            f,
            if repair {
                "docs/restaurant-san-diego-specials-repair-2026-10-29.json"
            } else {
                "docs/restaurant-china-guides.json"
            },
        )?;
        let entries = rows(&data["entries"])?;
        if entries.is_empty() {
            return Err("Empty guide".into());
        }
        if let Some(a) = &api {
            let sources = entries
                .iter()
                .map(|x| {
                    if repair {
                        string(x, "specialSourceUrl")
                    } else {
                        string(&x["pin"], "sourceUrl")
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            snapshot["pins"] =
                json!(pins(a, sources.into_iter().map(str::to_owned).collect()).await?);
            for region in entries
                .iter()
                .filter_map(|x| x["content"]["profile"]["tile"]["regionSlug"].as_str())
                .collect::<BTreeSet<_>>()
            {
                get(
                    a,
                    &format!(
                        "/api/restaurants/guide?{}&view=top",
                        encode("region", region)
                    ),
                )
                .await?;
            }
        }
        Value::Array(plan(&snapshot, entries, repair)?)
    };
    if !menu_job && !auditing && (apply || f.contains_key("fixtures")) {
        for p in report.as_array_mut().ok_or("Invalid plans")? {
            for photo in p["photos"].as_array_mut().ok_or("Invalid gallery")? {
                photos::verify(photo, f).await?;
            }
        }
    }
    if let Some(path) = f.get("out") {
        save(path, &report)?
    } else {
        println!("{report}")
    }
    if auditing && !list(&report, "failures").is_empty() {
        return Err("Guide audit had failures".into());
    }
    if apply {
        let a = api.as_ref().ok_or("No client")?;
        if menu_job {
            update_menu(a, rows(&report)?).await?
        } else {
            publish(a, rows(&report)?).await?
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_review_edits() -> Result<()> {
        let mut snapshot = json!({"specials":[],"content":[{"id":42,"enabled":true,"revision":5,"profile":{"pinSourceUrl":"http://www.example.org/branch/","menu":{"menus":[{"items":[{"name":"Soup","reviews":[{"sourceUrl":"https://other.invalid"}]}]}]}}}]});
        let item = json!({"pinSourceUrl":"https://example.org/branch","itemName":"Soup","review":{"sourceUrl":"https://review.invalid","quote":"good"}});
        let pending = menu(&snapshot, std::slice::from_ref(&item))?;
        let b = &pending[0]["body"];
        assert_eq!(b["revision"], 5);
        assert_eq!(
            rows(&b["profile"]["menu"]["menus"][0]["items"][0]["reviews"])?.len(),
            2
        );
        snapshot["content"][0]["profile"] = b["profile"].clone();
        assert!(menu(&snapshot, &[item])?.is_empty());
        Ok(())
    }
    #[test]
    fn reviewed_guides() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut snap = json!({"specials":[],"content":[],"pins":[]});
        let path = root.join("docs/restaurant-china-guides.json");
        let data = if path.exists() {
            read(path)?
        } else {
            serde_json::from_str(include_str!("fixture-guide.json"))?
        };
        let entries = rows(&data["entries"])?;
        let plans = plan(&snap, entries, false)?;
        assert_eq!(plans.len(), entries.len());
        snap["pins"] =
            json!([{"sourceUrl":plans[0]["pin"]["sourceUrl"],"utcDeletedDateTime":"2026"}]);
        assert!(plan(&snap, entries, false).is_err());
        Ok(())
    }
    #[test]
    fn reviewed_opening() -> Result<()> {
        let entry = json!({"specialSourceUrl":"https://example.org","opening":{"day":"2010-04-01","openedAt":"2010","precision":"year","dateConfidence":"estimated","quote":"In 2010","reason":"Approximate","sourceTitle":"Paper","sourceUrl":"https://news.example.org"}});
        let mut saved = json!({"enabled":true,"profile":{"pinSourceUrl":"https://example.org","address":"Main","name":"Cafe","neighborhood":"Centre","checkedAt":"2010-04-01"}});
        let pin = repaired(&entry, &saved)?;
        assert_eq!(pin["pin"]["utcStartDateTime"], "2010-04-01T00:00:00Z");
        let mut bad = entry.clone();
        bad["opening"]["dateConfidence"] = json!("confirmed");
        assert!(repaired(&bad, &saved).is_err());
        saved["enabled"] = json!(false);
        assert!(repaired(&entry, &saved).is_err());
        Ok(())
    }
}
