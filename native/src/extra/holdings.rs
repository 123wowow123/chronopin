use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

include!("holdings_input.rs");
type Catalog = HashMap<String, Vec<V>>;
static CATALOG: LazyLock<Option<Catalog>> = LazyLock::new(|| {
    let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
    let mut all = Catalog::new();
    for suffix in ["", "Primary", "Insiders", "Reported"] {
        let data = std::fs::read(format!(
            "{root}/src/server/data/personHoldings{suffix}.json"
        ))
        .ok()?;
        let profiles: V = serde_json::from_slice(&data).ok()?;
        for p in profiles["profiles"].as_array()? {
            all.entry(text(p, "name")?)
                .or_default()
                .extend(p["portfolios"].as_array()?.iter().cloned());
        }
    }
    Some(all)
});
pub(super) async fn profiles(app: &App, slug: &str) -> Result<(String, V)> {
    let row=rows(app,r#"SELECT p.name,h.portfolios FROM "Person" p LEFT JOIN "PersonHoldings" h ON h."personId"=p.id WHERE p.slug=$1"#,&[&slug]).await?.pop().ok_or(MISSING)?;
    let name = row["name"].as_str().ok_or(MISSING)?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let result = combine(
        data.get(name)
            .into_iter()
            .flatten()
            .chain(row["portfolios"].as_array().into_iter().flatten()),
    )?;
    Ok((name.to_owned(), json!(result)))
}
pub(super) async fn get(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let row=rows(&app,r#"SELECT p.name,h.portfolios FROM "Person" p LEFT JOIN "PersonHoldings" h ON h."personId"=p.id WHERE p.id=$1"#,&[&id]).await?.pop().ok_or(MISSING)?;
    let name = row["name"].as_str().ok_or(MISSING)?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let portfolios = combine(
        data.get(name)
            .into_iter()
            .flatten()
            .chain(row["portfolios"].as_array().into_iter().flatten()),
    )?;
    let tag = etag(&portfolios)?;
    Ok((
        [
            (header::CACHE_CONTROL, "no-cache".to_owned()),
            (header::ETAG, tag),
        ],
        Json(json!({"portfolios":portfolios})),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_override_catalog_and_keep_metadata() {
        let mut first = json!({"key":"test","scope":"fund","asOf":"2026-01-01","checkedAt":"2026-03-01","sourceUrl":"https://example.org/","name":"A","complete":true,"holdings":[{"symbol":"abc","name":"ABC","owner":"self"}]});
        let old = first.clone();
        first["name"] = "B".into();
        let result = combine([&old, &first].into_iter()).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "B");
        assert_eq!(result[0].holdings[0].symbol, "ABC");
        assert_eq!(result[0].holdings[0].owner.as_deref(), Some("self"));
        assert_eq!(result[0].holdings[0].currency, "USD");
    }
}
fn etag(value: &[Portfolio]) -> Result<String> {
    let raw = serde_json::to_vec(value).map_err(db_error)?;
    Ok(format!("\"{}\"", hex::encode(Sha256::digest(raw))))
}
pub(super) async fn save(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    super::admin(&tx, user).await?;
    let name: String = tx
        .query_opt(
            r#"SELECT name::text FROM "Person" WHERE id=$1 FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .try_get(0)
        .map_err(db_error)?;
    let expected = h
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .ok_or(S::PRECONDITION_REQUIRED)?;
    let additions = v["portfolios"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or(BAD)?
        .iter()
        .map(validate)
        .collect::<Result<Vec<_>>>()?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let stored: V = tx
        .query_opt(
            r#"SELECT portfolios FROM "PersonHoldings" WHERE "personId"=$1"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.try_get(0))
        .transpose()
        .map_err(db_error)?
        .unwrap_or_default();
    let mut next = combine(
        data.get(&name)
            .into_iter()
            .flatten()
            .chain(stored.as_array().into_iter().flatten()),
    )?;
    if etag(&next)? != expected {
        return Err(S::PRECONDITION_FAILED);
    }
    merge_checked(&mut next, additions)?;
    let value = serde_json::to_value(next).map_err(db_error)?;
    tx.execute(r#"INSERT INTO "PersonHoldings" ("personId",portfolios) VALUES ($1,$2) ON CONFLICT ("personId") DO UPDATE SET portfolios=excluded.portfolios,"utcUpdatedDateTime"=now()"#,&[&id,&value]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(&app).await;
    get(State(app), Path(id)).await
}
#[cfg(test)]
mod validation_tests {
    use super::*;
    #[test]
    fn complete_values_require_evidence() {
        let mut row = json!({"key":"abc","name":"Portfolio","sourceUrl":"https://example.invalid","scope":"fund","asOf":"2025-03-01","checkedAt":"2025-04-01","complete":true,"holdings":[{"symbol":"ABC","name":"Stock","marketValue":100}]});
        assert!(validate(&row).is_err());
        row["holdings"][0]["valueSourceUrl"] = "https://example.invalid/value".into();
        row["holdings"][0]["valuationDate"] = "2025-03-01".into();
        assert!(validate(&row).is_ok());
        row["undisclosedCount"] = 1.into();
        assert!(validate(&row).is_err());
    }
}
