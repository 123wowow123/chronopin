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
pub(super) fn check(kind: &str, v: &V, old: &V) -> super::Result<V> {
    collections::record(kind, v, old).map_err(|e| format!("Invalid {kind} record ({e})").into())
}
pub(super) async fn sales(tx: &Transaction<'_>, id: i32, v: &V) -> super::Result<()> {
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
