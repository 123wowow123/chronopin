use super::*;
use crate::extra::stocks;
use axum::http::Uri;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/merchants", post(change))
        .route("/api/pins/{id}/stocks", put(change))
        .route("/api/pins/{id}/product-name", put(change))
        .route("/api/pins/{id}/subthread", put(change))
}
fn text(v: &V, max: usize) -> Result<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= max)
        .ok_or(BAD)
}
async fn change(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    uri: Uri,
    Json(body): Json<V>,
) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, by, false).await?;
    let row=tx.query_opt(r#"SELECT "userId","parentId" IS NOT NULL FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    if !admin && row.get::<_, Option<i32>>(0) != Some(by) {
        return Err(DENIED);
    }
    let kind = uri.path().rsplit('/').next().ok_or(BAD)?;
    let result = match kind {
        "product-name" => {
            let name = match &body["productName"] {
                V::Null => None,
                V::String(s) => Some(
                    s.split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(200)
                        .collect::<String>(),
                )
                .filter(|s| !s.is_empty()),
                _ => return Err(BAD),
            };
            tx.execute(
                r#"UPDATE "Pin" SET "productName"=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
                &[&id, &name],
            )
            .await
            .map_err(write_error)?;
            json!({"pinId":id,"productName":name})
        }
        "subthread" => {
            let flag = body["subthread"].as_bool().ok_or(BAD)?;
            if flag && !row.get::<_, bool>(1) {
                return Err(BAD);
            }
            tx.execute(
                r#"UPDATE "Pin" SET subthread=$2 WHERE id=$1"#,
                &[&id, &flag],
            )
            .await
            .map_err(db_error)?;
            json!({"subthread":flag})
        }
        "merchants" => {
            let listings = body["merchants"]
                .as_array()
                .filter(|l| (1..=20).contains(&l.len()))
                .ok_or(BAD)?;
            let mut added = vec![];
            for m in listings {
                let label = text(&m["label"], 100)?;
                let link = text(&m["url"], 2000)?;
                if !http(link) || !link.to_ascii_lowercase().starts_with("https://") {
                    return Err(BAD);
                }
                let price = if m["price"].is_null() {
                    None
                } else {
                    Some(
                        m["price"]
                            .as_f64()
                            .filter(|v| (0.0..1e10).contains(v))
                            .ok_or(BAD)?,
                    )
                };
                if let Some(r)=tx.query_opt(r#"INSERT INTO "Merchant" ("pinId",label,url,price) SELECT $1,$2::text,$3::text,$4::float8 WHERE NOT EXISTS(SELECT 1 FROM "Merchant" WHERE "pinId"=$1 AND url=$3) RETURNING id"#,&[&id,&label,&link,&price]).await.map_err(write_error)?{
 added.push(json!({"id":r.get::<_,i32>(0),"label":label,"url":link,"price":price}));
 }
            }
            json!({"pinId":id,"skipped":listings.len()-added.len(),"added":added})
        }
        "stocks" => {
            let remove = body.get("remove").is_some();
            let symbol = stocks::normalize(
                body[if remove { "remove" } else { "add" }]
                    .as_str()
                    .ok_or(BAD)?,
            )
            .ok_or(BAD)?;
            if remove {
                if tx.execute(r#"UPDATE "PinTicker" SET "utcRemovedDateTime"=now() WHERE "pinId"=$1 AND symbol=$2 AND "utcRemovedDateTime" IS NULL"#,&[&id,&symbol]).await.map_err(db_error)?==0{return Err(MISSING)}
            } else {
                let relation = body["relation"].as_str().unwrap_or("related");
                if !matches!(relation, "company" | "related" | "supplier") {
                    return Err(BAD);
                }
                let note = body["note"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.chars().take(300).collect::<String>());
                if tx.query_one(r#"SELECT count(*) FROM "PinTicker" WHERE "pinId"=$1 AND "utcRemovedDateTime" IS NULL AND symbol<>$2"#,&[&id,&symbol]).await.map_err(db_error)?.get::<_,i64>(0)>=8{return Err(BAD)}
                let (class, quote) = stocks::identify(&symbol)
                    .await
                    .ok_or(S::UNPROCESSABLE_ENTITY)?;
                let name = quote["name"].as_str();
                tx.execute(r#"INSERT INTO "PinTicker" ("pinId",symbol,name,"assetClass",origin,relation,note) VALUES($1,$2,$3,$4,'manual',$5,$6) ON CONFLICT ("pinId",symbol) DO UPDATE SET "utcRemovedDateTime"=NULL,relation=excluded.relation,note=excluded.note,name=excluded.name,"assetClass"=excluded."assetClass""#,&[&id,&symbol,&name,&class,&relation,&note]).await.map_err(write_error)?;
            }
            V::Null
        }
        _ => return Err(MISSING),
    };
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    if kind == "stocks" {
        return crate::extra::pins::stock_history(State(app), Path(id)).await;
    }
    Ok(Json(result))
}
