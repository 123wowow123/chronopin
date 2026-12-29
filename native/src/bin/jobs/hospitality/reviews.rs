use super::*;
fn catalog(cmd: &str, root: &Path, f: &Flags) -> Result<Value> {
    match cmd {
        "hotels:resort-reviews" => {
            let map: Value = serde_json::from_str(include_str!("resort-reviews.json"))?;
            Ok(Value::Array(
                map.as_object()
                    .ok_or("Missing review map")?
                    .iter()
                    .map(|(k, v)| Ok(json!({"pinId":k.parse::<i32>()?,"reviews":v})))
                    .collect::<Result<_>>()?,
            ))
        }
        "hotels:resort-rubrics" => Ok(serde_json::from_str(include_str!("resort-rubrics.json"))?),
        _ => {
            let mut items = input(root, f, "scripts/restaurants/diningRubric.json")?;
            let map: Value = serde_json::from_str(include_str!("dining-reviews.json"))?;
            let mut found = std::collections::BTreeSet::new();
            for item in items.as_array_mut().ok_or("Expected dining catalog")? {
                let id = item["pinId"].as_i64().ok_or("Missing pinId")?.to_string();
                if let Some(reviews) = map.get(&id) {
                    item["reviews"] = reviews.clone();
                    found.insert(id);
                } else {
                    continue;
                }
                if rows(&item["reviews"])?.len() < 3 {
                    return Err("Fewer than three reviews".into());
                }
            }
            if found.len() != map.as_object().ok_or("Expected reviews")?.len() {
                return Err("Missing dining pins".into());
            }
            Ok(items)
        }
    }
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, f: &Flags) -> Result<()> {
    let items = catalog(cmd, root, f)?;
    let kind = if cmd.starts_with("hotels:") {
        "hotel"
    } else {
        "dining"
    };
    let spec = *values::SPECS
        .iter()
        .find(|s| s.0 == kind)
        .ok_or("Missing rubric")?;
    let table = spec.1;
    let tx = db.transaction().await?;
    let mut changed = 0;
    let dining: Value = serde_json::from_str(include_str!("dining-reviews.json"))?;
    for item in rows(&items)? {
        if kind == "dining" && dining.get(item["pinId"].to_string()).is_none() {
            continue;
        }
        let id = i32::try_from(item["pinId"].as_i64().ok_or("Missing pinId")?)?;
        if tx
            .query_opt(
                r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
                &[&id],
            )
            .await?
            .is_none()
        {
            continue;
        }
        let old = tx
            .query_opt(
                &format!(r#"SELECT to_jsonb(t) FROM "{table}" t WHERE "pinId"=$1 FOR UPDATE"#),
                &[&id],
            )
            .await?
            .map(|r| r.get::<_, Value>(0))
            .unwrap_or_default();
        let body = if cmd == "hotels:resort-reviews" {
            if old.is_null() {
                continue;
            }
            let mut b = old.clone();
            b["reviews"] = item["reviews"].clone();
            b
        } else {
            if old["source"] == "hand" {
                continue;
            }
            rubrics::body(kind, item, None)?
        };
        let data = values::validate(spec, &body, &old).map_err(|e| format!("Pin {id}: {e}"))?;
        let columns = data
            .as_object()
            .ok_or("Missing values")?
            .keys()
            .map(|k| format!(r#""{k}""#))
            .collect::<Vec<_>>();
        let updates = columns
            .iter()
            .map(|k| format!("{k}=excluded.{k}"))
            .collect::<Vec<_>>()
            .join(",");
        let columns = columns.join(",");
        if f.contains_key("apply") {
            tx.execute(&format!(r#"INSERT INTO "{table}" ("pinId",{columns}) SELECT $1,{columns} FROM jsonb_populate_record(NULL::"{table}",$2) ON CONFLICT ("pinId") DO UPDATE SET {updates},"checkedAt"=now()"#),&[&id,&data]).await?;
        }
        changed += 1;
    }
    if let Some(p) = f.get("out") {
        save(p, &items)?;
    }
    if f.contains_key("apply") {
        tx.commit().await?
    } else {
        tx.rollback().await?
    }
    println!(
        "{} of {} eligible (apply={})",
        changed,
        rows(&items)?.len(),
        f.contains_key("apply")
    );
    Ok(())
}
#[test]
fn validate_catalogs() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for (cmd, kind, n) in [
        ("hotels:resort-rubrics", "hotel", 4),
        ("hotels:resort-reviews", "hotel", 33),
        ("restaurants:dining-reviews", "dining", 84),
    ] {
        let mut flags = Flags::new();
        let isolated =
            kind == "dining" && !root.join("scripts/restaurants/diningRubric.json").exists();
        if isolated {
            flags.insert(
                "file".into(),
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("src/bin/jobs/hospitality/fixture-dining.json")
                    .display()
                    .to_string(),
            );
        }
        let catalog = catalog(cmd, root, &flags)?;
        let spec = *values::SPECS.iter().find(|s| s.0 == kind).unwrap();
        assert!(rows(&catalog)?.len() >= if kind == "dining" { 18 } else { n });
        for item in rows(&catalog)? {
            let mut b = item.clone();
            if b["scores"].is_null() {
                for k in spec.2.split_whitespace() {
                    b["scores"][k] = json!(4)
                }
            }
            let body = rubrics::body(kind, &b, None)?;
            values::validate(spec, &body, &Value::Null)
                .map_err(|e| format!("{}: {e}", item["pinId"]))?;
        }
    }
    Ok(())
}
