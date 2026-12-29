use super::*;
fn company_ids(list: &Value) -> Result<BTreeMap<String, i32>> {
    let mut ids = BTreeMap::new();
    let mut used = BTreeSet::new();
    for item in list.as_array().ok_or("Expected a company list")? {
        let id = item["id"]
            .as_i64()
            .and_then(|id| i32::try_from(id).ok())
            .filter(|id| *id > 0)
            .ok_or("Invalid company ID")?;
        let key = item["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("Missing company name")?
            .to_lowercase();
        if !used.insert(id) || ids.insert(key.clone(), id).is_some() {
            return Err(format!("Ambiguous company {key}").into());
        }
    }
    if ids.is_empty() {
        return Err("Empty company directory".into());
    }
    Ok(ids)
}
fn plan(items: &[Value], parent: bool, list: &Value) -> Result<Vec<(String, Value)>> {
    let ids = company_ids(list)?;
    let mut writes = vec![];
    let mut used = BTreeSet::new();
    for row in items {
        let name = values::required(&row["company"]).map_err(|_| "Missing company")?;
        let key = name.to_lowercase();
        if !used.insert(key.clone()) {
            return Err(format!("Duplicate company {name}").into());
        }
        let path = if parent { "parent" } else { "executives" };
        let body = if parent {
            let next = row.get("parent").ok_or("Missing parent")?;
            if !next.is_null()
                && values::required(next)
                    .map_err(|_| "Invalid parent")?
                    .to_lowercase()
                    == key
            {
                return Err("Company cannot be its own parent".into());
            }
            json!({"parent":next,"wikiUrl":row["wikiUrl"]})
        } else {
            let rows = row["executives"]
                .as_array()
                .filter(|a| (1..=30).contains(&a.len()))
                .ok_or("Expected 1 to 30 executives")?;
            for executive in rows {
                for field in ["name", "title"] {
                    values::required(&executive[field])
                        .map_err(|_| format!("Missing executive {field} for {name}"))?;
                }
            }
            row["executives"].clone()
        };
        let Some(id) = ids.get(&key) else {
            eprintln!("Skipping missing company {name}");
            continue;
        };
        writes.push((format!("/api/companies/{id}/{path}"), body));
    }
    Ok(writes)
}
pub(super) async fn publish(f: &Flags, parent: bool, items: &[Value]) -> Result<()> {
    let dry = f.contains_key("dry-run");
    let (list, admin) = if let Some(path) = f.get("companies-file") {
        if !dry {
            return Err("Cached company IDs are for dry-run only".into());
        }
        (serde_json::from_reader(fs::File::open(path)?)?, None)
    } else {
        let admin = Admin::new(
            f.get("base").ok_or("Specify --base")?,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?;
        (
            admin.call("GET", "/api/companies", None).await?,
            Some(admin),
        )
    };
    let writes = plan(items, parent, &list)?;
    for (path, body) in &writes {
        if dry {
            println!("PUT {path} {body}");
        } else if let Some(api) = &admin {
            api.call("PUT", path, Some(body)).await?;
        }
    }
    println!(
        "{} companies {}",
        writes.len(),
        if dry { "checked" } else { "updated" }
    );
    Ok(())
}
#[test]
fn remap_by_name_not_local_id() {
    let items = [
        json!({"company":"Local","id":55,"parent":"Holding","wikiUrl":null}),
        json!({"company":"Missing","parent":null}),
    ];
    let list = json!([{"id":901,"name":"LOCAL"}]);
    assert_eq!(
        plan(&items, true, &list).unwrap(),
        vec![(
            "/api/companies/901/parent".to_owned(),
            json!({"parent":"Holding","wikiUrl":null})
        )]
    );
    assert!(
        plan(
            &items,
            true,
            &json!([{"id":1,"name":"test"},{"id":2,"name":"TEST"}])
        )
        .is_err()
    );
    assert!(plan(&[json!({"company":"Local","parent":"Local"})], true, &list).is_err());
    assert!(
        plan(
            &[json!({"company":"Local","executives":[{"name":"No title"}]})],
            false,
            &list
        )
        .is_err()
    );
}
