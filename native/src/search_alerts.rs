// Shared names and private alerts are deliberately separate resources. A
// reader can save an alert without publishing their query to anyone else.
use crate::{App, db_error, social::actor};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode as S},
    response::{IntoResponse, Response},
    routing::{get, patch},
};
use regex::Regex;
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};
use tokio_postgres::Row;

type Params = HashMap<String, String>;
type Result<T> = std::result::Result<T, S>;
const PRIVATE: [(&str, &str); 1] = [("cache-control", "private, no-store")];
const BAD: S = S::BAD_REQUEST;
const MAX_ALERTS: i64 = 20;
const MAX_QUERY: usize = 500;
const MAX_LABEL: usize = 120;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/saved-searches", get(names).put(rename))
        .route("/api/search-alerts", get(alerts).post(save))
        .route("/api/search-alerts/{id}", patch(update).delete(remove))
}

fn body(headers: &HeaderMap, bytes: &[u8]) -> Result<V> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    let mime = headers
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        mime.as_str(),
        "multipart/form-data" | "application/x-www-form-urlencoded"
    ) || ((headers.contains_key("origin") || headers.contains_key("sec-fetch-site"))
        && !mime.is_empty()
        && mime != "application/json"
        && !mime.ends_with("+json"))
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    serde_json::from_slice::<V>(bytes)
        .ok()
        .filter(V::is_object)
        .ok_or(BAD)
}

fn space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}
fn normalize(s: &str) -> String {
    s.split(space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
// Browser limits are UTF-16 units. Keep a complete Unicode scalar at the edge.
fn clipped(s: &str, mut length: usize) -> &str {
    for (i, c) in s.char_indices() {
        if c.len_utf16() > length {
            return &s[..i];
        }
        length -= c.len_utf16();
    }
    s
}
fn valid_text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= max
}
fn public_name(v: &V) -> Result<(String, String)> {
    let raw = v["q"].as_str().ok_or(BAD)?;
    let query = normalize(raw);
    let name = normalize(v["name"].as_str().ok_or(BAD)?);
    if !valid_text(raw, 2000) || query.is_empty() || name.contains('\0') {
        return Err(BAD);
    }
    Ok((query, clipped(&name, 60).into()))
}

// A pin list can have a leading [name], several pin: terms, quoted
// lists, or per-pin map labels. Do not treat within:pin: or the contents
// of a quoted company/tag as another filter.
fn pin_ids(raw: &str) -> Vec<i32> {
    static TERM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:^|[\s(])(?:"([a-z-]+):([^"]*)"?|'([a-z-]+):([^']*)'?|([a-z-]+):"([^"]*)"?|([a-z-]+):'([^']*)'?|([a-z-]+):([^\s)]+))"#).unwrap()
    });
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    let raw = clipped(raw, 2000).trim_start();
    let raw = raw
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .map(|(_, s)| s)
        .unwrap_or(raw);
    let text = raw
        .replace(['“', '”', '„', '‟', '″'], "\"")
        .replace(['‘', '’', '‚', '‛', '′'], "'");
    for caps in TERM.captures_iter(&text) {
        let Some(at) = (1..=9).step_by(2).find(|&i| caps.get(i).is_some()) else {
            continue;
        };
        if !caps[at].eq_ignore_ascii_case("pin") {
            continue;
        }
        for part in caps[at + 1].split(',') {
            if let Some(id) = part
                .split('=')
                .next()
                .and_then(|p| p.trim().parse::<i32>().ok())
                .filter(|&id| id > 0)
                && seen.insert(id)
            {
                ids.push(id);
                if ids.len() == 500 {
                    return ids;
                }
            }
        }
    }
    ids
}
fn unverified() -> Response {
    (
        S::FORBIDDEN,
        PRIVATE,
        Json(json!({"code":"emailUnverified","message":"Confirm your email address first."})),
    )
        .into_response()
}
const VERIFICATION: &str = r#"SELECT role='admin', ("emailVerifiedDateTime" IS NOT NULL OR
 (coalesce(email::text,'')='' AND coalesce(provider,'') IN ('alibaba','alibabacn')))
 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#;
const LIST_NAMES: &str = r#"SELECT s."query",s.name,u."userName"::text
 FROM "SavedSearch" s LEFT JOIN "User" u ON u.id=s."userId" AND u."utcDeletedDateTime" IS NULL
 ORDER BY s."utcCreatedDateTime" DESC LIMIT 200"#;
const SUGGEST: &str = r#"SELECT name::text,count(*) FROM "PinTagView" WHERE "pinId"=ANY($1::int[])
 GROUP BY 1 ORDER BY count(*) DESC,1 LIMIT 1"#;

async fn names(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    if let Some(raw) = q.get("suggest") {
        let id = actor(&app, &h, false).await?;
        let mut db = app.pool.get().await.map_err(db_error)?;
        let tx = db.transaction().await.map_err(db_error)?;
        let user = tx
            .query_opt(VERIFICATION, &[&id])
            .await
            .map_err(db_error)?
            .ok_or(S::UNAUTHORIZED)?;
        if !user.try_get::<_, bool>(1).map_err(db_error)? {
            return Ok(unverified());
        }
        let ids = pin_ids(raw);
        let name = if ids.is_empty() {
            None
        } else {
            let tag = tx.query_opt(SUGGEST, &[&ids]).await.map_err(db_error)?;
            let name = match tag {
                Some(r) if r.try_get::<_, i64>(1).map_err(db_error)? * 2 >= ids.len() as i64 => {
                    r.try_get::<_, String>(0).map_err(db_error)?
                }
                _ => format!("{} pins", ids.len()),
            };
            Some(clipped(&name, 30).to_owned())
        };
        tx.commit().await.map_err(db_error)?;
        return Ok((PRIVATE, Json(json!({"name":name}))).into_response());
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let mut out = json!({});
    for row in db.query(LIST_NAMES, &[]).await.map_err(db_error)? {
        let key: &str = row.try_get(0).map_err(db_error)?;
        out[key] = json!({"name":row.try_get::<_,&str>(1).map_err(db_error)?,"by":row.try_get::<_,Option<&str>>(2).map_err(db_error)?});
    }
    Ok((PRIVATE, Json(out)).into_response())
}

const NAME_UPSERT: &str = r#"INSERT INTO "SavedSearch" AS s ("query",name,"userId") VALUES($1,$2,$3)
 ON CONFLICT ("query") DO UPDATE SET name=excluded.name WHERE s."userId"=excluded."userId" OR $4::bool"#;

async fn rename(State(app): State<App>, h: HeaderMap, bytes: Bytes) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let user = tx
        .query_opt(VERIFICATION, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(S::UNAUTHORIZED)?;
    if !user.try_get::<_, bool>(1).map_err(db_error)? {
        return Ok(unverified());
    }
    let admin = user
        .try_get::<_, Option<bool>>(0)
        .map_err(db_error)?
        .unwrap_or(false);
    let (query, name) = public_name(&body(&h, &bytes)?)?;
    if name.is_empty() {
        // Lock before deciding to delete. An absent row remains a successful no-op.
        if let Some(owner) = tx
            .query_opt(
                r#"SELECT "userId" FROM "SavedSearch" WHERE "query"=$1 FOR UPDATE"#,
                &[&query],
            )
            .await
            .map_err(db_error)?
        {
            if !admin && owner.try_get::<_, Option<i32>>(0).map_err(db_error)? != Some(id) {
                return Err(S::FORBIDDEN);
            }
            tx.execute(
                r#"DELETE FROM "SavedSearch" WHERE "query"=$1 AND ("userId"=$2 OR $3::bool)"#,
                &[&query, &id, &admin],
            )
            .await
            .map_err(db_error)?;
        }
    } else if tx
        .execute(NAME_UPSERT, &[&query, &name, &id, &admin])
        .await
        .map_err(db_error)?
        == 0
    {
        return Err(S::FORBIDDEN);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(S::NO_CONTENT.into_response())
}

// Only the fields the reader needs. No account IDs or internal check time.
const ALERTS: &str = r#"SELECT id,"query",label,"notifyBell","notifyDigest" FROM "SearchAlert"
 WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL
 AND ($2::text IS NULL OR lower(btrim("query"))=lower($2))
 ORDER BY "utcCreatedDateTime" DESC,id DESC"#;
const QUOTA: &str = r#"SELECT count(*),coalesce(bool_or(lower(btrim("query"))=lower($2)),false)
 FROM "SearchAlert" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL"#;
const SAVE: &str = r#"INSERT INTO "SearchAlert" ("userId","query",label,"notifyBell","notifyDigest","utcLastCheckedDateTime")
 VALUES ($1,$2,$3,$4,$5,date_trunc('milliseconds',clock_timestamp()))
 ON CONFLICT ("userId",lower(btrim("query"))) WHERE "utcDeletedDateTime" IS NULL
 DO UPDATE SET label=excluded.label,"notifyBell"=excluded."notifyBell","notifyDigest"=excluded."notifyDigest"
 RETURNING id,"query",label,"notifyBell","notifyDigest""#;
const UPDATE: &str = r#"UPDATE "SearchAlert" SET label=CASE WHEN $3::bool THEN $4 ELSE label END,
 "notifyBell"=coalesce($5,"notifyBell"),"notifyDigest"=coalesce($6,"notifyDigest")
 WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL
 RETURNING id,"query",label,"notifyBell","notifyDigest""#;
const DELETE: &str = r#"UPDATE "SearchAlert" SET "utcDeletedDateTime"=now()
 WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL"#;

fn alert(row: Row) -> Result<V> {
    Ok(json!({"id":row.try_get::<_,i32>(0).map_err(db_error)?,
        "query":row.try_get::<_,&str>(1).map_err(db_error)?,
        "label":row.try_get::<_,Option<&str>>(2).map_err(db_error)?,
        "notifyBell":row.try_get::<_,bool>(3).map_err(db_error)?,
        "notifyDigest":row.try_get::<_,bool>(4).map_err(db_error)?}))
}
async fn alerts(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    let query = q.get("q").map(|s| normalize(s));
    let db = app.pool.get().await.map_err(db_error)?;
    let searches = db
        .query(ALERTS, &[&id, &query])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(alert)
        .collect::<Result<Vec<_>>>()?;
    Ok((PRIVATE, Json(json!({"searches":searches}))).into_response())
}

fn label(input: &V) -> Result<Option<&str>> {
    if input.is_null() {
        return Ok(None);
    }
    let s = input.as_str().ok_or(BAD)?.trim_matches(space);
    if s.contains('\0') {
        return Err(BAD);
    }
    Ok((!s.is_empty()).then(|| clipped(s, MAX_LABEL)))
}
fn boolean(v: &V, key: &str) -> Result<Option<bool>> {
    v.get(key).map(|s| s.as_bool().ok_or(BAD)).transpose()
}
fn alert_query(v: &V) -> Result<String> {
    let s = normalize(v["query"].as_str().ok_or(BAD)?);
    valid_text(&s, MAX_QUERY).then_some(s).ok_or(BAD)
}
async fn save(State(app): State<App>, h: HeaderMap, bytes: Bytes) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let v = body(&h, &bytes)?;
    let query = alert_query(&v)?;
    let label = label(&v["label"])?;
    let bell = v["notifyBell"] != false;
    let digest = v["notifyDigest"] != false;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    // Serialize creates per reader. Two concurrent saves at 19 searches must
    // not both pass the limit check. Editing a search at the limit is allowed.
    tx.query_opt(
        r#"SELECT 1 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR NO KEY UPDATE"#,
        &[&id],
    )
    .await
    .map_err(db_error)?
    .ok_or(S::UNAUTHORIZED)?;
    let quota = tx
        .query_one(QUOTA, &[&id, &query])
        .await
        .map_err(db_error)?;
    if quota.try_get::<_, i64>(0).map_err(db_error)? >= MAX_ALERTS
        && !quota.try_get::<_, bool>(1).map_err(db_error)?
    {
        return Ok((
            S::CONFLICT,
            PRIVATE,
            format!("You can save up to {MAX_ALERTS} searches."),
        )
            .into_response());
    }
    let saved = alert(
        tx.query_one(SAVE, &[&id, &query, &label, &bell, &digest])
            .await
            .map_err(db_error)?,
    )?;
    tx.commit().await.map_err(db_error)?;
    Ok((S::CREATED, PRIVATE, Json(saved)).into_response())
}
fn positive(id: &str) -> Result<i32> {
    id.parse().ok().filter(|&id| id > 0).ok_or(S::NOT_FOUND)
}
async fn update(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<String>,
    bytes: Bytes,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let v = body(&h, &bytes)?;
    let present = v.get("label").is_some();
    let label = label(&v["label"])?;
    let bell = boolean(&v, "notifyBell")?;
    let digest = boolean(&v, "notifyDigest")?;
    let id = positive(&id)?;
    let db = app.pool.get().await.map_err(db_error)?;
    let saved = db
        .query_opt(UPDATE, &[&id, &user, &present, &label, &bell, &digest])
        .await
        .map_err(db_error)?
        .ok_or(S::NOT_FOUND)?;
    Ok((PRIVATE, Json(alert(saved)?)).into_response())
}
async fn remove(State(app): State<App>, h: HeaderMap, Path(id): Path<String>) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    let id = positive(&id)?;
    let db = app.pool.get().await.map_err(db_error)?;
    if db.execute(DELETE, &[&id, &user]).await.map_err(db_error)? == 0 {
        return Err(S::NOT_FOUND);
    }
    Ok(S::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_and_private_limits() {
        assert_eq!(normalize("  A\t Foo \n\u{feff} Bar "), "A Foo Bar");
        assert_eq!(
            public_name(&json!({"q":" pin:1,2 ", "name":"\tOne  two "})).unwrap(),
            ("pin:1,2".into(), "One two".into())
        );
        assert!(public_name(&json!({"q":" ".repeat(2000)+"a","name":"a"})).is_err());
        assert_eq!(public_name(&json!({"q":"a","name":" "})).unwrap().1, "");
        assert!(alert_query(&json!({"query":"  "})).is_err());
        assert!(alert_query(&json!({"query":"😀".repeat(250)})).is_ok());
        assert!(alert_query(&json!({"query":"😀".repeat(251)})).is_err());
        assert_eq!(clipped("x😀y", 2), "x");
        assert_eq!(clipped("x😀y", 3), "x😀");
    }
    #[test]
    fn suggestions_ignore_labels_and_duplicates() {
        assert_eq!(
            pin_ids("[Veo]PIN:2=a,5=2,2 OR (pin:19 tag:Z)"),
            vec![2, 5, 19]
        );
        assert_eq!(pin_ids("pin:“2, 3” tag:foo 'pin:4,5'"), vec![2, 3, 4, 5]);
        assert!(pin_ids("company:\"The pin:3,2\" within:pin:9 pin:-1,0,bad").is_empty());
        let many = (1..=505)
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(pin_ids(&format!("pin:{many}")).len(), 500);
    }
    #[test]
    fn patch_fields_and_access() {
        assert_eq!(label(&V::Null).unwrap(), None);
        assert_eq!(label(&json!("  My   label  ")).unwrap(), Some("My   label"));
        assert!(label(&json!(1)).is_err());
        assert_eq!(boolean(&json!({}), "notifyBell"), Ok(None));
        assert_eq!(
            boolean(&json!({"notifyBell":false}), "notifyBell"),
            Ok(Some(false))
        );
        assert_eq!(boolean(&json!({"notifyBell":null}), "notifyBell"), Err(BAD));
        for id in ["-2", "0", "abc", "99999999999999"] {
            assert_eq!(positive(id), Err(S::NOT_FOUND))
        }
        let mut h = HeaderMap::new();
        assert_eq!(body(&h, b"{"), Err(BAD));
        h.insert("origin", "http://localhost".parse().unwrap());
        h.insert("content-type", "text/plain".parse().unwrap());
        assert_eq!(body(&h, b"{}"), Err(S::UNSUPPORTED_MEDIA_TYPE));
    }
}
