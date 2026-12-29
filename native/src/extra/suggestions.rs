use super::*;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/ai-feedback", get(feedback).post(submit))
        .route("/api/pins/{id}/duplicates", get(pairs))
        .route(
            "/api/pins/{id}/duplicates/{otherId}",
            axum::routing::put(decide),
        )
        .route("/api/pins/duplicates", get(find))
}
const PIN: &str = r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#;
async fn feedback(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    let mut result=rows(&app,r#"SELECT id,"pinId",feedback,"sourceUrl",status,"aiVerdict","aiReasoning","aiReferences","aiMedia","utcCreatedDateTime","utcResolvedDateTime" FROM "AiFeedback" WHERE "pinId"=$1 AND "userId"=$2 ORDER BY id DESC"#,&[&id,&uid]).await?;
    for v in &mut result {
        timestamp(v, "utcCreatedDateTime");
        timestamp(v, "utcResolvedDateTime");
    }
    Ok(private(V::Array(result)))
}
fn fields(v: &V) -> Result<(&str, Option<&str>)> {
    let text = v["feedback"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= 2000)
        .ok_or(BAD)?;
    let source = match &v["sourceUrl"] {
        V::Null => None,
        V::String(s) if s.is_empty() => None,
        V::String(s)
            if !s.contains('\0')
                && s.encode_utf16().count() <= 4000
                && url::Url::parse(s)
                    .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()) =>
        {
            Some(s.trim())
        }
        _ => return Err(BAD),
    };
    Ok((text, source))
}
async fn submit(
    State(app): State<App>,
    h: HeaderMap,
    Path(pin): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let uid = actor(&app, &h, true).await?;
    let (text, source) = fields(&v)?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin=tx.query_opt(r#"SELECT role='admin' FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&uid]).await.map_err(db_error)?.ok_or(S::UNAUTHORIZED)?.try_get::<_,bool>(0).map_err(db_error)?;
    tx.query_opt(PIN, &[&pin])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    if !admin && tx.query_one(r#"SELECT count(*) FROM "AiFeedback" WHERE "userId"=$1 AND "utcCreatedDateTime">now()-interval '1 day'"#,&[&uid]).await.map_err(db_error)?.try_get::<_,i64>(0).map_err(db_error)? >=10{return Err(S::TOO_MANY_REQUESTS)}
    let mut result:V=tx.query_one(r#"INSERT INTO "AiFeedback" ("pinId","userId",feedback,"sourceUrl") VALUES ($1,$2,$3,$4) RETURNING json_build_object('id',id,'pinId',"pinId",'status',status,'utcCreatedDateTime',"utcCreatedDateTime")"#,&[&pin,&uid,&text,&source]).await.map_err(db_error)?.try_get(0).map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    timestamp(&mut result, "utcCreatedDateTime");
    Ok((S::CREATED, PRIVATE, Json(result)).into_response())
}
async fn pairs(State(app): State<App>, h: HeaderMap, Path(pin): Path<i32>) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    app.pool
        .get()
        .await
        .map_err(db_error)?
        .query_opt(PIN, &[&pin])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    let mut data = rows(&app, include_str!("duplicate_pairs.sql"), &[&pin, &uid]).await?;
    for row in &mut data {
        timestamp(&mut row["pin"], "utcStartDateTime");
        timestamp(&mut row["pin"], "utcCreatedDateTime")
    }
    Ok(private(V::Array(data)))
}
async fn decide(
    State(app): State<App>,
    h: HeaderMap,
    Path((a, b)): Path<(i32, i32)>,
    Json(v): Json<V>,
) -> Result<Response> {
    let uid = actor(&app, &h, true).await?;
    let status = v["status"]
        .as_str()
        .filter(|s| matches!(*s, "confirmed" | "rejected"))
        .ok_or(BAD)?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let (lo, hi) = (a.min(b), a.max(b));
    let allowed=tx.query_opt(r#"SELECT coalesce($3 IN (p."userId",q."userId"),false) OR EXISTS(SELECT 1 FROM "User" WHERE id=$3 AND role='admin' AND "utcDeletedDateTime" IS NULL)
 FROM "PinDuplicate" d JOIN "Pin" p ON p.id=d."pinId" JOIN "Pin" q ON q.id=d."otherPinId"
 WHERE p.id=$1 AND q.id=$2 AND p.id<>q.id AND p."utcDeletedDateTime" IS NULL AND q."utcDeletedDateTime" IS NULL FOR UPDATE OF d,p,q"#,&[&lo,&hi,&uid]).await.map_err(db_error)?.ok_or(MISSING)?.try_get::<_,bool>(0).map_err(db_error)?;
    if !allowed {
        return Err(S::FORBIDDEN);
    }
    tx.execute(r#"UPDATE "PinDuplicate" SET status=$3,"decidedByUserId"=$4,"utcDecidedDateTime"=now() WHERE "pinId"=$1 AND "otherPinId"=$2"#,&[&lo,&hi,&status,&uid]).await.map_err(db_error)?;
    if status == "confirmed" {
        tx.execute(include_str!("rethread.sql"), &[&a])
            .await
            .map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(&app).await;
    Ok(private(json!({"pinId":a,"otherPinId":b,"status":status})))
}
fn source_key(input: &str) -> &str {
    let s = input.trim();
    for prefix in ["https://", "http://"] {
        if s.get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        {
            return &s[prefix.len()..];
        }
    }
    s
}
fn hits(v: &V) -> Vec<(i32, f64)> {
    v["res"]
        .as_array()
        .into_iter()
        .flatten()
        .take(10)
        .filter_map(|r| {
            let id = i32::try_from(r["index"].as_i64()?).ok()?;
            let score = r["match"].as_f64()?;
            (id > 0 && score >= 0.8).then_some((id, score))
        })
        .collect()
}
async fn nearest(text: &str) -> Option<Vec<(i32, f64)>> {
    if text.trim().is_empty()
        || cfg!(test)
        || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1")
    {
        return None;
    }
    let base = std::env::var("FAISS_URL").ok()?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let res = client
        .get(format!("{}/faiss/search", base.trim_end_matches('/')))
        .query(&[("q", text), ("model", "both"), ("k", "10")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(hits(&res.json().await.ok()?))
}
async fn find(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    actor(&app, &h, false).await?;
    let val = |k: &str| q.get(k).map(String::as_str).unwrap_or_default();
    let start = pins::instant(val("start"))?;
    let days = if matches!(val("dateConfidence"), "estimated" | "delayed") {
        366
    } else {
        1
    };
    let exclude = val("exclude").parse::<i32>().unwrap_or(0);
    let source = source_key(val("sourceUrl"));
    let (ids, scores): (Vec<i32>, Vec<f64>) = nearest(val("title"))
        .await
        .unwrap_or_default()
        .into_iter()
        .unzip();
    let candidates=rows(&app,r#"WITH candidates AS (
 SELECT id,NULL::float8 AS score,'sourceUrl' AS reason FROM "Pin" WHERE $1::text<>'' AND regexp_replace(btrim("sourceUrl"),'^https?://','','i')=$1
 UNION ALL SELECT id,score,'similar' FROM unnest($2::int[],$3::float8[]) h(id,score)
 ), ranked AS (SELECT DISTINCT ON (p.id) p.id,c.score,c.reason FROM candidates c JOIN "Pin" p USING(id)
 WHERE p.id<>$4 AND p."utcDeletedDateTime" IS NULL AND abs((p."utcStartDateTime" AT TIME ZONE 'UTC')::date-($5::timestamptz AT TIME ZONE 'UTC')::date)<=$6 ORDER BY p.id,c.score DESC NULLS FIRST)
 SELECT * FROM ranked ORDER BY score DESC NULLS FIRST,id LIMIT 5"#,&[&source,&ids,&scores,&exclude,&start,&days]).await?;
    let ids = candidates
        .iter()
        .filter_map(|r| r["id"].as_i64().map(|n| n as i32))
        .collect::<Vec<_>>();
    let cards = crate::pages::cards(&app, &ids, 0, None).await?;
    Ok(private(V::Array(
        candidates
            .into_iter()
            .filter_map(|r| {
                let pin = cards.iter().find(|p| p["id"] == r["id"])?;
                Some(json!({"reason":r["reason"],"score":r["score"],"pin":pin}))
            })
            .collect(),
    )))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_keys_and_confidence() {
        assert_eq!(source_key(" HTTPS://Foo/bar "), "Foo/bar");
        assert_eq!(
            hits(&json!({"res":[{"index":3,"match":0.8},{"index":4,"match":0.7}]})),
            vec![(3, 0.8)]
        );
    }
    #[test]
    fn feedback_validation() {
        assert!(fields(&json!({"feedback":"a","sourceUrl":"file:///test"})).is_err());
        assert!(fields(&json!({"feedback":"😀".repeat(1001)})).is_err());
        assert_eq!(fields(&json!({"feedback":" a "})).unwrap(), ("a", None));
    }
}
