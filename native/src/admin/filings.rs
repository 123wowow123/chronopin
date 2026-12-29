use super::*;
use crate::media::import::address;
use axum::routing::post;
#[path = "filings_values.rs"]
mod values;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/person-campaigns", post(import))
        .route("/api/admin/person-trades", post(import))
}
async fn import(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(body): Json<V>,
) -> Result<Json<V>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, user, false).await? {
        return Err(S::FORBIDDEN);
    }
    let campaign = uri.path().ends_with("campaigns");
    let (result, pending) = values::apply(&tx, campaign, &body, true).await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    for (ids, payload) in pending {
        super::push::send(&app, &ids, &payload).await;
    }
    Ok(Json(result))
}
