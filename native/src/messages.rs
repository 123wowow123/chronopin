use crate::{App, db_error, social::actor};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode as S},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
type Result<T> = std::result::Result<T, S>;
type Params = HashMap<String, String>;
const MESSAGE: &str = include_str!("../sql/chat/message.sql");
const MISSING: S = S::NOT_FOUND;
const INVALID: S = S::UNPROCESSABLE_ENTITY;

// Only authenticated live streams count. The private delivery task owns the
// guard, so disconnecting one tab or revoking a session releases its entry.
static ONLINE: LazyLock<Mutex<HashMap<i32, usize>>> = LazyLock::new(Mutex::default);
pub(crate) struct Presence(i32);
impl Presence {
    pub(crate) fn connected(user: i32) -> Self {
        let mut sessions = ONLINE.lock().unwrap_or_else(|e| e.into_inner());
        *sessions.entry(user).or_default() += 1;
        Self(user)
    }
    fn active(user: i32) -> bool {
        ONLINE.lock().is_ok_and(|online| online.contains_key(&user))
    }
}
impl Drop for Presence {
    fn drop(&mut self) {
        let mut sessions = ONLINE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = sessions.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                sessions.remove(&self.0);
            }
        }
    }
}

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/messages", get(inbox))
        .route("/api/messages/people", get(people))
        .route("/api/messages/{id}", get(thread).post(send))
        .route("/api/messages/{id}/read", post(mark))
        .route("/api/messages/{id}/{message}", delete(unsend))
        .route("/api/messages/{id}/{message}/report", post(report))
}
fn response(status: S, body: V) -> Response {
    (status, [("cache-control", "private, no-store")], Json(body)).into_response()
}
fn to_json(rows: Vec<tokio_postgres::Row>) -> Vec<V> {
    rows.into_iter().map(|r| r.get(0)).collect()
}

async fn inbox(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    Ok(response(S::OK, inbox_data(&app, id, &q).await?))
}
pub(crate) async fn inbox_data(app: &App, id: i32, q: &Params) -> Result<V> {
    let db = app.db().await?;
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|v| *v != 0)
        .unwrap_or(50)
        .clamp(1, 100);
    let sql = include_str!("../sql/chat/inbox.sql").replace("{message}", MESSAGE);
    let rows = db.query(&sql, &[&id, &limit]).await.map_err(db_error)?;
    let count = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or_default();
    let mut conversations = to_json(rows);
    if let Ok(online) = ONLINE.lock() {
        for chat in &mut conversations {
            chat["online"] = V::Bool(
                positive(&chat["other"]["id"]).is_some_and(|user| online.contains_key(&user)),
            );
        }
    }
    Ok(json!({"conversations":conversations,"unreadCount":count}))
}
async fn people(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    Ok(response(S::OK, people_data(&app, id, &q).await?))
}
pub(crate) async fn people_data(app: &App, id: i32, q: &Params) -> Result<V> {
    let handle = q
        .get("q")
        .map(|s| s.trim().trim_start_matches('@'))
        .unwrap_or("");
    let mut people = vec![];
    if !handle.is_empty() && handle.len() <= 256 {
        let pattern = format!("(^|[^[:alnum:]]){}", regex::escape(handle));
        let db = app.db().await?;
        people = to_json(
            db.query(include_str!("../sql/chat/people.sql"), &[&id, &pattern])
                .await
                .map_err(db_error)?,
        );
    }
    Ok(json!({"people":people}))
}
async fn thread(
    State(app): State<App>,
    h: HeaderMap,
    Path(other): Path<i32>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    Ok(response(S::OK, thread_data(&app, id, other, &q).await?))
}
pub(crate) async fn thread_data(app: &App, id: i32, other: i32, q: &Params) -> Result<V> {
    if id == other {
        return Err(S::BAD_REQUEST);
    }
    let before = q
        .get("before")
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|n| *n > 0);
    let db = app.db().await?;
    let r=db.query_opt(r#"SELECT json_build_object('id',id,'userName',"userName",'pictureUrl',"pictureUrl"),
 EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,$2),($2,$1))) FROM "User" WHERE id=$2 AND "utcDeletedDateTime" IS NULL"#,&[&id,&other]).await.map_err(db_error)?.ok_or(MISSING)?;
    let blocked: bool = r.get(1);
    let mut value = json!({"with":r.get::<_,V>(0),"online":!blocked && Presence::active(other),"blocked":blocked,"conversationId":null,"messages":[],"hasMore":false,"otherLastReadMessageId":null,"listings":[]});
    if !blocked && let Some(row)=db.query_opt(r#"SELECT c.id,t."lastReadMessageId" FROM "Conversation" c LEFT JOIN "ConversationMember" t ON t."conversationId"=c.id AND t."userId"=$3 WHERE c."userLowId"=$1 AND c."userHighId"=$2"#,&[&id.min(other),&id.max(other),&other]).await.map_err(db_error)?{
 let cid:i32=row.get(0);
 value["conversationId"]=json!(cid);
 value["otherLastReadMessageId"]=json!(row.get::<_,Option<i32>>(1));
 let sql=format!(r#"SELECT {MESSAGE} FROM "Message" m WHERE "conversationId"=$1 AND ($2::int IS NULL OR id<$2) ORDER BY id DESC LIMIT 31"#);
 let mut rows=to_json(db.query(&sql,&[&cid,&before]).await.map_err(db_error)?);
 value["hasMore"]=json!(rows.len()>30);
 rows.truncate(30);rows.reverse();value["messages"]=V::Array(rows);
 if before.is_none(){
 let mut listings=to_json(db.query(include_str!("../sql/chat/listings.sql"),&[&cid,&id,&other]).await.map_err(db_error)?);
 if let Some(first)=listings.last().and_then(|l|l["firstId"].as_i64()){
 let turns=db.query(r#"SELECT id,"senderId" FROM "Message" WHERE "conversationId"=$1 AND id>=$2 AND "utcUnsentDateTime" IS NULL ORDER BY id"#,&[&cid,&(first as i32)]).await.map_err(db_error)?;
 let (last,sender)=turns.last().map(|r|(r.get::<_,i32>(0),r.get::<_,i32>(1))).unwrap_or_default();
 for item in &mut listings{
 let mut prev=None;
 let mut count=0;
 for r in &turns{
 if i64::from(r.get::<_,i32>(0))>=item["firstId"].as_i64().unwrap_or_default(){
 let who=r.get::<_,i32>(1);if prev!=Some(who){count+=1;prev=Some(who);}
 }}
 item["turns"]=json!(count);item["throughMessageId"]=json!(last);item["lastSenderId"]=json!(sender);
 if item["deleted"]==true {item["status"]=json!("sold");item["photo"]=V::Null;item["video"]=V::Null;}
 if let Some(map)=item.as_object_mut(){map.remove("firstId");map.remove("deleted");}
 }}
 value["listings"]=V::Array(listings);
 }
 }
    Ok(value)
}
fn positive(v: &V) -> Option<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0)
}
async fn send(
    State(app): State<App>,
    h: HeaderMap,
    Path(other): Path<i32>,
    Json(body): Json<V>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    if id == other {
        return Err(S::BAD_REQUEST);
    }
    let text = body["body"].as_str().unwrap_or_default().trim();
    let mut images = Vec::new();
    for name in body["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .filter(|s| !s.is_empty())
    {
        if !images.contains(&name) {
            images.push(name);
        }
        if images.len() > 10 {
            return Err(INVALID);
        }
    }
    if (text.is_empty() && images.is_empty()) || text.encode_utf16().count() > 4000 {
        return Err(INVALID);
    }
    let listing = positive(&body["listingId"]);
    let reply = positive(&body["replyToId"]);
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    let user=tx.query_opt(r#"SELECT "emailVerifiedDateTime" IS NOT NULL OR (coalesce(email::text,'')='' AND coalesce(provider::text,'') IN ('alibaba','alibabacn')) FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    if !user.get::<_, bool>(0) {
        return Ok(response(
            S::FORBIDDEN,
            json!({"code":"emailUnverified","message":"Confirm your email address first."}),
        ));
    }
    let r=tx.query_opt(r#"SELECT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,$2),($2,$1))) FROM "User" WHERE id=$2 AND "utcDeletedDateTime" IS NULL"#,&[&id,&other]).await.map_err(db_error)?.ok_or(MISSING)?;
    if r.get::<_, bool>(0) {
        return Ok(response(
            S::FORBIDDEN,
            json!({"code":"blocked","message":"you cannot message this person"}),
        ));
    }
    if let Some(l)=listing && tx.query_opt(r#"SELECT 1 FROM "Listing" WHERE id=$1 AND "userId"=$2 AND status<>'sold' AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&l,&other]).await.map_err(db_error)?.is_none(){return Err(INVALID)}
    let prefix = format!("message/{id}-");
    let forwards: Vec<&str> = images
        .iter()
        .copied()
        .filter(|s| !s.starts_with(&prefix) || s.contains(".."))
        .collect();
    if !forwards.is_empty() {
        let seen = tx
            .query(include_str!("../sql/chat/images.sql"), &[&id, &forwards])
            .await
            .map_err(db_error)?;
        if forwards
            .iter()
            .any(|name| !seen.iter().any(|r| r.get::<_, &str>(0) == *name))
        {
            return Err(INVALID);
        }
    }
    let cid:i32=tx.query_one(r#"INSERT INTO "Conversation" ("userLowId","userHighId") VALUES ($1,$2) ON CONFLICT ("userLowId","userHighId") DO UPDATE SET "userLowId"=excluded."userLowId" RETURNING id"#,&[&id.min(other),&id.max(other)]).await.map_err(db_error)?.get(0);
    tx.execute(r#"INSERT INTO "ConversationMember" ("conversationId","userId") VALUES ($1,$2),($1,$3) ON CONFLICT DO NOTHING"#,&[&cid,&id,&other]).await.map_err(db_error)?;
    let sql = format!(
        r#"INSERT INTO "Message" AS m ("conversationId","senderId",body,"replyToId","listingId",images)
 VALUES ($1,$2,$3,(SELECT id FROM "Message" WHERE id=$4 AND "conversationId"=$1),$5,$6) RETURNING id,{MESSAGE}"#
    );
    let row = tx
        .query_one(&sql, &[&cid, &id, &text, &reply, &listing, &images])
        .await
        .map_err(db_error)?;
    let mid: i32 = row.get(0);
    tx.execute(r#"UPDATE "Conversation" c SET "lastMessageId"=m.id,"utcLastMessageDateTime"=m."utcCreatedDateTime" FROM "Message" m WHERE c.id=$1 AND m.id=$2"#,&[&cid,&mid]).await.map_err(db_error)?;
    tx.execute(r#"UPDATE "ConversationMember" SET "lastReadMessageId"=$3 WHERE "conversationId"=$1 AND "userId"=$2"#,&[&cid,&id,&mid]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    crate::extra::direct(id, other, mid, "message");
    Ok(response(S::CREATED, json!({"message":row.get::<_,V>(1)})))
}
async fn mark(State(app): State<App>, h: HeaderMap, Path(other): Path<i32>) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    let db = app.db().await?;
    if let Some(r) = db
        .query_opt(
            include_str!("../sql/chat/read.sql"),
            &[&id, &id.min(other), &id.max(other)],
        )
        .await
        .map_err(db_error)?
        && let Some(mid) = r.get::<_, Option<i32>>(1)
    {
        crate::extra::direct(id, other, mid, "read");
    }
    Ok(S::NO_CONTENT)
}
async fn report(
    State(app): State<App>,
    h: HeaderMap,
    Path((other, mid)): Path<(i32, i32)>,
    Json(body): Json<V>,
) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    let reason = body["reason"]
        .as_str()
        .filter(|v| matches!(*v, "spam" | "harassment" | "misleading" | "other"))
        .ok_or(INVALID)?;
    let db = app.db().await?;
    db.query_opt(
        include_str!("../sql/chat/report.sql"),
        &[&mid, &id.min(other), &id.max(other), &id, &reason],
    )
    .await
    .map_err(db_error)?
    .ok_or(MISSING)?;
    Ok(S::CREATED)
}
async fn unsend(
    State(app): State<App>,
    h: HeaderMap,
    Path((other, mid)): Path<(i32, i32)>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let db = app.db().await?;
    let sql = format!(
        r#"UPDATE "Message" m SET body='',images='{{}}',"utcUnsentDateTime"=now()
 FROM "Conversation" c WHERE m.id=$1 AND m."conversationId"=c.id AND c."userLowId"=$2 AND c."userHighId"=$3 AND m."senderId"=$4 AND m."utcUnsentDateTime" IS NULL RETURNING {MESSAGE}"#
    );
    let row = db
        .query_opt(&sql, &[&mid, &id.min(other), &id.max(other), &id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    crate::extra::direct(id, other, mid, "update");
    Ok(response(S::OK, json!({"message":row.get::<_,V>(0)})))
}

#[cfg(test)]
mod presence_tests {
    use super::Presence;
    #[test]
    fn presence_lasts_until_the_last_authenticated_tab_closes() {
        let user = 2927531;
        assert!(!Presence::active(user));
        let first = Presence::connected(user);
        let second = Presence::connected(user);
        drop(first);
        assert!(Presence::active(user));
        drop(second);
        assert!(!Presence::active(user));
    }
}
