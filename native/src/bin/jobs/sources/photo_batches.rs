// Archived outcome-photo research, independent of the original workstation's temporary files.
use super::*;
const PLANS: &str = include_str!("photo_batches.json");
async fn teams(catalog: &V, pin: &str, saved: Option<&V>) -> Job<(V, V)> {
    let mut sports = vec![];
    let mut labels = BTreeMap::<String, V>::new();
    let leagues = list(&catalog["leagues"][pin]);
    for league in leagues {
        let path = league.as_str().ok_or("Missing league")?;
        let data;
        let payload = if let Some(s) = saved {
            s.get(path).unwrap_or(s)
        } else {
            data = external::json(
                &format!("https://site.api.espn.com/apis/site/v2/sports/{path}/teams?limit=100"),
                20,
            )
            .await
            .ok_or_else(|| format!("Missing provider data for {path}"))?;
            &data
        };
        for sport in list(&payload["sports"]) {
            for league in list(&sport["leagues"]) {
                for t in list(&league["teams"]) {
                    let t = &t["team"];
                    let name = strval(t, "displayName");
                    if name.is_empty() || checked(strval(&t["logos"][0], "href")).is_none() {
                        continue;
                    }
                    let mut add = |label: &str| {
                        if !label.is_empty() {
                            labels
                                .entry(norm(label))
                                .or_insert_with(|| json!({"label":label,"title":name,"team":true}));
                        }
                    };
                    add(name);
                    if !path.starts_with("soccer/") {
                        add(strval(t, "location"));
                    }
                    for (label, target) in catalog["extra"][pin].as_object().into_iter().flatten() {
                        if norm(name) == norm(target.as_str().unwrap_or_default()) {
                            add(label);
                        }
                    }
                    for (label, target) in catalog["alias"].as_object().into_iter().flatten() {
                        if norm(name) == norm(target.as_str().unwrap_or_default()) {
                            add(&title(label));
                        }
                    }
                }
            }
            sports.push(sport.clone());
        }
        if saved.is_some_and(|s| s["sports"].is_array()) {
            break;
        }
    }
    let id = pin.parse::<i32>()?;
    Ok((
        json!({"pinId":id,"kind":"logo","labels":labels.into_values().collect::<Vec<_>>()}),
        json!({"sports":sports}),
    ))
}
async fn albums(input: &V) -> Job<V> {
    let mut results = vec![];
    for r in list(&input["labels"]) {
        if let Some(term) = r["query"].as_str() {
            let mut url = Url::parse("https://itunes.apple.com/search")?;
            url.query_pairs_mut()
                .append_pair("term", term)
                .append_pair("entity", "album")
                .append_pair("limit", "5");
            if let Some(data) = external::json(url.as_str(), 20).await {
                results.extend_from_slice(list(&data["results"]));
            }
        }
    }
    Ok(json!({"results":results}))
}
fn join(values: &V) -> String {
    list(values)
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}
pub(crate) async fn batch(db: &Client, args: &[String]) -> Job<()> {
    let f = parse(
        args,
        &[],
        &["batch", "wiki", "provider", "odds", "ids", "out"],
    )?;
    let selected = ids(f.get("ids"))?;
    let catalog: V = serde_json::from_str(PLANS)?;
    let batch = f.get("batch").ok_or("Specify --batch")?.as_str();
    let mut plans = vec![];
    if matches!(batch, "gaps" | "all" | "people") {
        let kinds: &[&str] = match batch {
            "gaps" => &["logo", "cover"],
            "all" => &["person", "logo"],
            _ => &["person"],
        };
        for &kind in kinds {
            let mut req = f.clone();
            req.insert("kind".into(), kind.into());
            req.insert("limit".into(), "80".into());
            if batch == "people" && selected.is_empty() {
                req.insert("ids".into(), join(&catalog["ids"]));
            }
            if batch == "gaps" {
                req.insert("skip".into(), join(&catalog["people"]));
            }
            if batch == "all" && kind == "logo" {
                req.insert("skip".into(), join(&catalog["skipLogo"]));
            }
            let report = scan(db, &req).await?;
            for g in list(&report["gaps"]) {
                let mut row = g.clone();
                row["kind"] = json!(kind);
                plans.push(row);
            }
        }
        return output(&f, json!({"batch":batch,"gaps":plans}));
    }
    let wiki = f.get("wiki").map(|p| read(p)).transpose()?;
    let saved = f.get("provider").map(|p| read(p)).transpose()?;
    let includes = |n: &V| selected.is_empty() || selected.iter().any(|id| n == id);
    if batch == "teams" {
        if !online() && saved.is_none() {
            return Err("Provide --provider team data offline".into());
        }
        for pin in catalog["leagues"]
            .as_object()
            .ok_or("Missing leagues")?
            .keys()
        {
            if !includes(&json!(pin.parse::<i32>()?)) {
                continue;
            }
            let (input, provider) = teams(&catalog, pin, saved.as_ref()).await?;
            if !list(&input["labels"]).is_empty() {
                plans.push(plan(&input, None, &provider).await?);
            }
        }
    } else {
        if !matches!(
            batch,
            "wiki" | "flags" | "logos" | "lima" | "covers" | "infobox"
        ) {
            return Err("Unknown batch".into());
        }
        for input in list(&catalog[batch])
            .iter()
            .filter(|v| includes(&v["pinId"]))
        {
            let provider = if let Some(data) = &saved {
                data.clone()
            } else if batch == "covers" && online() {
                albums(input).await?
            } else {
                V::Null
            };
            plans.push(plan(input, wiki.as_ref(), &provider).await?);
        }
    }
    let mut count = 0;
    for p in &mut plans {
        let pin = i32::try_from(p["pinId"].as_i64().ok_or("Missing pinId")?)?;
        let have = db
            .query(
                r#"SELECT label FROM "PinOutcomePhoto" WHERE "pinId"=$1"#,
                &[&pin],
            )
            .await?
            .iter()
            .map(|r| norm(r.get(0)))
            .collect::<HashSet<_>>();
        let photos = p["photos"].as_array_mut().ok_or("Invalid plan")?;
        photos.retain(|r| !have.contains(&norm(strval(r, "label"))));
        for r in photos {
            count += 1;
            r["file"] = json!(format!("outcome-{pin}-{count:04}.jpg"));
        }
    }
    output(&f, json!({"batch":batch,"plans":plans,"candidates":count}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn replay_all() {
        let c: V = serde_json::from_str(PLANS).unwrap();
        let mut total = 0;
        for key in ["logos", "flags", "covers", "wiki", "lima", "infobox"] {
            for input in list(&c[key]) {
                let result = plan(input, None, &V::Null).await.unwrap();
                let n = list(&result["photos"]).len();
                assert_eq!(
                    n + list(&result["unresolved"]).len(),
                    list(&input["labels"]).len()
                );
                if !matches!(key, "wiki" | "covers") {
                    assert!(n > 0);
                }
                total += list(&input["labels"]).len();
            }
        }
        assert_eq!(total, 149);
        let data = json!({"sports":[{"leagues":[{"teams":[{"team":{"displayName":"Paris Saint-Germain","logos":[{"href":"https://example.org/paris.png"}]}}]}]}]});
        let (input, provider) = teams(&c, "1957", Some(&data)).await.unwrap();
        let photos = plan(&input, None, &provider).await.unwrap();
        assert!(list(&photos["photos"]).iter().any(|r| r["label"] == "PSG"));
    }
}
