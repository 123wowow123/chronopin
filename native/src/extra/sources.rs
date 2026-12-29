use super::*;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Duration};
use tokio_postgres::Transaction;
pub(super) mod refresh;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/sources", get(view).post(refresh::run))
        .route("/api/pins/{id}/okf", get(export))
}
use crate::pages::{pin_path, wiki_key};
include!("../bin/jobs/sources/bundle.rs");
const LINT: &str = r#"SELECT row_to_json(r) FROM (SELECT id,"check",severity,"pinId","sourceId",path,message,detail,"utcCreatedDateTime" FROM "OkfLintFinding"
 WHERE "pinId"=$1 OR "sourceId" IN (SELECT "sourceId" FROM "PinSource" WHERE "pinId"=$1 AND "utcRemovedDateTime" IS NULL)
 ORDER BY CASE severity WHEN 'error' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END,id) r"#;
async fn snapshot(app: &App, uid: i32, id: i32) -> Result<V> {
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, uid).await?;
    tx.query_opt(r#"SELECT 1 FROM "Pin" WHERE id=$1"#, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    let mut links = load(&tx, id).await?;
    for v in &mut links {
        if let Some(o) = v.as_object_mut() {
            o.remove("sourceModifiedDate");
            o.remove("generatedBy");
        }
    }
    let mut lint = vec![];
    for r in tx.query(LINT, &[&id]).await.map_err(db_error)? {
        let mut v = r.try_get::<_, V>(0).map_err(db_error)?;
        timestamp(&mut v, "utcCreatedDateTime");
        lint.push(v);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(json!({"pinId":id,"summaryStale":stale(&links),"lintFindings":lint,"sources":links}))
}
async fn view(State(app): State<App>, Path(id): Path<i32>, h: HeaderMap) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    Ok(private(snapshot(&app, uid, id).await?))
}
async fn export(
    State(app): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, uid).await?;
    let pin = tx
        .query_opt(PIN, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .try_get::<_, V>(0)
        .map_err(db_error)?;
    let mut links = load(&tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    links.retain(|row| row["removed"] != true);
    if links.is_empty() {
        return Err(MISSING);
    }
    let files = build(&pin, &links, &app.origin);
    if let Some(path) = q.get("path").filter(|s| !s.is_empty()) {
        let body = files
            .get(path.strip_prefix('/').unwrap_or(path))
            .ok_or(MISSING)?
            .clone();
        return Ok((
            PRIVATE,
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            body,
        )
            .into_response());
    }
    Ok(private(json!({"okf_version":"0.2","files":files})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_export_uses_only_supplied_pages() {
        let p = json!({"id":8,"title":"Test","tags":[{"name":"News"}],"longFormSummary":"One<cite data-ref=\"https://example.invalid/x\"></cite>"});
        let rows = [
            json!({"id":4,"role":"source","url":"https://example.invalid/x","wiki":{"title":"Example","body":"Fact","children":[{"title":"Child","body":"Detail"}]}}),
        ];
        let files = build(&p, &rows, "https://example.invalid");
        assert!(files["pins/8-test.md"].contains("[^source-4]"));
        assert!(files["sources/4-example/1-child.md"].contains("Detail"));
        assert!(files.contains_key("tags/news.md"));
    }
}
