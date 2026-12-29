use axum::http::StatusCode as S;
use serde_json::{Value as V, json};
use tokio_postgres::Transaction;
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
fn db_error(e: tokio_postgres::Error) -> S {
    eprintln!("{e}");
    S::SERVICE_UNAVAILABLE
}
fn write_error(e: tokio_postgres::Error) -> S {
    db_error(e)
}
#[allow(dead_code)]
#[path = "../../../author/collections.rs"]
mod collections;
#[allow(dead_code)]
#[path = "../../../author/rubric_values.rs"]
mod rubrics;
pub(crate) fn check(kind: &str, v: &V, old: &V) -> super::Result<V> {
    collections::record(kind, v, old).map_err(|e| format!("Invalid {kind} record ({e})").into())
}
pub(crate) async fn sales(tx: &Transaction<'_>, id: i32, v: &V) -> super::Result<()> {
    collections::replace(
        tx,
        id,
        ("sales", "PinSales", "figures"),
        &json!({"figures":v}),
    )
    .await
    .map_err(|e| format!("Sales for {id}: {e}"))?;
    Ok(())
}
pub(crate) fn review_table(table: &str) -> super::Result<rubrics::Spec> {
    rubrics::SPECS
        .iter()
        .copied()
        .find(|s| s.1 == table && s.0 != "game-performance")
        .ok_or("Unknown review table".into())
}
pub(crate) fn reviews(v: &V, old: &V, critic: bool) -> super::Result<V> {
    rubrics::reviews(v, old, critic).map_err(|_| "Invalid reviews".into())
}
pub(crate) async fn taste(tx: &Transaction<'_>, n: i32, raw: &V) -> super::Result<()> {
    let mut data = raw.clone();
    if let Some(v) = raw["scores"].as_object() {
        for (k, x) in v {
            data[k] = x.clone();
        }
    }
    data["source"] = json!("session");
    let spec = review_table("PinTaste")?;
    let old = tx
        .query_opt(
            r#"SELECT to_jsonb(t) FROM "PinTaste" t WHERE "pinId"=$1 FOR UPDATE"#,
            &[&n],
        )
        .await?
        .map(|r| r.get::<_, V>(0))
        .unwrap_or_default();
    if old["source"] == "hand" {
        return Ok(());
    }
    let validated =
        rubrics::validate(spec, &data, &old).map_err(|_| format!("Invalid taste data on {n}"))?;
    super::super::rubrics::store(tx, "PinTaste", n, validated).await?;
    Ok(())
}

pub(crate) async fn contenders(tx: &Transaction<'_>, id: i32, rows: &V) -> super::Result<u64> {
    let saved = collections::replace(tx, id, ("candidates", "PinCandidate", ""), rows)
        .await
        .map_err(|e| format!("Invalid market candidates {e}"))?;
    Ok(saved.len() as u64)
}

#[path = "../../../author/measurements.rs"]
#[allow(dead_code)]
mod measurements;
pub(crate) fn training(v: &V) -> super::Result<V> {
    measurements::validate("model-training", v).map_err(|_| "Invalid model measurements".into())
}
pub(crate) fn rubric(table: &str, v: &V, old: &V) -> super::Result<V> {
    rubrics::validate(review_table(table)?, v, old)
        .map_err(|_| "Invalid or protected rubric".into())
}
pub(crate) async fn competitors(tx: &Transaction<'_>, id: i32, v: &V) -> super::Result<Vec<V>> {
    collections::replace(tx, id, ("competitors", "PinCompetitor", ""), v)
        .await
        .map_err(|_| "Invalid competitors".into())
}
