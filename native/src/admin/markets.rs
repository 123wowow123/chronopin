use super::*;
use crate::extra::stocks;
use axum::routing::{post, put};
use chrono::{Datelike, NaiveDate, Weekday};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
const BAD: S = S::BAD_REQUEST;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/stock-search-interest", post(save))
        .route("/api/admin/stock-outlook", get(evidence).post(save))
        .route("/api/admin/stock-week-forecast", post(save))
        .route("/api/pins/sentiments", put(sentiments))
}
async fn evidence(State(app): State<App>, h: HeaderMap) -> Result<Json<V>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, user, false).await? {
        return Err(S::FORBIDDEN);
    }
    let stocks = tx
        .query(include_str!("market.sql"), &[])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    let current:V=tx.query_one(r#"SELECT coalesce(json_agg(r),'[]') FROM (SELECT side,symbol,name,"weekOf",rationale,evidence,"utcGeneratedDateTime" AS "generatedAt" FROM "StockOutlook" ORDER BY side) r"#,&[]).await.map_err(db_error)?.get(0);
    tx.commit().await.map_err(db_error)?;
    drop(db);
    Ok(Json(
        json!({"stocks":stocks::enrich_markets(stocks).await,"current":current}),
    ))
}
fn day(v: &V) -> Result<NaiveDate> {
    v.as_str()
        .filter(|s| s.len() == 10)
        .and_then(|s| s.parse().ok())
        .ok_or(BAD)
}
fn symbol(v: &V) -> Result<String> {
    v["symbol"].as_str().and_then(stocks::normalize).ok_or(BAD)
}
fn text(v: &V, min: usize, max: usize) -> Result<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| (min..=max).contains(&s.chars().count()))
        .ok_or(BAD)
}
async fn save(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(body): Json<V>,
) -> Result<(S, Json<V>)> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, user, false).await? {
        return Err(S::FORBIDDEN);
    }
    let mut saved = 0;
    if uri.path().ends_with("interest") {
        for (raw, line) in body["series"].as_object().ok_or(BAD)? {
            let Some(ticker) = stocks::normalize(raw) else {
                continue;
            };
            if !line.as_array().is_some_and(|a| {
                (2..=74).contains(&a.len())
                    && a.iter()
                        .all(|v| v.as_f64().is_some_and(|n| (0.0..=100.).contains(&n)))
            }) {
                continue;
            }
            tx.execute(r#"INSERT INTO "StockSearchInterest" (symbol,days,series,"utcReadDateTime") VALUES ($1,3,$2,now()) ON CONFLICT(symbol) DO UPDATE SET days=3,series=excluded.series,"utcReadDateTime"=now()"#,&[&ticker,line]).await.map_err(db_error)?;
            saved += 1;
        }
    } else if uri.path().ends_with("forecast") {
        for v in body["forecasts"]
            .as_array()
            .filter(|a| a.len() <= 60)
            .ok_or(BAD)?
        {
            let sym = symbol(v)?;
            let week = day(&v["weekOf"])?;
            if week.weekday() != Weekday::Mon {
                return Err(BAD);
            }
            let pct = v["predictedPct"]
                .as_f64()
                .filter(|n| (-100.0..=500.).contains(n))
                .ok_or(BAD)?;
            let reason = text(&v["reason"], 30, 400)?;
            tx.execute(r#"INSERT INTO "StockWeekForecast" (symbol,"weekOf","predictedPct",reason,"utcCreatedDateTime","utcGeneratedDateTime") VALUES($1,$2,round($3::float8::numeric,2),$4,now(),now()) ON CONFLICT(symbol,"weekOf") DO UPDATE SET "latestPredictedPct"=excluded."predictedPct",reason=excluded.reason,"utcGeneratedDateTime"=now()"#,&[&sym,&week,&pct,&reason]).await.map_err(db_error)?;
            saved += 1;
        }
    } else {
        let mut sides = HashSet::new();
        let mut symbols = HashSet::new();
        for v in body["picks"]
            .as_array()
            .filter(|a| a.len() <= 2)
            .ok_or(BAD)?
        {
            let sym = symbol(v)?;
            let side = v["side"].as_str().ok_or(BAD)?;
            if !matches!(side, "bullish" | "bearish")
                || !sides.insert(side)
                || !symbols.insert(sym.clone())
            {
                return Err(BAD);
            }
            let week = day(&v["weekOf"])?;
            let name = v["name"]
                .as_str()
                .map(|s| s.trim().chars().take(255).collect::<String>());
            let reason = text(&v["rationale"], 40, 600)?;
            let mut ids = HashSet::new();
            let mut evidence = vec![];
            for e in v["evidence"].as_array().ok_or(BAD)? {
                let id = e["pinId"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or(BAD)?;
                if !ids.insert(id) {
                    continue;
                }
                let title:String=tx.query_opt(r#"SELECT left(title,200) FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&id]).await.map_err(db_error)?.ok_or(BAD)?.get(0);
                evidence.push(json!({"pinId":id,"title":title}));
                if evidence.len() == 6 {
                    break;
                }
            }
            if evidence.is_empty() {
                return Err(BAD);
            }
            for sql in [include_str!("pick0.sql"), include_str!("pick1.sql")] {
                tx.execute(sql, &[&side, &sym, &name, &week, &reason, &json!(evidence)])
                    .await
                    .map_err(db_error)?;
            }
            saved += 1;
        }
    }
    if saved == 0 {
        return Err(BAD);
    }
    tx.commit().await.map_err(db_error)?;
    Ok((S::CREATED, Json(json!({"saved":saved}))))
}
async fn sentiments(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin=tx.query_opt(r#"SELECT role='admin' FROM "User" WHERE id=$1 AND role IN ('admin','user') AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&user]).await.map_err(db_error)?.ok_or(S::FORBIDDEN)?.get::<_,bool>(0);
    let mut saved = 0;
    let mut refused = vec![];
    for r in v.as_array().filter(|a| a.len() <= 200).ok_or(BAD)? {
        let reject = |reason: &str| json!({"id":r["id"],"reason":reason});
        let (Some(id), Some(score), Some(given)) = (
            r["id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|i| *i > 0),
            r["sentiment"].as_f64(),
            r["textHash"].as_str().filter(|h| !h.is_empty()),
        ) else {
            refused.push(reject("invalid"));
            continue;
        };
        let Some(row)=tx.query_opt(r#"SELECT "userId",title,description FROM "Pin" WHERE id=$1 AND "companyId" IS NOT NULL AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await.map_err(db_error)?else{refused.push(reject("not a live company pin"));continue};
        if !admin && row.get::<_, Option<i32>>(0) != Some(user) {
            refused.push(reject("not your pin"));
            continue;
        }
        let hash = hex::encode(Sha256::digest(format!(
            "{}\n{}",
            row.get::<_, &str>(1),
            row.get::<_, Option<&str>>(2).unwrap_or_default()
        )));
        if given.len() < 12 || !hash.starts_with(given) {
            refused.push(reject("text changed"));
            continue;
        }
        let product = r["product"]
            .as_str()
            .map(|s| {
                s.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .collect::<String>()
            })
            .filter(|s| !matches!(s.to_lowercase().as_str(), "" | "none" | "null" | "n/a"));
        let ph = r["product"].is_string().then_some(&hash);
        let val = ((score.clamp(-1., 1.) * 100. + 0.5).floor() / 100.) as f32;
        tx.execute(r#"INSERT INTO "PinSentiment" ("pinId",sentiment,"textHash","utcScoredDateTime",product,"productHash") VALUES($1,$2,$3,now(),$4,$5) ON CONFLICT ("pinId") DO UPDATE SET sentiment=excluded.sentiment,"textHash"=excluded."textHash","utcScoredDateTime"=now(),product=excluded.product,"productHash"=excluded."productHash""#,&[&id,&val,&hash,&product,&ph]).await.map_err(db_error)?;
        saved += 1;
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if saved > 0 {
        timeline::invalidate(&app).await
    }
    Ok(Json(json!({"saved":saved,"refused":refused})))
}
