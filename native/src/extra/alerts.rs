use super::*;
use axum::{
    body::Bytes,
    http::Method,
    routing::{delete, post},
};

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route(
            "/api/own-tickers",
            get(tickers).post(tickers).delete(tickers),
        )
        .route("/api/move-alerts", get(moves).post(create))
        .route("/api/move-alerts/{id}", delete(remove))
        .route("/api/push", get(key))
        .route(
            "/api/push/subscription",
            post(subscription).delete(subscription),
        )
}
pub(super) fn read(headers: &HeaderMap, body: &[u8]) -> Result<V> {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        mime.as_str(),
        "application/x-www-form-urlencoded" | "multipart/form-data"
    ) || ((headers.contains_key("origin") || headers.contains_key("sec-fetch-site"))
        && !mime.is_empty()
        && mime != "application/json"
        && !mime.ends_with("+json"))
    {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    serde_json::from_slice(body).map_err(|_| BAD)
}
fn symbols(v: &V) -> Result<Vec<String>> {
    let input = v["symbols"]
        .as_array()
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or(BAD)?;
    let mut seen = HashSet::new();
    let mut out = vec![];
    for s in input {
        let sym = s.as_str().and_then(stocks::normalize).ok_or(BAD)?;
        if seen.insert(sym.clone()) {
            out.push(sym)
        }
    }
    Ok(out)
}
const LOCK: &str =
    r#"SELECT 1 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#;
const ADD: &str = r#"INSERT INTO "OwnTicker" ("userId",symbol,"utcCreatedDateTime")
 SELECT $1,s.symbol,now()+s.ord*interval '1 microsecond'
 FROM unnest($2::text[]) WITH ORDINALITY AS s(symbol,ord)
 WHERE NOT EXISTS(SELECT 1 FROM "OwnTicker" t WHERE t."userId"=$1 AND t.symbol=s.symbol)
 ORDER BY s.ord LIMIT greatest(20-(SELECT count(*) FROM "OwnTicker" WHERE "userId"=$1),0)
 ON CONFLICT ("userId",symbol) DO NOTHING"#;
async fn tickers(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    Query(q): Query<Params>,
    bytes: Bytes,
) -> Result<Response> {
    let write = method == Method::POST || method == Method::DELETE;
    let user = actor(&app, &h, write).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if write {
        tx.query_opt(LOCK, &[&user])
            .await
            .map_err(db_error)?
            .ok_or(S::UNAUTHORIZED)?;
        if method == Method::POST {
            let requested = symbols(&read(&h, &bytes)?)?;
            tx.execute(ADD, &[&user, &requested])
                .await
                .map_err(db_error)?;
        } else {
            let s = q
                .get("symbol")
                .and_then(|s| stocks::normalize(s))
                .ok_or(BAD)?;
            tx.execute(
                r#"DELETE FROM "OwnTicker" WHERE "userId"=$1 AND symbol=$2"#,
                &[&user, &s],
            )
            .await
            .map_err(db_error)?;
        }
    }
    let list=tx.query(r#"SELECT symbol FROM "OwnTicker" WHERE "userId"=$1 ORDER BY "utcCreatedDateTime",symbol"#,&[&user]).await.map_err(db_error)?.into_iter().map(|r|r.try_get::<_,String>(0).map_err(db_error)).collect::<Result<Vec<_>>>()?;
    tx.commit().await.map_err(db_error)?;
    Ok(private(json!({"symbols":list})))
}
async fn key() -> Json<V> {
    let public = std::env::var("VAPID_PUBLIC_KEY").ok().filter(|s| {
        !s.is_empty() && std::env::var("VAPID_PRIVATE_KEY").is_ok_and(|k| !k.is_empty())
    });
    Json(json!({"publicKey":public}))
}
fn field<'a>(v: &'a V, k: &str, max: usize) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= max)
        .ok_or(BAD)
}
fn endpoint(v: &V) -> Result<&str> {
    let raw = field(v, "endpoint", 2000)?;
    let url = url::Url::parse(raw).map_err(|_| BAD)?;
    if !raw.starts_with("https://")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !url.domain().is_some_and(|s| {
            s.contains('.') && !s.ends_with(".localhost") && !s.ends_with(".local")
        })
    {
        return Err(BAD);
    }
    Ok(raw)
}
const PUSH: &str = r#"INSERT INTO "PushSubscription" ("userId",endpoint,p256dh,auth) VALUES ($1,$2,$3,$4)
 ON CONFLICT (endpoint) DO UPDATE SET "userId"=excluded."userId", p256dh=excluded.p256dh,auth=excluded.auth,"utcUpdatedDateTime"=now()"#;
async fn subscription(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    bytes: Bytes,
) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    let input = read(&h, &bytes)?;
    let endpoint = endpoint(&input)?;
    let db = app.pool.get().await.map_err(db_error)?;
    if method == Method::DELETE {
        db.execute(
            r#"DELETE FROM "PushSubscription" WHERE "userId"=$1 AND endpoint=$2"#,
            &[&user, &endpoint],
        )
        .await
        .map_err(db_error)?;
    } else {
        let p = field(&input["keys"], "p256dh", 200)?;
        let a = field(&input["keys"], "auth", 100)?;
        db.execute(PUSH, &[&user, &endpoint, &p, &a])
            .await
            .map_err(db_error)?;
    }
    Ok(S::NO_CONTENT)
}
const LIST: &str = r#"SELECT a.id,a.kind,a.subject,a.label,a."pinId",p.title AS "pinTitle",a.threshold::float8 AS threshold
 FROM "MoveAlert" a LEFT JOIN "Pin" p ON p.id=a."pinId" WHERE a."userId"=$1 AND a."utcDeletedDateTime" IS NULL"#;
async fn moves(State(app): State<App>, h: HeaderMap, Query(p): Query<Params>) -> Result<Response> {
    let user = actor(&app, &h, false).await?;
    let pin = p.get("pinId").and_then(|s| s.parse::<i32>().ok());
    let sql = format!(
        r#"{LIST} AND ($2::int IS NULL OR a."pinId"=$2) ORDER BY a."utcCreatedDateTime" DESC,a.id DESC"#
    );
    let args: &[&(dyn ToSql + Sync)] = &[&user, &pin];
    let (premium, alerts) = tokio::try_join!(people::premium(&app, user), rows(&app, &sql, args))?;
    Ok(private(json!({"premium":premium,"alerts":alerts})))
}
async fn remove(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let deleted=db.execute(r#"UPDATE "MoveAlert" SET "utcDeletedDateTime"=now() WHERE id=$1 AND "userId"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&id,&user]).await.map_err(db_error)?;
    if deleted == 0 {
        return Err(MISSING);
    }
    Ok(S::NO_CONTENT)
}
const SAVE: &str = r#"INSERT INTO "MoveAlert" ("userId",kind,subject,label,ref,"pinId",threshold,baseline)
 VALUES ($1,$2,$3,$4,$5,$6,$7::float8,$8)
 ON CONFLICT ON CONSTRAINT "UC_MoveAlert_subject" DO UPDATE SET label=excluded.label,ref=excluded.ref,
 "pinId"=excluded."pinId",threshold=excluded.threshold,baseline=excluded.baseline,"utcDeletedDateTime"=NULL RETURNING id"#;
const ROOM: &str = r#"SELECT count(*)<50 OR coalesce(bool_or(kind=$2 AND subject=$3),false)
 FROM "MoveAlert" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL"#;
fn number(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}
fn threshold(v: &V) -> Result<f64> {
    let n = (number(v).ok_or(BAD)? * 100. + 0.5).floor() / 100.;
    (1.0..=100.0).contains(&n).then_some(n).ok_or(BAD)
}
pub(super) fn chances(odds: &V) -> Result<V> {
    let mut prices = json!({});
    for o in odds["outcomes"].as_array().into_iter().flatten() {
        if let (Some(k), Some(n)) = (o["label"].as_str(), o["probability"].as_f64()) {
            prices[k] = (n * 100.).into();
        }
    }
    if prices.as_object().is_none_or(|m| m.is_empty()) {
        return Err(S::BAD_GATEWAY);
    }
    Ok(prices)
}
async fn create(State(app): State<App>, h: HeaderMap, bytes: Bytes) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    if !people::premium(&app, user).await? {
        return Err(S::FORBIDDEN);
    }
    let input = read(&h, &bytes)?;
    let threshold = threshold(&input["threshold"])?;
    let pin = number(&input["pinId"])
        .filter(|n| n.fract() == 0. && *n > 0. && *n <= i32::MAX as f64)
        .ok_or(BAD)? as i32;
    let kind = field(&input, "kind", 8)?;
    let subject = match kind {
        "stock" => input["symbol"]
            .as_str()
            .and_then(stocks::normalize)
            .ok_or(BAD)?,
        "market" => field(&input, "market", 200)?.to_owned(),
        _ => return Err(BAD),
    };
    {
        let db = app.pool.get().await.map_err(db_error)?;
        if !db
            .query_one(ROOM, &[&user, &kind, &subject])
            .await
            .map_err(db_error)?
            .try_get::<_, bool>(0)
            .map_err(db_error)?
        {
            return Err(S::CONFLICT);
        }
    }
    // Fetch only symbols and references actually published on the pin. Never hold
    // a database lock or a pool slot during the external read.
    let (label, reference, baseline) = if kind == "market" {
        let market = markets::references(&app, pin)
            .await?
            .into_iter()
            .find(|m| m.alert_key() == subject)
            .ok_or(MISSING)?;
        let reference = market.stored();
        let odds = markets::odds(market).await?.ok_or(S::BAD_GATEWAY)?;
        (
            odds["title"].as_str().ok_or(S::BAD_GATEWAY)?.to_owned(),
            Some(reference),
            chances(&odds)?,
        )
    } else {
        let row=rows(&app,r#"SELECT t.name FROM "PinTicker" t JOIN "Pin" p ON p.id=t."pinId" WHERE t."pinId"=$1 AND t.symbol=$2 AND t."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL"#,&[&pin,&subject]).await?.pop().ok_or(MISSING)?;
        let (_, quote) = stocks::identify(&subject).await.ok_or(S::BAD_GATEWAY)?;
        let name = row["name"]
            .as_str()
            .or_else(|| quote["name"].as_str())
            .unwrap_or(&subject);
        (
            format!("{subject} · {name}"),
            None,
            json!({"price":quote["price"]}),
        )
    };
    let label = label.chars().take(300).collect::<String>();
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    tx.query_opt(LOCK, &[&user])
        .await
        .map_err(db_error)?
        .ok_or(S::UNAUTHORIZED)?;
    if !tx
        .query_one(ROOM, &[&user, &kind, &subject])
        .await
        .map_err(db_error)?
        .try_get::<_, bool>(0)
        .map_err(db_error)?
    {
        return Err(S::CONFLICT);
    }
    let id: i32 = tx
        .query_one(
            SAVE,
            &[
                &user, &kind, &subject, &label, &reference, &pin, &threshold, &baseline,
            ],
        )
        .await
        .map_err(db_error)?
        .try_get(0)
        .map_err(db_error)?;
    let sql = format!("SELECT row_to_json(r) FROM ({LIST} AND a.id=$2) r");
    let result: V = tx
        .query_one(&sql, &[&user, &id])
        .await
        .map_err(db_error)?
        .try_get(0)
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((S::CREATED, PRIVATE, Json(result)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_are_percentages_and_bounded() {
        assert_eq!(threshold(&json!("1.256")).unwrap(), 1.26);
        assert!(threshold(&json!(100.01)).is_err());
        assert_eq!(chances(&json!({"outcomes":[{"label":"A","probability":0.25},{"label":"B","probability":null}]})).unwrap(),json!({"A":25.}));
    }
    #[test]
    fn ticker_order_and_endpoint_checks() {
        assert_eq!(
            symbols(&json!({"symbols":["x","Y","$X"]})).unwrap(),
            vec!["X", "Y"]
        );
        assert!(symbols(&json!({"symbols":["x","bad/path"]})).is_err());
        assert!(endpoint(&json!({"endpoint":"https://localhost:8000/a"})).is_err());
        assert!(endpoint(&json!({"endpoint":"https://example.invalid/subscription"})).is_ok());
    }
}
