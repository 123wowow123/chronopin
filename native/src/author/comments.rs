use super::*;
use axum::{http::Uri, routing::delete};
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/comment", post(create))
        .route("/api/pins/{id}/comment/{comment}", delete(remove_comment))
        .route("/api/pins/{id}/comment/{comment}/reaction", put(action))
        .route("/api/pins/{id}/comment/{comment}/report", post(action))
        .route("/api/admin/comment-reports/{id}", delete(dismiss))
        .route("/api/admin/photo-reports/{id}", delete(dismiss))
        .route("/api/admin/message-reports/{id}", delete(dismiss))
}
async fn blocked(tx: &Transaction<'_>, actor: i32, target: Option<i32>) -> Result<bool> {
    let Some(other) = target else {
        return Ok(false);
    };
    Ok(tx.query_one(r#"SELECT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,$2),($2,$1)))"#,&[&actor,&other]).await.map_err(db_error)?.get(0))
}
async fn create(
    State(app): State<App>,
    h: HeaderMap,
    Path(pin): Path<i32>,
    Json(body): Json<V>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let text = body["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .ok_or(BAD)?;
    let parent = if body["parentCommentId"].is_null() {
        None
    } else {
        Some(
            body["parentCommentId"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or(BAD)?,
        )
    };
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    rights(&tx, id, true).await?;
    let owner = tx
        .query_opt(
            r#"SELECT "userId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,
            &[&pin],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get::<_, Option<i32>>(0);
    let mut cursor = parent;
    let mut reply = None;
    for depth in 0..2 {
        let Some(p) = cursor else { break };
        let row=tx.query_opt(r#"SELECT "userId","parentCommentId" FROM "Comment" WHERE id=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&p,&pin]).await.map_err(db_error)?.ok_or(MISSING)?;
        if depth == 0 {
            reply = row.get(0)
        }
        cursor = row.get(1);
    }
    if cursor.is_some() {
        return Err(BAD);
    }
    if blocked(&tx, id, owner).await? || blocked(&tx, id, reply).await? {
        return Err(DENIED);
    }
    let row=tx.query_one(r#"INSERT INTO "Comment" ("userId","pinId","parentCommentId",text,"utcCreatedDateTime","utcUpdatedDateTime") VALUES ($1,$2,$3,$4,now(),now()) RETURNING id,to_jsonb("Comment")"#,&[&id,&pin,&parent,&text]).await.map_err(write_error)?;
    let cid: i32 = row.get(0);
    for (recipient, kind) in [
        (reply, "reply"),
        (owner.filter(|_| owner != reply), "comment"),
    ] {
        if let Some(to) = recipient.filter(|n| *n != id) {
            tx.execute(r#"INSERT INTO "Notification" ("userId","actorId",type,"pinId","commentId") VALUES($1,$2,$3,$4,$5)"#,&[&to,&id,&kind,&pin,&cid]).await.map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(answer(S::CREATED, row.get(1)))
}
async fn remove_comment(
    State(app): State<App>,
    h: HeaderMap,
    Path((pin, cid)): Path<(i32, i32)>,
) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, id, false).await?;
    let author=tx.query_opt(r#"SELECT "userId" FROM "Comment" WHERE id=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&cid,&pin]).await.map_err(db_error)?.ok_or(MISSING)?.get::<_,Option<i32>>(0);
    if !admin && author != Some(id) {
        return Err(DENIED);
    }
    tx.execute(
        r#"UPDATE "Comment" SET "utcDeletedDateTime"=now() WHERE id=$1"#,
        &[&cid],
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(S::NO_CONTENT)
}
async fn action(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    Path((pin, cid)): Path<(i32, i32)>,
    Json(body): Json<V>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let author=tx.query_opt(r#"SELECT "userId" FROM "Comment" WHERE id=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&cid,&pin]).await.map_err(db_error)?.ok_or(MISSING)?.get::<_,Option<i32>>(0);
    if method == Method::POST {
        let reason = body["reason"]
            .as_str()
            .filter(|s| matches!(*s, "spam" | "harassment" | "misleading" | "other"))
            .ok_or(BAD)?;
        tx.execute(r#"INSERT INTO "CommentReport"("commentId","userId",reason) VALUES($1,$2,$3) ON CONFLICT ("commentId","userId") DO UPDATE SET reason=excluded.reason,"utcCreatedDateTime"=now(),"utcDismissedDateTime"=NULL,"dismissedByUserId"=NULL"#,&[&cid,&id,&reason]).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        return Ok(answer(S::CREATED, json!({"reported":true})));
    }
    let reaction = body.get("reaction").ok_or(BAD)?;
    if reaction.is_null() {
        tx.execute(
            r#"DELETE FROM "CommentReaction" WHERE "commentId"=$1 AND "userId"=$2"#,
            &[&cid, &id],
        )
        .await
        .map_err(db_error)?;
    } else {
        let name = reaction
            .as_str()
            .filter(|s| matches!(*s, "like" | "love" | "haha" | "wow" | "sad" | "angry"))
            .ok_or(BAD)?;
        if blocked(&tx, id, author).await? {
            return Err(DENIED);
        }
        tx.execute(r#"INSERT INTO "CommentReaction"("commentId","userId",reaction) VALUES($1,$2,$3) ON CONFLICT ("commentId","userId") DO UPDATE SET reaction=excluded.reaction,"utcUpdatedDateTime"=now()"#,&[&cid,&id,&name]).await.map_err(db_error)?;
    }
    let counts=tx.query_one(r#"SELECT coalesce(json_object_agg(reaction,n),'{}') FROM (SELECT reaction,count(*) n FROM "CommentReaction" WHERE "commentId"=$1 GROUP BY reaction) r"#,&[&cid]).await.map_err(db_error)?.get::<_,V>(0);
    tx.commit().await.map_err(db_error)?;
    Ok(answer(
        S::OK,
        json!({"commentId":cid,"reactions":counts,"myReaction":reaction}),
    ))
}
async fn dismiss(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(key): Path<i32>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !rights(&tx, id, false).await? {
        return Err(DENIED);
    }
    let out = if uri.path().contains("/photo-reports/") {
        let pin:i32=tx.query_opt(r#"UPDATE "PinPhoto" SET status='visible' WHERE id=$1 AND "utcDeletedDateTime" IS NULL RETURNING "pinId""#,&[&key]).await.map_err(db_error)?.ok_or(MISSING)?.get(0);
        tx.execute(r#"UPDATE "PinPhotoFlag" SET "utcResolvedDateTime"=now() WHERE "photoId"=$1 AND "utcResolvedDateTime" IS NULL"#,&[&key]).await.map_err(db_error)?;
        json!({"dismissed":true,"pinId":pin})
    } else {
        let sql = if uri.path().contains("/comment-reports/") {
            r#"UPDATE "CommentReport" SET "utcDismissedDateTime"=now(),"dismissedByUserId"=$2 WHERE "commentId"=$1 AND "utcDismissedDateTime" IS NULL"#
        } else {
            r#"UPDATE "MessageReport" SET "utcDismissedDateTime"=now(),"dismissedByUserId"=$2 WHERE "messageId"=$1 AND "utcDismissedDateTime" IS NULL"#
        };
        let n = tx.execute(sql, &[&key, &id]).await.map_err(db_error)?;
        json!({"dismissed":n})
    };
    tx.commit().await.map_err(db_error)?;
    Ok(answer(S::OK, out))
}
