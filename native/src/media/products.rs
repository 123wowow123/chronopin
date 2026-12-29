use super::*;
use axum::{extract::Query, routing::get};
use serde_json::json;
pub(super) fn routes() -> Router<App> {
    Router::new().route("/api/products/pictures", get(needing).put(update))
}
fn https(v: &V) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| {
        s.len() <= 4000
            && url::Url::parse(s).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
            })
    })
}
async fn needing(
    State(app): State<App>,
    h: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Vec<V>>> {
    actor(&app, &h, false).await?;
    let company = params
        .get("companyId")
        .map(|s| s.parse::<i32>().ok().filter(|n| *n > 0).ok_or(BAD))
        .transpose()?;
    let retry = params.get("retry").is_some_and(|s| s == "1");
    let db = app.pool.get().await.map_err(db_error)?;
    let sql = format!(
        "SELECT row_to_json(r) FROM ({}) r",
        include_str!("needing.sql")
    );
    Ok(Json(
        db.query(&sql, &[&company, &retry])
            .await
            .map_err(db_error)?
            .iter()
            .map(|r| r.get(0))
            .collect(),
    ))
}
async fn update(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let id = actor(&app, &h, true).await?;
    let rows = v.as_array().filter(|a| a.len() <= 200).ok_or(BAD)?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, id, false).await?;
    let mut refused = vec![];
    let mut saved = 0;
    for r in rows {
        let company = r["companyId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(0);
        let product = r["product"]
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .take(80)
            .collect::<String>();
        let picture = https(&r["pictureUrl"]);
        if company < 1 || product.is_empty() || !r["pictureUrl"].is_null() && picture.is_none() {
            refused.push(
                json!({"companyId":r["companyId"],"product":r["product"],"reason":"invalid"}),
            );
            continue;
        }
        if !admin
            && tx
                .query_opt(include_str!("owner.sql"), &[&id, &company, &product])
                .await
                .map_err(db_error)?
                .is_none()
        {
            refused
                .push(json!({"companyId":company,"product":product,"reason":"not your product"}));
            continue;
        }
        let source = r["source"]
            .as_str()
            .filter(|s| matches!(*s, "wikipedia" | "google" | "hand"));
        tx.execute(
            include_str!("set.sql"),
            &[&company, &product, &picture, &source, &https(&r["pageUrl"])],
        )
        .await
        .map_err(db_error)?;
        saved += 1;
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"saved":saved,"refused":refused})))
}
