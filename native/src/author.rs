use crate::{App, auth, db_error, social::actor, timeline};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode as S},
    response::{IntoResponse, Response},
    routing::{post, put},
};
use deadpool_postgres::Transaction;
use regex::Regex;
use serde_json::{Value as V, json};
use std::sync::LazyLock;
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
const DENIED: S = S::FORBIDDEN;
const MISSING: S = S::NOT_FOUND;
mod children;
mod collections;
mod comments;
mod details;
mod measurements;
mod rubrics;
mod travel;
pub fn routes() -> Router<App> {
    Router::new()
        .merge(rubrics::routes())
        .merge(details::routes())
        .merge(comments::routes())
        .route("/api/admin/pins", post(batch))
        .route("/api/pins", post(new_pin))
        .route("/api/pins/{id}", put(update).patch(update).delete(remove))
        .route("/api/pins/{id}/references", post(append))
        .route("/api/people/{id}/trade-watch", post(trades).delete(trades))
        .route("/api/people/trade-watch", post(trades).delete(trades))
}
fn answer(status: S, v: V) -> Response {
    (status, [("cache-control", "private, no-store")], Json(v)).into_response()
}
fn write_error(e: tokio_postgres::Error) -> S {
    match e.code().map(|c| &c.code()[..2]) {
        Some("22" | "23") => BAD,
        _ => db_error(e),
    }
}
pub(crate) async fn rights(tx: &Transaction<'_>, id: i32, verified: bool) -> Result<bool> {
    let row=tx.query_opt(r#"SELECT coalesce(role='admin',false), "emailVerifiedDateTime" IS NOT NULL OR (coalesce(email::text,'')='' AND coalesce(provider,'') IN ('alibaba','alibabacn')) FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&id]).await.map_err(db_error)?.ok_or(S::UNAUTHORIZED)?;
    if verified && !row.get::<_, bool>(1) {
        return Err(DENIED);
    }
    Ok(row.get(0))
}
fn source_key(s: &str) -> &str {
    s.split_once("://").map_or(s, |(_, key)| key)
}
use rubrics::http;
async fn new_pin(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Response> {
    save(app, h, None, v).await
}
async fn update(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    save(app, h, Some(id), v).await
}

// Build column identifiers only from the allowlist, and decode values using
// PostgreSQL's own Pin types. Omitted fields retain their stored values.
const FIELDS: &[&str] = &[
    "title",
    "description",
    "sourceUrl",
    "parentId",
    "longFormSummary",
    "address",
    "priceLowerBound",
    "priceUpperBound",
    "price",
    "priceCurrency",
    "tip",
    "dateConfidence",
    "dateConfidenceReasoning",
    "utcStartDateTime",
    "utcEndDateTime",
    "allDay",
    "companyId",
    "sourceStartDateTime",
    "sourceEndDateTime",
    "originalStartDate",
    "delayReasoning",
    "episodeCount",
    "episodeStatus",
    "allDayStated",
    "subthread",
];
fn sanitize(v: &V, new: bool) -> Result<V> {
    let mut data = serde_json::Map::new();
    for key in FIELDS {
        if let Some(x) = v.get(*key) {
            data.insert(key.to_string(), x.clone());
        }
    }
    // Keep both coordinates together. PostgreSQL's geography input accepts EWKT.
    // Never forward arbitrary geography text from the request.
    match (v.get("latitude"), v.get("longitude")) {
        (None, None) => {}
        (Some(V::Null), Some(V::Null)) => {
            data.insert("location".into(), V::Null);
        }
        (Some(y), Some(x)) => {
            let lat = y.as_f64().filter(|n| n.abs() <= 90.).ok_or(BAD)?;
            let lon = x.as_f64().filter(|n| n.abs() <= 180.).ok_or(BAD)?;
            data.insert(
                "location".into(),
                json!(format!("SRID=4326;POINT({lon} {lat})")),
            );
        }
        _ => return Err(BAD),
    }
    if new || data.contains_key("title") {
        let title = v["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 1024)
            .ok_or(BAD)?;
        data.insert("title".into(), json!(title));
    }
    if (new || data.contains_key("utcStartDateTime")) && !v["utcStartDateTime"].is_string() {
        return Err(BAD);
    }
    if data.contains_key("sourceUrl") && !v["sourceUrl"].is_null() {
        let source = v["sourceUrl"].as_str().ok_or(BAD)?.trim();
        if !source.is_empty() && !http(source) {
            return Err(BAD);
        }
        data.insert(
            "sourceUrl".into(),
            if source.is_empty() {
                V::Null
            } else {
                json!(source)
            },
        );
    }
    for k in ["parentId", "companyId"] {
        if !v[k].is_null() && !v[k].as_i64().is_some_and(|n| n > 0 && n <= i32::MAX as i64) {
            return Err(BAD);
        }
    }
    for k in ["allDay", "subthread", "allDayStated"] {
        if data.contains_key(k) && !v[k].is_boolean() {
            return Err(BAD);
        }
    }
    if new && v["parentId"].is_null() {
        data.remove("subthread");
    }
    if data.get("originalStartDate").is_some_and(|v| v == "") {
        data.insert("originalStartDate".into(), V::Null);
    }
    Ok(V::Object(data))
}
pub(crate) async fn batch(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<V>,
) -> Result<Response> {
    let by = actor(&app, &h, true).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    db.query_opt(
        r#"SELECT id FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL"#,
        &[&by],
    )
    .await
    .map_err(db_error)?
    .ok_or(DENIED)?;
    drop(db);
    let items = v.get("pins").unwrap_or(&v);
    let list = items
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(items));
    if list.is_empty() || list.len() > 100 {
        return Err(BAD);
    }
    let mut rows = vec![];
    let mut status = S::CREATED;
    for (i, pin) in list.iter().enumerate() {
        let result=async{
 let target=if pin.get("userId").is_some()||pin.get("userName").is_some(){pin}else{&v};
 let user=if !target["userId"].is_null(){target["userId"].as_i64().and_then(|n|i32::try_from(n).ok()).ok_or(BAD)?}
 else if let Some(name)=target["userName"].as_str(){
 app.pool.get().await.map_err(db_error)?.query_opt(r#"SELECT id FROM "User" WHERE "userName"=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,&[&name]).await.map_err(db_error)?.ok_or(MISSING)?.get(0)
 }else{by};
 let response=save_as(app.clone(),h.clone(),None,pin.clone(),Some(user)).await?;
 if response.status()!=S::CREATED{return Err(response.status())}
 let body=axum::body::to_bytes(response.into_body(),8*1024*1024).await.map_err(|_|BAD)?;
 let data:V=serde_json::from_slice(&body).map_err(|_|BAD)?;
 Ok(json!({"index":i,"id":data["id"],"userId":user}))
 }.await;
        rows.push(result.unwrap_or_else(|e| {
            status = S::MULTI_STATUS;
            json!({"index":i,"error":e.to_string()})
        }));
    }
    Ok(answer(status, json!({"results":rows})))
}
async fn save(app: App, h: HeaderMap, pin: Option<i32>, v: V) -> Result<Response> {
    save_as(app, h, pin, v, None).await
}
async fn save_as(
    app: App,
    h: HeaderMap,
    pin: Option<i32>,
    v: V,
    posting_as: Option<i32>,
) -> Result<Response> {
    let by = actor(&app, &h, true).await?;
    let user = posting_as.unwrap_or(by);
    let mut data = sanitize(&v, pin.is_none())?;
    let mut c = app.pool.get().await.map_err(db_error)?;
    let tx = c.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, by, pin.is_none() && posting_as.is_none()).await?;
    if posting_as.is_some() {
        if !admin {
            return Err(DENIED);
        }
        rights(&tx, user, false).await?;
    }
    let mut owner = user;
    let mut previous = None;
    if let Some(id) = pin {
        let row=tx.query_opt(r#"SELECT "userId","sourceUrl" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
        owner = row.get(0);
        if user != owner && !admin {
            return Err(DENIED);
        }
        previous = row.get::<_, Option<String>>(1);
    }
    if let Some(key) = data["sourceUrl"].as_str().map(source_key)
        && previous.as_deref().map(source_key) != Some(key)
    {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))",
            &[&key],
        )
        .await
        .map_err(db_error)?;
        if let Some(row)=tx.query_opt(r#"SELECT id,title,"userId" FROM "Pin" WHERE regexp_replace(btrim("sourceUrl"),'^https?://','','i')=$1 AND "utcDeletedDateTime" IS NULL AND id<>$2 ORDER BY id LIMIT 1"#,&[&key,&pin.unwrap_or_default()]).await.map_err(db_error)?{
 let author:i32=row.get(2);
 let msg=if author==user{"You have already posted a pin with this source URL."}else{"Another pin already cites this source URL. Add your link as a reference."};
 return Ok(answer(S::CONFLICT,json!({"message":msg,"pin":{"id":row.get::<_,i32>(0),"title":row.get::<_,String>(1),"userId":author}})))
 }
    }
    if let Some(parent) = data["parentId"].as_i64() {
        let valid=tx.query_one(r#"WITH RECURSIVE tree AS (SELECT id,"parentId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL UNION SELECT p.id,p."parentId" FROM tree JOIN "Pin" p ON tree."parentId"=p.id) SELECT count(*)>0 AND NOT EXISTS(SELECT FROM tree WHERE id=$2) FROM tree"#,&[&(parent as i32),&pin.unwrap_or_default()]).await.map_err(db_error)?.get::<_,bool>(0);
        if !valid {
            return Err(BAD);
        }
    }
    travel::resolve(&tx, &v, &mut data).await?;
    let cols = data
        .as_object()
        .ok_or(BAD)?
        .keys()
        .map(|k| format!("\"{k}\""))
        .collect::<Vec<_>>();
    let id = if let Some(id) = pin {
        let assignments = cols
            .iter()
            .map(|k| format!("{k}=r.{k}"))
            .chain(std::iter::once(r#""utcUpdatedDateTime"=now()"#.to_string()))
            .collect::<Vec<_>>()
            .join(",");
        tx.execute(&format!(r#"UPDATE "Pin" p SET {assignments} FROM jsonb_populate_record(NULL::"Pin",$1) r WHERE p.id=$2"#),&[&data,&id]).await.map_err(write_error)?;
        id
    } else {
        let names = cols.join(",");
        tx.query_one(&format!(r#"INSERT INTO "Pin" ({names},"userId") SELECT {names},$2 FROM jsonb_populate_record(NULL::"Pin",$1) RETURNING id"#),&[&data,&user]).await.map_err(write_error)?.get(0)
    };
    children::write(&tx, id, user, owner, &v).await?;
    travel::save(&tx, id, &v).await?;
    if posting_as.is_some() {
        tx.execute(r#"INSERT INTO "AdminAudit" ("userId",action,"table","key","after") VALUES ($1,'insert','Pin',$2,$3)"#,&[&by,&json!({"id":id}),&json!({"userId":user,"title":data["title"]})]).await.map_err(db_error)?;
    }
    if pin.is_none() {
        tx.execute(r#"INSERT INTO "Notification" ("userId","actorId",type,"pinId") SELECT f."followerId",$2,'pin',$1 FROM "Follow" f JOIN "User" u ON u.id=f."followerId" AND u."utcDeletedDateTime" IS NULL WHERE f."followeeId"=$2 AND f."utcDeletedDateTime" IS NULL AND f."followerId"<>$2 ON CONFLICT DO NOTHING"#,&[&id,&user]).await.map_err(db_error)?;
        tx.execute(r#"INSERT INTO "Notification" ("userId","actorId",type,"pinId","companyId") SELECT f."userId",$2,'company',$1,f."companyId" FROM "CompanyFollow" f JOIN "Pin" p ON p."companyId"=f."companyId" WHERE p.id=$1 AND f."utcDeletedDateTime" IS NULL AND f."userId"<>$2 ON CONFLICT DO NOTHING"#,&[&id,&user]).await.map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    drop(c);
    timeline::invalidate(&app).await;
    if pin.is_none() && data["parentId"].is_number() {
        crate::extra::welcome_thread(&app, id).await;
    }
    Ok(answer(
        if pin.is_none() { S::CREATED } else { S::OK },
        timeline::detail_for(&app, id, user, None).await?,
    ))
}
async fn remove(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    let mut c = app.pool.get().await.map_err(db_error)?;
    let tx = c.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, user, false).await?;
    let row = tx
        .query_opt(
            r#"SELECT "userId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    if !admin && row.get::<_, i32>(0) != user {
        return Err(DENIED);
    }
    tx.execute(
        r#"UPDATE "Pin" SET "utcDeletedDateTime"=now() WHERE id=$1"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    timeline::invalidate(&app).await;
    Ok(S::NO_CONTENT)
}
async fn append(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let mut c = app.pool.get().await.map_err(db_error)?;
    let tx = c.transaction().await.map_err(db_error)?;
    if !rights(&tx, user, true).await? {
        auth::limit(format!("pinref:{user}"), 30, 3600)?;
    }
    let refs = v["references"]
        .as_array()
        .filter(|a| (1..=10).contains(&a.len()))
        .ok_or(BAD)?;
    let owner = tx
        .query_opt(
            r#"SELECT "userId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get::<_, i32>(0);
    let added = children::references(&tx, id, user, owner, refs, false).await?;
    if added > 0 && owner != user {
        tx.execute(r#"INSERT INTO "Notification" ("userId","actorId",type,"pinId") VALUES ($1,$2,'reference',$3)"#,&[&owner,&user,&id]).await.map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    drop(c);
    if added > 0 {
        timeline::invalidate(&app).await
    }
    let pin = timeline::detail_for(&app, id, user, None).await?;
    Ok(answer(
        if added > 0 { S::CREATED } else { S::OK },
        json!({"added":added,"pin":pin}),
    ))
}
async fn trades(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    Path(vars): Path<std::collections::HashMap<String, String>>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let target = vars
        .get("id")
        .map(|v| v.parse::<i32>().map_err(|_| MISSING))
        .transpose()?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let add = method == Method::POST;
    let mut data = json!({});
    let (changed, row) = if let Some(person) = target {
        tx.query_opt(r#"SELECT 1 FROM "Person" WHERE id=$1"#, &[&person])
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?;
        data["personId"] = json!(person);
        let sql = if add {
            r#"INSERT INTO "PersonTradeWatch" ("userId","personId") VALUES($1,$2) ON CONFLICT ("userId","personId") DO UPDATE SET "utcDeletedDateTime"=NULL WHERE "PersonTradeWatch"."utcDeletedDateTime" IS NOT NULL"#
        } else {
            r#"UPDATE "PersonTradeWatch" SET "utcDeletedDateTime"=now() WHERE "userId"=$1 AND "personId"=$2 AND "utcDeletedDateTime" IS NULL"#
        };
        (tx.execute(sql,&[&id,&person]).await.map_err(db_error)?,tx.query_one(r#"SELECT count(*) FROM "PersonTradeWatch" w JOIN "User" u ON u.id=w."userId" WHERE w."personId"=$1 AND w."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL"#,&[&person]).await.map_err(db_error)?)
    } else {
        let sql = if add {
            r#"INSERT INTO "PersonTradeWatchAll" ("userId") VALUES($1) ON CONFLICT ("userId") DO UPDATE SET "utcDeletedDateTime"=NULL WHERE "PersonTradeWatchAll"."utcDeletedDateTime" IS NOT NULL"#
        } else {
            r#"UPDATE "PersonTradeWatchAll" SET "utcDeletedDateTime"=now() WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL"#
        };
        (tx.execute(sql,&[&id]).await.map_err(db_error)?,tx.query_one(r#"SELECT count(*) FROM "PersonTradeWatchAll" w JOIN "User" u ON u.id=w."userId" WHERE w."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL"#,&[]).await.map_err(db_error)?)
    };
    data["watching"] = json!(add);
    data["watcherCount"] = json!(row.get::<_, i64>(0));
    tx.commit().await.map_err(db_error)?;
    Ok(answer(
        if add && changed != 0 {
            S::CREATED
        } else {
            S::OK
        },
        data,
    ))
}
#[test]
fn identities() {
    let data=sanitize(&json!({"userId":1,"role":"admin","id":1,"title":" hello ","utcStartDateTime":"2026-01-01"}),true).unwrap();
    assert_eq!(
        data,
        json!({"title":"hello","utcStartDateTime":"2026-01-01"})
    );
    assert!(sanitize(&json!({"sourceUrl":"javascript:alert(1)"}), false).is_err());
}

#[test]
fn coordinates_are_paired() {
    for v in [
        json!({"latitude":15}),
        json!({"latitude":null,"longitude":23}),
        json!({"latitude":91,"longitude":0}),
        json!({"latitude":0,"longitude":181}),
        json!({"latitude":"1","longitude":"2"}),
    ] {
        assert!(sanitize(&v, false).is_err());
    }
    assert_eq!(
        sanitize(&json!({"latitude":-23.25,"longitude":0}), false).unwrap(),
        json!({"location":"SRID=4326;POINT(0 -23.25)"})
    );
    assert_eq!(
        sanitize(&json!({"latitude":null,"longitude":null}), false).unwrap(),
        json!({"location":null})
    );
    assert_eq!(
        sanitize(&json!({"location":"POINT(1 2)"}), false).unwrap(),
        json!({})
    );
}
