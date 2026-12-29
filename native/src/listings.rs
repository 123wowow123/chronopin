use crate::{App, auth, author::rights, db_error, social::actor, timeline};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode as S},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value as V, json};
use std::collections::HashMap;
type Result<T> = std::result::Result<T, S>;
type Params = HashMap<String, String>;
const BAD: S = S::BAD_REQUEST;
const INVALID: S = S::UNPROCESSABLE_ENTITY;
const MISSING: S = S::NOT_FOUND;
mod input;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/listings", get(mine).post(save))
        .route("/api/listings/map", get(map))
        .route(
            "/api/listings/{id}",
            get(one).put(save).patch(status).delete(remove),
        )
        .route("/api/listings/{id}/ratings", post(rate))
        .route("/api/pins/{id}/listings", get(pin_list).post(save))
}
fn answer(code: S, body: V) -> Response {
    (code, [("cache-control", "private, no-store")], Json(body)).into_response()
}
async fn read(app: &App, viewer: i32, mode: &str, id: i32, q: Params) -> Result<Vec<V>> {
    let mut pins = vec![];
    if let Some(pin) = q.get("pin").and_then(|s| s.parse::<i32>().ok()) {
        pins.push(pin)
    }
    let mut include = vec![];
    let mut exclude = vec![];
    if let Some(s) = q.get("q") {
        for cap in regex::Regex::new(r#"(?i)(?:^|\s)(-?)(pin|tag):(?:"([^"]+)"|([^\s]+))"#)
            .unwrap()
            .captures_iter(s)
        {
            let value = cap.get(3).or_else(|| cap.get(4)).unwrap().as_str();
            if cap[2].eq_ignore_ascii_case("pin") {
                pins.extend(value.split(',').filter_map(|s| s.parse::<i32>().ok()))
            } else if &cap[1] == "-" {
                exclude.push(value)
            } else {
                include.push(value)
            }
        }
    }
    let since = timeline::cutoff(&q, chrono::Utc::now())?;
    let db = app.pool.get().await.map_err(db_error)?;
    let user = (viewer > 0).then_some(viewer);
    db.query(
        include_str!("listings/read.sql"),
        &[&user, &mode, &id, &pins, &since, &include, &exclude],
    )
    .await
    .map_err(db_error)?
    .into_iter()
    .map(|r| r.try_get(0).map_err(db_error))
    .collect()
}
async fn detail(app: &App, id: i32, viewer: i32, code: S) -> Result<Response> {
    let listing = read(app, viewer, "one", id, Params::new())
        .await?
        .pop()
        .ok_or(MISSING)?;
    Ok(answer(code, json!({"listing":listing})))
}
async fn mine(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    let listings = read(&app, 0, "mine", id, Params::new()).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let ratings=db.query(r#"SELECT row_to_json(x) FROM (SELECT r.id,r.role,r.stars,r.tags,r.body,r."utcCreatedDateTime",r."listingId",l.title AS "listingTitle",json_build_object('id',u.id,'userName',u."userName",'pictureUrl',u."pictureUrl") AS rater FROM "ListingRating" r JOIN "Listing" l ON l.id=r."listingId" JOIN "User" u ON u.id=r."raterId" WHERE r."rateeId"=$1 ORDER BY r."utcUpdatedDateTime" DESC LIMIT 50)x"#,&[&id]).await.map_err(db_error)?.into_iter().map(|r|r.get::<_,V>(0)).collect::<Vec<_>>();
    Ok(answer(
        S::OK,
        json!({"listings":listings,"ratings":ratings}),
    ))
}
async fn map(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let id = auth::viewer(&app, &h).await?;
    Ok(answer(
        S::OK,
        json!({"listings":read(&app,id,"map",0,q).await?}),
    ))
}
async fn one(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<Response> {
    detail(&app, id, auth::viewer(&app, &h).await?, S::OK).await
}
const KIND: &str = r#"SELECT CASE WHEN coalesce(btrim(p."productName"),'')='' THEN NULL
 WHEN 'Automotive'=ANY(t.names) THEN 'vehicle' WHEN 'Property'=ANY(t.names) THEN 'home' WHEN 'Labour'=ANY(t.names) THEN 'job' ELSE 'item' END
 FROM "Pin" p CROSS JOIN LATERAL (SELECT ARRAY(SELECT name::text FROM "PinTag" WHERE "pinId"=p.id AND kind='category') AS names)t WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#;
async fn pin_list(State(app): State<App>, h: HeaderMap, Path(pin): Path<i32>) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    let kind = app
        .pool
        .get()
        .await
        .map_err(db_error)?
        .query_opt(KIND, &[&pin])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get::<_, Option<String>>(0);
    let listings = if kind.is_some() {
        read(&app, user, "pin", pin, Params::new()).await?
    } else {
        vec![]
    };
    Ok(answer(S::OK, json!({"kind":kind,"listings":listings})))
}
async fn save(
    State(app): State<App>,
    h: HeaderMap,
    Path(vars): Path<Params>,
    method: Method,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let pin = vars
        .get("id")
        .filter(|_| method == Method::POST)
        .map(|s| s.parse::<i32>().map_err(|_| MISSING))
        .transpose()?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    rights(&tx, user, true).await?;
    let edit = method == Method::PUT;
    let id = if edit {
        vars.get("id")
            .and_then(|s| s.parse::<i32>().ok())
            .ok_or(MISSING)?
    } else {
        0
    };
    let kind = if edit {
        tx.query_opt(r#"SELECT kind FROM "Listing" WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id,&user]).await.map_err(db_error)?.ok_or(MISSING)?.get::<_,String>(0)
    } else if let Some(pin) = pin {
        let Some(k) = tx
            .query_opt(KIND, &[&pin])
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?
            .get::<_, Option<String>>(0)
        else {
            return Ok(answer(
                INVALID,
                json!({"code":"notForSale","message":"this pin names no product to sell"}),
            ));
        };
        if !v["kind"].is_null() && v["kind"] != k {
            return Err(INVALID);
        }
        k
    } else {
        v["kind"].as_str().unwrap_or("").to_owned()
    };
    let input = match input::check(&kind, &v, user) {
        Ok(data) => data,
        Err(problem) => return Ok(answer(INVALID, problem)),
    };
    let id = if edit {
        tx.query_one(r#"UPDATE "Listing" l SET title=i.title,price=i.price,description=i.description,details=i.details,photos=i.photos,video=i.video,"locationLatitude"=i."locationLatitude","locationLongitude"=i."locationLongitude","locationName"=i."locationName","utcUpdatedDateTime"=now()
 FROM jsonb_populate_record(NULL::"Listing",$1)i WHERE l.id=$2 AND l."userId"=$3 RETURNING l.id"#,&[&input,&id,&user]).await.map_err(db_error)?.get(0)
    } else {
        tx.query_one(r#"INSERT INTO "Listing"("pinId","userId",kind,title,price,description,details,photos,video,"locationLatitude","locationLongitude","locationName")
 SELECT $1,$2,$3,title,price,description,details,photos,video,"locationLatitude","locationLongitude","locationName" FROM jsonb_populate_record(NULL::"Listing",$4) RETURNING id"#,&[&pin,&user,&kind,&input]).await.map_err(db_error)?.get(0)
    };
    tx.commit().await.map_err(db_error)?;
    drop(db);
    detail(&app, id, 0, if edit { S::OK } else { S::CREATED }).await
}
async fn status(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let status = v["status"]
        .as_str()
        .filter(|s| matches!(*s, "available" | "pending" | "sold"))
        .ok_or(BAD)?;
    let db = app.pool.get().await.map_err(db_error)?;
    if db.execute(r#"UPDATE "Listing" SET status=$3,"utcUpdatedDateTime"=now() WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&id,&user,&status]).await.map_err(db_error)?==0{return Err(MISSING)}
    drop(db);
    detail(&app, id, 0, S::OK).await
}
async fn remove(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    if db.execute(r#"UPDATE "Listing" SET "utcDeletedDateTime"=now(),photos='{}',video=NULL WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&id,&user]).await.map_err(db_error)?==0{return Err(MISSING)}
    Ok(S::NO_CONTENT)
}
async fn rate(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let other = v["userId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0 && *n != user)
        .ok_or(BAD)?;
    let stars = v["stars"]
        .as_i64()
        .filter(|n| (1..=5).contains(n))
        .ok_or(INVALID)? as i16;
    let body = v["body"].as_str().unwrap_or("").trim();
    if body.encode_utf16().count() > 750
        || body.contains('\0')
        || (!v["tags"].is_null() && !v["tags"].is_array())
    {
        return Err(INVALID);
    }
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let seller = tx
        .query_opt(
            r#"SELECT "userId" FROM "Listing" WHERE id=$1 FOR SHARE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get::<_, i32>(0);
    let (role, allowed) = if seller == user {
        ("buyer", ["onTime", "communication", "payment", "polite"])
    } else if seller == other {
        (
            "seller",
            ["onTime", "communication", "fairPricing", "asDescribed"],
        )
    } else {
        return Err(S::FORBIDDEN);
    };
    let mut tags = vec![];
    for tag in v["tags"].as_array().into_iter().flatten() {
        let name = tag
            .as_str()
            .filter(|s| allowed.contains(s))
            .ok_or(INVALID)?;
        if !tags.contains(&name) {
            tags.push(name)
        }
    }
    if tx.query_opt(r#"SELECT 1 FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,$2),($2,$1)) LIMIT 1"#,&[&user,&other]).await.map_err(db_error)?.is_some(){return Ok(answer(S::FORBIDDEN,json!({"code":"blocked","message":"you cannot rate this person"})))}
    let turns:i64=tx.query_one(r#"WITH pair AS(SELECT id FROM "Conversation" WHERE "userLowId"=$1 AND "userHighId"=$2),
 messages AS(SELECT "senderId",lag("senderId") OVER(ORDER BY id) AS prev FROM "Message" WHERE "conversationId"=(SELECT id FROM pair) AND "utcUnsentDateTime" IS NULL AND id>=(SELECT min(id) FROM "Message" WHERE "conversationId"=(SELECT id FROM pair) AND "listingId"=$3))
 SELECT count(*) FROM messages WHERE "senderId" IS DISTINCT FROM prev"#,&[&user.min(other),&user.max(other),&id]).await.map_err(db_error)?.get(0);
    if turns < 7 {
        return Ok(answer(
            S::FORBIDDEN,
            json!({"code":"tooSoon","message":"a rating opens once your chat about this listing has run 7 turns"}),
        ));
    }
    tx.execute(r#"INSERT INTO "ListingRating" ("listingId","raterId","rateeId",role,stars,tags,body) VALUES ($1,$2,$3,$4,$5,$6,$7)
 ON CONFLICT ("listingId","raterId") DO UPDATE SET "rateeId"=excluded."rateeId",role=excluded.role,stars=excluded.stars,tags=excluded.tags,body=excluded.body,"utcUpdatedDateTime"=now()"#,&[&id,&user,&other,&role,&stars,&tags,&body]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(answer(
        S::CREATED,
        json!({"rating":{"stars":stars,"tags":tags,"body":body,"role":role}}),
    ))
}
