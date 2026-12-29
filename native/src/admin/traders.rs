use super::*;
use crate::extra::stocks;
use axum::routing::post;
use futures_util::{StreamExt, stream};
const BAD: S = S::BAD_REQUEST;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/traders", post(insert).put(flush))
        .route("/api/admin/ticker-alerts", post(alerts))
}
async fn require(app: &App, h: &HeaderMap) -> Result<()> {
    let id = actor(app, h, true).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    db.query_opt(
        r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL"#,
        &[&id],
    )
    .await
    .map_err(db_error)?
    .ok_or(S::FORBIDDEN)?;
    Ok(())
}
async fn alerts(State(app): State<App>, h: HeaderMap) -> Result<Json<V>> {
    require(&app, &h).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let symbols = db
        .query(
            r#"SELECT DISTINCT symbol FROM "OwnTicker" ORDER BY symbol"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>();
    drop(db);
    let count = symbols.len();
    let mut sent = 0;
    let mut unchecked = vec![];
    let mut lines = stream::iter(symbols)
        .map(|s| async move {
            let result = stocks::signals(&s).await;
            (s, result)
        })
        .buffered(6);
    while let Some((symbol, result)) = lines.next().await {
        let Some(days) = result else {
            unchecked.push(symbol);
            continue;
        };
        for d in days.iter().rev() {
            let alert = json!({"symbol":symbol,"day":d["day"],"change":d["change"],"multiple":d["multiple"]});
            let db = app.pool.get().await.map_err(db_error)?;
            let ids=db.query(r#"INSERT INTO "Notification" ("userId","actorId",type,ticker) SELECT t."userId",t."userId",'ticker',$2::jsonb FROM "OwnTicker" t JOIN "User" u ON u.id=t."userId" AND u."utcDeletedDateTime" IS NULL WHERE t.symbol=$1 AND (t."utcCreatedDateTime" AT TIME ZONE 'America/New_York')::date<=($2->>'day')::date ON CONFLICT DO NOTHING RETURNING "userId""#,&[&symbol,&alert]).await.map_err(db_error)?.into_iter().map(|r|r.get::<_,i32>(0)).collect::<Vec<_>>();
            drop(db);
            sent += ids.len();
            let body = format!(
                "{:+.2}% on {:.1}× normal volume",
                d["change"].as_f64().unwrap_or_default() * 100.,
                d["multiple"].as_f64().unwrap_or_default()
            );
            push::send(&app,&ids,&json!({"title":symbol,"body":body,"url":"/trades","tag":format!("ticker-{symbol}-{}",d["day"])})).await;
        }
    }
    Ok(Json(
        json!({"symbols":count,"unchecked":unchecked,"sent":sent}),
    ))
}
fn position(raw: &V) -> Result<V> {
    let text = |k: &str| raw[k].as_str().unwrap_or_default().trim();
    let slug = text("traderSlug");
    let name = text("traderName");
    let ticker = text("ticker").to_ascii_uppercase();
    let day = text("tradeDate")
        .parse::<chrono::NaiveDate>()
        .map_err(|_| BAD)?;
    if slug.is_empty()
        || slug.len() > 120
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        || name.chars().count() > 200
        || ticker.is_empty()
        || ticker.len() > 24
        || !ticker
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        || text("summary").is_empty()
        || !matches!(text("action"), "buy" | "sell" | "hold" | "swap")
        || !matches!(text("instrument"), "stock" | "put" | "call" | "short")
        || crate::media::import::address(text("sourceUrl"))?.scheme() != "https"
    {
        return Err(BAD);
    }
    let strike = raw["strikePrice"].as_f64().filter(|n| *n > 0.);
    let expiry = text("expirationDate").parse::<chrono::NaiveDate>().ok();
    Ok(
        json!({"traderSlug":slug,"traderName":if name.is_empty(){slug}else{name},"ticker":ticker,"tradeDate":day,"instrument":text("instrument"),"action":text("action"),"sourceUrl":text("sourceUrl"),"summary":text("summary"),"sourceTitle":text("sourceTitle"),"strikePrice":strike,"expirationDate":expiry}),
    )
}
async fn insert(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<(S, Json<V>)> {
    require(&app, &h).await?;
    let mut items = v["positions"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or(BAD)?
        .iter()
        .map(position)
        .collect::<Result<Vec<_>>>()?;
    for item in &mut items {
        if item["action"] != "hold" {
            let date = serde_json::from_value(item["tradeDate"].clone()).map_err(|_| BAD)?;
            item["entryPrice"] =
                json!(stocks::entry_price(item["ticker"].as_str().ok_or(BAD)?, date).await)
        }
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let added=db.query(r#"INSERT INTO "TraderPosition" ("traderSlug","traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle","entryPrice","strikePrice","expirationDate")
 SELECT "traderSlug","traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle","entryPrice","strikePrice","expirationDate" FROM jsonb_populate_recordset(NULL::"TraderPosition",$1) ON CONFLICT DO NOTHING RETURNING id"#,&[&json!(items)]).await.map_err(db_error)?.into_iter().map(|r|r.get::<_,i32>(0)).collect::<Vec<_>>();
    drop(db);
    if v["push"] != false && push::enabled() {
        for id in &added {
            deliver(&app, *id).await?;
        }
    }
    Ok((
        if added.is_empty() { S::OK } else { S::CREATED },
        Json(json!({"added":added,"skipped":items.len()-added.len()})),
    ))
}
async fn flush(State(app): State<App>, h: HeaderMap) -> Result<Json<V>> {
    require(&app, &h).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"SELECT id FROM "TraderPosition" WHERE "utcPushedDateTime" IS NULL ORDER BY "tradeDate",id"#,&[]).await.map_err(db_error)?;
    drop(db);
    let mut sent = 0;
    if push::enabled() {
        for r in &rows {
            sent += deliver(&app, r.get(0)).await?;
        }
    }
    Ok(Json(json!({"positions":rows.len(),"deliveries":sent})))
}
async fn deliver(app: &App, id: i32) -> Result<usize> {
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let Some(r)=tx.query_opt(r#"SELECT "traderName",action,ticker,left(summary,140),"traderSlug" FROM "TraderPosition" WHERE id=$1 AND "utcPushedDateTime" IS NULL FOR UPDATE SKIP LOCKED"#,&[&id]).await.map_err(db_error)?else{return Ok(0)};
    let users=tx.query(r#"SELECT "userId" FROM "PremiumSubscription" WHERE status IN ('active','trialing','past_due') OR (status='canceled' AND "currentPeriodEnd">now()) UNION SELECT "userId" FROM "PrepaidPlan" WHERE plan IN ('premium','bundle') AND "utcEndDateTime">now()"#,&[]).await.map_err(db_error)?.into_iter().map(|r|r.get::<_,i32>(0)).collect::<Vec<_>>();
    let verb = match r.get::<_, &str>(1) {
        "buy" => "bought",
        "sell" => "sold",
        "hold" => "is holding",
        _ => "swapped into",
    };
    let payload = json!({"title":format!("{} {verb} {}",r.get::<_,&str>(0),r.get::<_,&str>(2)),"body":r.get::<_,&str>(3),"tag":format!("trader-{id}"),"url":format!("/person/{}#premium-trades",r.get::<_,&str>(4))});
    let sent = push::send(app, &users, &payload).await;
    tx.execute(
        r#"UPDATE "TraderPosition" SET "utcPushedDateTime"=now() WHERE id=$1"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(sent)
}
