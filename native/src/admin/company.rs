use super::*;
use axum::{extract::Path, routing::put};
const BAD: S = S::BAD_REQUEST;
const MISSING: S = S::NOT_FOUND;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/industry-forecasts", put(industry))
        .route("/api/admin/company-segments", put(segments))
        .route("/api/companies/{id}/executives", put(company))
        .route("/api/companies/{id}/parent", put(company))
}
mod forecasts {
    use chrono::NaiveDate;
    use serde_json::{Value, json};
    use std::collections::BTreeSet;
    use tokio_postgres::Transaction;
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
    include!("../industry_shared.rs");
    pub(super) fn compare(prev: &Value, next: &Value) -> bool {
        check_change(prev, next).is_ok()
    }
}
async fn industry(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, id, false).await? {
        return Err(S::FORBIDDEN);
    }
    let saved = if v["snapshot"].is_array() && v.as_object().is_some_and(|o| o.len() == 2) {
        let slug = v["slug"].as_str().ok_or(BAD)?;
        let Some(row) = tx
            .query_opt(
                r#"SELECT snapshot FROM "IndustryForecast" WHERE slug=$1 FOR UPDATE"#,
                &[&slug],
            )
            .await
            .map_err(db_error)?
        else {
            return Ok(Json(json!({"saved":false})));
        };
        let prev = row.get::<_, Option<V>>(0).unwrap_or(json!([]));
        if !forecasts::compare(&prev, &v["snapshot"]) {
            return Err(BAD);
        }
        tx.execute(
            r#"UPDATE "IndustryForecast" SET snapshot=$2,"checkedAt"=now() WHERE slug=$1"#,
            &[&slug, &v["snapshot"]],
        )
        .await
        .map_err(db_error)?
            == 1
    } else {
        forecasts::save(&tx, &v, None, false)
            .await
            .map_err(|_| BAD)?;
        true
    };
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"saved":saved})))
}
#[path = "company_values.rs"]
mod values;
use values::required;
async fn segments(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    let name = required(&v["company"])?;
    let id: i32 = tx
        .query_opt(
            r#"SELECT id FROM "Company" WHERE name=$1::text::citext FOR UPDATE"#,
            &[&name],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0);
    let mut rows = vec![];
    for raw in v["rows"].as_array().ok_or(BAD)? {
        let day = raw["periodEnd"]
            .as_str()
            .filter(|s| s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok())
            .ok_or(BAD)?;
        let pin = raw["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(BAD)?;
        tx.query_opt(r#"SELECT id FROM "Pin" WHERE id=$1 AND "companyId"=$2 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&pin,&id]).await.map_err(db_error)?.ok_or(BAD)?;
        rows.push(json!({"period":required(&raw["period"])?,"periodEnd":day,"amountBillions":raw["amountBillions"].as_f64().ok_or(BAD)?,"segment":required(&raw["segment"])?,"pinId":pin,"companyId":id}));
    }
    tx.execute(
        r#"DELETE FROM "CompanySegmentRevenue" WHERE "companyId"=$1"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    tx.execute(r#"INSERT INTO "CompanySegmentRevenue" SELECT * FROM jsonb_populate_recordset(NULL::"CompanySegmentRevenue",$1)"#,&[&json!(rows)]).await.map_err(|_|BAD)?;
    let list = tx
        .query(
            &format!(
                "SELECT row_to_json(r) FROM ({}) r",
                crate::admin_reads::SEGMENTS
            ),
            &[&id],
        )
        .await
        .map_err(db_error)?
        .iter()
        .map(|r| r.get::<_, V>(0))
        .collect::<Vec<_>>();
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"rows":list})))
}
async fn company(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
    Json(b): Json<V>,
) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    let reply = values::save(&tx, id, uri.path().ends_with("/parent"), &b).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(reply))
}
