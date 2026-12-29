use super::*;
use crate::people::shared;
use tokio_postgres::Transaction;

const GROUPS: [(&str, &str, &[&str]); 4] = [
    (
        "contributions",
        "PersonContribution",
        &["kind", "title", "reference"],
    ),
    ("earnings", "PersonEarning", &["year", "kind", "label"]),
    ("matters", "PersonMatter", &["kind", "title"]),
    ("researchNotes", "PersonResearchNote", &["topic"]),
];
fn validate(data: &Value, full: bool) -> Result<()> {
    let profiles = items(data, "profiles");
    if profiles.is_empty() || full && profiles.len() != 54 {
        return Err("Unexpected catalog size".into());
    }
    let audited = items(data, "sourceAudit")
        .iter()
        .filter(|a| !get(a, "verification").starts_with("Needs"))
        .map(|a| get(a, "url"))
        .collect::<BTreeSet<_>>();
    let mut names = BTreeSet::new();
    for entry in profiles {
        let p = &entry["profile"];
        let name = get(p, "name");
        if name.is_empty()
            || name != get(entry, "name")
            || !names.insert(name)
            || items(p, "contributions").is_empty()
        {
            return Err(format!("Incomplete or duplicate identity {name}").into());
        }
        let clean = shared::base(p).map_err(|e| e.to_string())?;
        if let Some(s) = p["photoUrl"].as_str()
            && (!s.starts_with("https://chronopin.blob.core.windows.net/")
                || clean["photoUrl"] != s)
        {
            return Err(format!("Unverified image host on {name}").into());
        }
        if full
            && (get(p, "description").chars().count() < 400
                || p["educationSourceUrl"].is_string()
                    && !audited.contains(get(p, "educationSourceUrl")))
        {
            return Err(format!("Incomplete or unaudited expansion {name}").into());
        }
        for (k, v) in p.as_object().ok_or("Expected profile")? {
            if let Some(list) = v.as_array() {
                if !GROUPS.iter().any(|(g, _, _)| *g == k)
                    || (!full && !matches!(k.as_str(), "contributions" | "researchNotes"))
                {
                    return Err(format!("Unexpected {k} on {name}").into());
                }
                for row in list {
                    let parsed =
                        shared::child(k, row).ok_or_else(|| format!("Invalid {k} on {name}"))?;
                    let source = get(&parsed, "sourceUrl");
                    if k != "researchNotes"
                        && (!source.starts_with("https://") || full && !audited.contains(source))
                    {
                        return Err(format!("Unaudited {k} on {name}").into());
                    }
                }
            } else if v.is_string() && clean[k] != *v {
                return Err(format!("Invalid or truncated {k} on {name}").into());
            }
        }
    }
    Ok(())
}
fn desired(group: &str, old: &Value, raw: &Value, full: bool) -> Result<Value> {
    let mut row = shared::child(group, raw).ok_or("Invalid catalog detail")?;
    if old.is_null() {
        return Ok(row);
    }
    if group == "researchNotes" {
        let text = get(old, "note");
        let addition = get(&row, "note");
        if text.contains(addition) {
            return Ok(json!({}));
        }
        let combined = format!("{text}\n\n{addition}");
        if combined.encode_utf16().count() > 4000 {
            return Err("Research note needs a manual merge".into());
        }
        row["note"] = json!(combined);
        if !full {
            return Ok(json!({"note":row["note"]}));
        }
        row.as_object_mut().unwrap().remove("unciteable");
    } else if !full {
        return Ok(json!({}));
    }
    // Preserve all unrelated fields, including existing impact assessments.
    row.as_object_mut()
        .unwrap()
        .retain(|k, v| raw.get(k).is_some() && !v.is_null() && old[k] != *v);
    Ok(row)
}
async fn children(
    tx: &Transaction<'_>,
    id: Option<i32>,
    p: &Value,
    full: bool,
    apply: bool,
) -> Result<Vec<String>> {
    let mut changed = vec![];
    for (group, table, keys) in GROUPS {
        if items(p, group).is_empty() {
            continue;
        }
        let sql = format!(r#"SELECT to_jsonb(t) FROM "{table}" t WHERE "personId"=$1 FOR UPDATE"#);
        let current = tx
            .query(&sql, &[&id])
            .await?
            .iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>();
        let mut unique = BTreeSet::new();
        for raw in items(p, group) {
            let clean = shared::child(group, raw).ok_or("Invalid row")?;
            let key = keys
                .iter()
                .map(|k| clean[k].to_string())
                .collect::<Vec<_>>();
            if !unique.insert(key) {
                return Err(format!("Duplicate {group} in {}", get(p, "name")).into());
            }
            let mut matches = current
                .iter()
                .filter(|v| keys.iter().all(|k| v[k] == clean[k]));
            let old = matches.next().unwrap_or(&Value::Null);
            if matches.next().is_some() {
                return Err("Ambiguous stored detail".into());
            }
            let patch = desired(group, old, raw, full)?;
            if patch.as_object().unwrap().is_empty() {
                continue;
            }
            changed.push(group.into());
            if !apply {
                continue;
            }
            let person = id.ok_or("Missing owner")?;
            if old.is_null() {
                if shared::append(tx, person, table, &patch)
                    .await
                    .map_err(|e| e.to_string())?
                    != 1
                {
                    return Err("Unexpected record conflict".into());
                }
            } else {
                let row_id = i32::try_from(old["id"].as_i64().ok_or("Missing row ID")?)?;
                // Column names come from the typed validator, never directly from JSON.
                let cols = patch
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(|k| format!(r#""{k}"=d."{k}""#))
                    .collect::<Vec<_>>()
                    .join(",");
                let update = format!(
                    r#"UPDATE "{table}" t SET {cols} FROM jsonb_populate_record(NULL::"{table}",$1) d WHERE t.id=$2 AND t."personId"=$3"#
                );
                if tx.execute(&update, &[&patch, &row_id, &person]).await? != 1 {
                    return Err("Concurrent profile edit".into());
                }
            }
        }
    }
    Ok(changed)
}
fn scalar_changes(current: &Value, p: &Value, full: bool) -> Result<Value> {
    let mut clean = shared::base(p).map_err(|e| e.to_string())?;
    if !current.is_null() {
        clean.as_object_mut().unwrap().retain(|key, v| {
            let previous = &current[key];
            !matches!(key.as_str(), "name" | "slug")
                && !v.is_null()
                && (full || previous.is_null() || previous == "")
                && v != previous
                && !(v.is_number() && previous.is_number() && v.as_f64() == previous.as_f64())
        });
    }
    Ok(clean)
}
pub(super) async fn run(db: &mut Client, root: &Path, f: &Flags, full: bool) -> Result<Value> {
    let fallback = if full {
        "autopilot-full-profiles.json"
    } else {
        "autopilot.json"
    };
    let data = read(
        f.get("file")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("scripts/people/data").join(fallback)),
    )?;
    validate(&data, full)?;
    let apply = f.contains_key("apply");
    let tx = db.transaction().await?;
    if apply {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtext('people:autopilot'))",
            &[],
        )
        .await?;
    }
    let mut report = vec![];
    for entry in items(&data, "profiles") {
        let name = get(entry, "name");
        let p = &entry["profile"];
        let existing = tx
            .query_opt(
                r#"SELECT id,to_jsonb(p) FROM "Person" p WHERE name::text=$1 FOR UPDATE"#,
                &[&name],
            )
            .await?;
        let target = existing.as_ref().map(|r| r.get::<_, i32>(0));
        if full && target.is_none_or(|id| !(1275..=1328).contains(&id)) {
            return Err(format!("Unexpected expansion target {name}").into());
        }
        let current = existing.map(|r| r.get::<_, Value>(1)).unwrap_or_default();
        let mut scalar = scalar_changes(&current, p, full)?;
        let mut fields = scalar
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let mut id = target;
        if apply && !fields.is_empty() {
            if target.is_some() {
                scalar["name"] = json!(name);
                scalar["slug"] = current["slug"].clone();
            }
            let saved = shared::save_base(target, &tx, scalar)
                .await
                .map_err(|e| e.to_string())?;
            let after: Value = tx
                .query_one(
                    r#"SELECT to_jsonb(p) FROM "Person" p WHERE id=$1"#,
                    &[&saved],
                )
                .await?
                .get(0);
            if get(&after, "name") != name
                || !scalar_changes(&after, p, full)?
                    .as_object()
                    .unwrap()
                    .is_empty()
            {
                return Err(format!("Identity or field mismatch for {name}").into());
            }
            id = Some(saved);
        }
        fields.extend(children(&tx, id, p, full, apply).await?);
        fields.sort();
        fields.dedup();
        let action = if target.is_none() {
            "create"
        } else if fields.is_empty() {
            "unchanged"
        } else {
            "update"
        };
        if apply && action != "unchanged" {
            let saved = id.ok_or("Missing saved person")?;
            if !children(&tx, id, p, full, false).await?.is_empty() {
                return Err(format!("Detail readback mismatch for {name}").into());
            }
            shared::rebuild(&tx, saved)
                .await
                .map_err(|e| e.to_string())?;
            let page: String = tx
                .query_one(
                    r#"SELECT page FROM "PersonWiki" WHERE "personId"=$1"#,
                    &[&saved],
                )
                .await?
                .get(0);
            if !page.contains(name)
                || ["contributions", "earnings", "matters"]
                    .iter()
                    .flat_map(|g| items(p, g))
                    .any(|r| !page.contains(get(r, "sourceUrl")))
            {
                return Err(format!("Source verification failed on {name}").into());
            }
        }
        report.push(json!({"name":name,"id":id,"action":action,"fields":fields}));
    }
    tx.commit().await?;
    Ok(json!(report))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curated_inputs() -> Result<()> {
        for (file, full) in [
            ("autopilot.json", false),
            ("autopilot-full-profiles.json", true),
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../scripts/people/data")
                .join(file);
            if path.is_file() {
                validate(&read(path)?, full)?
            }
        }
        Ok(())
    }
    #[test]
    fn preserve_authored_details() -> Result<()> {
        let before = json!({"name":"A Name","office":"Retain"});
        assert_eq!(
            scalar_changes(&before, &json!({"name":"A Name","office":"Other"}), false)?,
            json!({})
        );
        let prior = json!({"note":"Prior note"});
        let row = json!({"topic":"other","note":"Next note"});
        let merged = desired("researchNotes", &prior, &row, false)?;
        assert_eq!(merged["note"], "Prior note\n\nNext note");
        assert_eq!(desired("researchNotes", &merged, &row, false)?, json!({}));
        Ok(())
    }
}
