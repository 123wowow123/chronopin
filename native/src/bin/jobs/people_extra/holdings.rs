use super::*;
use sha2::{Digest, Sha256};
mod input {
    use axum::http::StatusCode as S;
    use chrono::{NaiveDate, Utc};
    use serde::Serialize;
    use serde_json::Value as V;
    use std::collections::{HashMap, HashSet};
    type Result<T> = std::result::Result<T, S>;
    const BAD: S = S::BAD_REQUEST;
    include!("../../../extra/holdings_input.rs");
    pub(super) fn merge(current: &[V], changes: &[V]) -> Result<V> {
        check(changes.len() <= 100)?;
        let mut old = combine(current.iter())?;
        let entries = changes.iter().map(validate).collect::<Result<Vec<_>>>()?;
        merge_checked(&mut old, entries)?;
        serde_json::to_value(old).map_err(|_| BAD)
    }
}
fn refresh(root: &Path, dir: &Path, day: chrono::NaiveDate) -> Result<Value> {
    let people = read(root.join("scripts/people/data/autopilot.json"))?;
    let mut sources = BTreeMap::new();
    let mut profiles = vec![];
    let pattern = regex::Regex::new(r"^https://start\.joinautopilot\.com/strategies/[a-z0-9-]+$")?;
    let key_pattern = regex::Regex::new(r"^autopilot-[0-9]+$")?;
    for p in items(&people, "profiles") {
        let mut portfolios = vec![];
        for c in items(&p["profile"], "contributions") {
            let key = get(c, "reference");
            if !key_pattern.is_match(key) {
                continue;
            }
            let url = get(c, "sourceUrl");
            if !pattern.is_match(url) {
                return Err("Unrecognized strategy origin".into());
            }
            let raw = fs::read(dir.join(format!("{key}.json")))?;
            let data: Value = serde_json::from_slice(&raw)?;
            let parts = data["portfolioKey"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| data["portfolioKey"].to_string());
            if key != format!("autopilot-{parts}")
                || !data["holdings"].is_array()
                || !data["performance"].is_object()
            {
                return Err(format!("Invalid strategy {key}").into());
            }
            let positions=items(&data,"holdings").iter().map(|h|json!({"symbol":h["symbol"],"name":h["name"],"weightPercent":h["weight_pct"],"currency":"USD","side":"long"})).collect::<Vec<_>>();
            let link = format!("{url}.json");
            sources.insert(
                key.to_owned(),
                json!({"url":link,"sha256":hex::encode(Sha256::digest(raw))}),
            );
            let perf = &data["performance"];
            portfolios.push(json!({"key":key,"name":data["name"],"scope":"strategy","asOf":data["holdings_as_of"],"checkedAt":day,
 "sourceUrl":url,"sourceDataUrl":link,"complete":data["other_holdings_count"].as_f64()==Some(0.)&&data["other_weight_pct"].as_f64()==Some(0.),
 "undisclosedCount":data["other_holdings_count"],"undisclosedWeightPercent":data["other_weight_pct"],"holdings":positions,
 "performance":{"asOf":data["as_of"],"startDate":data["start"],"monthly":perf["monthly"],"ytd":perf["ytd"],"oneYear":perf["oneYear"],"allTime":perf["allTime"],"disclosure":data["performanceDisclosure"]}}));
        }
        if !portfolios.is_empty() {
            let portfolios = input::merge(&[], &portfolios)
                .map_err(|s| format!("Rejected holdings for {}: {s}", get(p, "name")))?;
            profiles.push(json!({"name":p["name"],"portfolios":portfolios}));
        }
    }
    if profiles.is_empty() {
        return Err("No reviewed strategy records".into());
    }
    Ok(
        json!({"checkedAt":day,"profiles":profiles,"sourceAudit":sources.into_values().collect::<Vec<_>>(),"disclosure":"Public strategy holdings and client returns may be partial and do not establish personal holdings or personal returns."}),
    )
}
pub(super) fn prepare(root: &Path, f: &Flags) -> Result<Value> {
    let dir = f.get("refresh-dir").ok_or("Provide --refresh-dir")?;
    if f.contains_key("file") || f.contains_key("apply") {
        return Err("Refresh and review a catalog before applying it".into());
    }
    let day = f
        .get("date")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    refresh(root, Path::new(dir), day)
}
pub(super) async fn run(db: &mut Client, root: &Path, f: &Flags) -> Result<Value> {
    let file = f
        .get("file")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("src/server/data/personHoldings.json"));
    let catalog = read(file)?;
    let mut base = BTreeMap::<String, Vec<Value>>::new();
    for suffix in ["", "Primary", "Insiders", "Reported"] {
        let source = root.join(format!("src/server/data/personHoldings{suffix}.json"));
        if !source.try_exists()? {
            continue;
        }
        for p in items(&read(source)?, "profiles") {
            base.entry(get(p, "name").to_owned())
                .or_default()
                .extend(items(p, "portfolios").iter().cloned());
        }
    }
    let mut seen = BTreeSet::new();
    let tx = db.transaction().await?;
    let mut result = vec![];
    for p in items(&catalog, "profiles") {
        let name = get(p, "name");
        if name.is_empty() || !seen.insert(name) || items(p, "portfolios").is_empty() {
            return Err(format!("Invalid or duplicate profile {name}").into());
        }
        let id: i32 = tx
            .query_opt(
                r#"SELECT id FROM "Person" WHERE name::text=$1 FOR UPDATE"#,
                &[&name],
            )
            .await?
            .ok_or_else(|| format!("Unmatched profile {name}"))?
            .get(0);
        let old: Value = tx
            .query_opt(
                r#"SELECT portfolios FROM "PersonHoldings" WHERE "personId"=$1 FOR UPDATE"#,
                &[&id],
            )
            .await?
            .map(|r| r.get(0))
            .unwrap_or_else(|| json!([]));
        let mut combined = base.remove(name).unwrap_or_default();
        combined.extend(
            old.as_array()
                .ok_or("Invalid stored holdings")?
                .iter()
                .cloned(),
        );
        let current = combined.as_slice();
        let before = input::merge(current, &[]).map_err(|s| s.to_string())?;
        let proposed =
            input::merge(current, items(p, "portfolios")).map_err(|s| format!("{name}: {s}"))?;
        let next = input::merge(proposed.as_array().unwrap(), &[]).map_err(|s| s.to_string())?;
        if before != next && f.contains_key("apply") {
            let saved:Value=tx.query_one(r#"INSERT INTO "PersonHoldings" ("personId",portfolios) VALUES ($1,$2) ON CONFLICT ("personId") DO UPDATE SET portfolios=excluded.portfolios,"utcUpdatedDateTime"=now() RETURNING portfolios"#,&[&id,&next]).await?.get(0);
            if saved != next {
                return Err(format!("Readback mismatch for {name}").into());
            }
        }
        result
            .push(json!({"id":id,"name":name,"changed":before!=next,"before":before,"after":next}));
    }
    if result.is_empty() {
        return Err("Empty holdings catalog".into());
    }
    tx.commit().await?;
    Ok(json!(result))
}
#[test]
fn older_data_is_rejected() {
    let row = json!({"name":"Example","key":"abc","scope":"strategy","sourceUrl":"https://example.org/","checkedAt":"2025-04-01","asOf":"2025-03-01","complete":false,"holdings":[]});
    let mut old = row.clone();
    old["asOf"] = json!("2025-02-01");
    assert!(input::merge(&[row], &[old]).is_err());
}
#[test]
fn reviewed_catalogs() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/server/data");
    for suffix in ["", "Primary", "Insiders", "Reported"] {
        let path = root.join(format!("personHoldings{suffix}.json"));
        if !path.is_file() {
            continue;
        }
        let data = read(path)?;
        for p in items(&data, "profiles") {
            input::merge(&[], items(p, "portfolios"))
                .map_err(|s| format!("{}: {s}", get(p, "name")))?;
        }
    }
    Ok(())
}
