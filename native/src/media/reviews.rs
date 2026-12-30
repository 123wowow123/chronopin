use super::*;
use axum::extract::{FromRequest, Query, Request};
use serde_json::json;
type Params = Query<HashMap<String, String>>;
fn item(query: &Params) -> Result<&str> {
    match query.get("item") {
        None => Ok(""),
        Some(s) if !s.trim().is_empty() && s.encode_utf16().count() <= 500 => Ok(s.trim()),
        _ => Err(BAD),
    }
}
pub(super) async fn remove_review(
    State(app): State<App>,
    h: HeaderMap,
    Path(pin): Path<i32>,
    query: Params,
) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    let menu = item(&query)?;
    let db = app.db().await?;
    db.query_opt(r#"WITH removed AS (UPDATE "PinReview" SET "utcDeletedDateTime"=now() WHERE "pinId"=$1 AND "userId"=$2 AND "menuItem"=$3 AND "utcDeletedDateTime" IS NULL RETURNING id),
 photos AS (UPDATE "PinPhoto" SET "utcDeletedDateTime"=now() WHERE "reviewId" IN (SELECT id FROM removed) AND "utcDeletedDateTime" IS NULL)
 SELECT id FROM removed"#,&[&pin,&id,&menu]).await.map_err(db_error)?.ok_or(MISSING)?;
    Ok(S::NO_CONTENT)
}
async fn input(req: Request) -> Result<(V, Vec<(Option<String>, Media)>)> {
    let mut pictures = Vec::new();
    if !req
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.starts_with("multipart/form-data"))
    {
        return Ok((
            Json::<V>::from_request(req, &()).await.map_err(|_| BAD)?.0,
            pictures,
        ));
    }
    let mut form = Multipart::from_request(req, &()).await.map_err(|_| BAD)?;
    let mut body = json!({});
    let mut nonce = None;
    let mut tokens = std::collections::HashSet::new();
    while let Some(f) = form.next_field().await.map_err(|_| BAD)? {
        match f.name().unwrap_or("") {
            "uploadId" => {
                let value = f.text().await.map_err(|_| BAD)?;
                upload_key(&value)?;
                if nonce.is_some() || !tokens.insert(value.clone()) {
                    return Err(BAD);
                }
                nonce = Some(value);
            }
            "photos" => {
                if pictures.len() >= 5 {
                    return Err(BAD);
                }
                let mime = f.content_type().unwrap_or_default().to_owned();
                let data = f.bytes().await.map_err(|_| BAD)?;
                if !photo_mime(&mime, &data) {
                    return Err(BAD);
                }
                if data.len() > 15 * MB {
                    return Err(LARGE);
                }
                pictures.push((
                    nonce.take(),
                    tokio::task::spawn_blocking(move || image_data(data.to_vec(), "photo"))
                        .await
                        .map_err(|_| BAD)??,
                ));
            }
            "stars" => {
                body["stars"] = json!(
                    f.text()
                        .await
                        .map_err(|_| BAD)?
                        .parse::<i16>()
                        .map_err(|_| BAD)?
                )
            }
            "comment" => body["comment"] = json!(f.text().await.map_err(|_| BAD)?),
            "removePhotoIds" => {
                body["removePhotoIds"] =
                    serde_json::from_str(&f.text().await.map_err(|_| BAD)?).map_err(|_| BAD)?
            }
            _ => {}
        }
    }
    if nonce.is_some() {
        return Err(BAD);
    }
    Ok((body, pictures))
}
pub(super) async fn save(
    State(app): State<App>,
    Path(pin): Path<i32>,
    query: Params,
    req: Request,
) -> Result<Response> {
    let id = actor(&app, req.headers(), true).await?;
    let menu = item(&query)?;
    let _permit = SLOTS.try_acquire().map_err(|_| OFF)?;
    let (v, pictures) = input(req).await?;
    let stars = v["stars"]
        .as_i64()
        .filter(|n| (1..=5).contains(n))
        .ok_or(BAD)? as i16;
    let comment = v["comment"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if (!v["comment"].is_null() && !v["comment"].is_string())
        || comment.is_some_and(|s| s.encode_utf16().count() > 1000 || s.contains('\0'))
    {
        return Err(BAD);
    }
    let mut removed = Vec::new();
    if let Some(x) = v.get("removePhotoIds") {
        for n in x.as_array().ok_or(BAD)? {
            let n = n
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or(BAD)?;
            if removed.len() >= 5 || removed.contains(&n) {
                return Err(BAD);
            }
            removed.push(n);
        }
    }
    let mut db = app.db().await?;
    let mut stored: Vec<String> = vec![];
    let outcome=async{
 let tx=db.transaction().await.map_err(db_error)?;
 let admin=rights(&tx,id,true).await?;
 let source=tx.query_opt(r#"SELECT "sourceUrl" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&pin]).await.map_err(db_error)?.ok_or(MISSING)?.get::<_,Option<String>>(0);
 if !menu.is_empty(){
 let key=source.as_deref().map(crate::admin_reads::source_key).ok_or(BAD)?;
 tx.query_opt(r#"WITH menus AS (SELECT profile->'menu'->'menus' AS list FROM "RestaurantContent" WHERE enabled AND "sourceKey"=$1 UNION ALL SELECT profile->'menus' FROM "RestaurantSpecialVenue" WHERE enabled AND "sourceKey"=$1)
 SELECT 1 FROM menus,jsonb_array_elements(list) m,jsonb_array_elements(m->'items') i WHERE trim(i->>'name')=$2 LIMIT 1"#,&[&key,&menu]).await.map_err(db_error)?.ok_or(BAD)?;
 }
 tx.query_one("SELECT pg_advisory_xact_lock(4490,$1)",&[&id]).await.map_err(db_error)?;
 let review:i32=tx.query_one(r#"INSERT INTO "PinReview"("pinId","userId",stars,comment,"menuItem") VALUES($1,$2,$3,$4,$5) ON CONFLICT ("pinId","userId","menuItem") WHERE "utcDeletedDateTime" IS NULL DO UPDATE SET stars=excluded.stars,comment=excluded.comment,"utcUpdatedDateTime"=now() RETURNING id"#,&[&pin,&id,&stars,&comment,&menu]).await.map_err(db_error)?.get(0);
 if !removed.is_empty(){
    // A previous PUT may have removed these photos before its reply was
    // lost. Accept retries only when all IDs belong to this same review.
    let owned:i64=tx.query_one(r#"SELECT count(*) FROM "PinPhoto" WHERE "reviewId"=$1 AND "userId"=$2 AND id=ANY($3)"#,&[&review,&id,&removed]).await.map_err(db_error)?.get(0);
    if owned!=removed.len() as i64{return Err(BAD)}
    tx.execute(r#"UPDATE "PinPhoto" SET "utcDeletedDateTime"=now() WHERE "reviewId"=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL AND id=ANY($3)"#,&[&review,&id,&removed]).await.map_err(db_error)?;
 }
 let mut new_photos=Vec::new();
 for (token,pic) in pictures{
    if let Some(value)=token.as_deref()&&previous_photo(&tx,id,pin,Some(review),value).await?.is_some(){continue}
    new_photos.push((token,pic));
 }
 if !new_photos.is_empty()&&!admin&&tx.query_one(r#"SELECT count(*) FROM "PinPhoto" WHERE "userId"=$1 AND "utcCreatedDateTime">now()-interval '1 day'"#,&[&id]).await.map_err(db_error)?.get::<_,i64>(0)+new_photos.len() as i64>20{return Err(S::TOO_MANY_REQUESTS)}
 let count:i64=tx.query_one(r#"SELECT count(*) FROM "PinPhoto" WHERE "reviewId"=$1 AND "utcDeletedDateTime" IS NULL"#,&[&review]).await.map_err(db_error)?.get(0);
 if count+new_photos.len() as i64>5{return Err(BAD)}
 for (token,pic) in new_photos{
 let name=photo_name(id,token.as_deref(),pic.ext)?;
 let mut opts=PutOptions::default();
 opts.attributes.insert(Attribute::ContentType,pic.mime.into());
 store()?.put_opts(&key(&name),pic.bytes.into(),opts).await.map_err(|_|OFF)?;
 stored.push(name.clone());
 tx.execute(r#"INSERT INTO "PinPhoto"("pinId","userId","reviewId","blobName",width,height,caption,stars) VALUES($1,$2,$3,$4,$5,$6,nullif($7::text,''),$8)"#,&[&pin,&id,&review,&name,&pic.w,&pic.h,&menu,&stars]).await.map_err(db_error)?;
 }
 let sql=format!("SELECT row_to_json(r) FROM ({}) r WHERE mine",crate::api::public::REVIEWS);
 let row:V=tx.query_one(&sql,&[&pin,&id,&menu]).await.map_err(db_error)?.get(0);
 let summary:V=tx.query_one(r#"SELECT json_build_object('average',round(avg(stars)::numeric,1)::float,'count',count(*)) FROM "PinReview" WHERE "pinId"=$1 AND "menuItem"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&pin,&menu]).await.map_err(db_error)?.get(0);
 tx.commit().await.map_err(db_error)?;
 Ok(Json(json!({"review":row,"summary":summary})).into_response())
 }.await;
    if outcome.is_err() {
        for name in stored {
            discard(&name).await
        }
    }
    outcome
}
