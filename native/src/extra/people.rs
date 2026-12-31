use super::*;
use crate::traders::{ALIASES, MOVES, canonical};
use chrono::Duration;
use futures_util::{StreamExt, stream};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/people/{id}/trade-watch", get(watch))
        .route("/api/people/trade-watch", get(watch_all))
        .route("/api/people/sidebar", get(sidebar))
        .route("/api/traders/recent", get(recent))
        .route("/api/traders/{slug}", get(trader))
}
async fn watch(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    let sql = concat!(
        include_str!("watch.sql"),
        " WHERE EXISTS (SELECT 1 FROM \"Person\" WHERE id=$1)"
    );
    let mut data = rows(&app, sql, &[&id, &user]).await?.pop().ok_or(MISSING)?;
    data["personId"] = id.into();
    Ok(private(data))
}
async fn watch_all(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    Ok(private(
        rows(&app, include_str!("watch_all.sql"), &[&user])
            .await?
            .pop()
            .ok_or(MISSING)?,
    ))
}
pub(super) async fn premium(app: &App, id: i32) -> Result<bool> {
    if id <= 0 {
        return Ok(false);
    }
    let sql = r#"SELECT 1 FROM "User" u WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL AND (
 u.role='admin' OR EXISTS(SELECT 1 FROM "PremiumSubscription" s WHERE s."userId"=u.id AND
 (s.status IN ('active','trialing','past_due') OR (s.status='canceled' AND s."currentPeriodEnd">now())))
 OR EXISTS (SELECT 1 FROM "PrepaidPlan" p WHERE p."userId"=u.id AND p.plan IN ('premium','bundle') AND p."utcEndDateTime">now()))"#;
    let db = app.db().await?;
    Ok(db.query_opt(sql, &[&id]).await.map_err(db_error)?.is_some())
}
const COLUMNS: &str = r#"id,slug AS "traderSlug",name AS "traderName",ticker,instrument,action,"tradeDate",summary,"sourceUrl","sourceTitle","entryPrice"::float8 AS "entryPrice","strikePrice"::float8 AS "strikePrice","expirationDate""#;
fn rounded(n: f64) -> f64 {
    (n * 10. + 0.5).floor() / 10.
}
fn estimate(p: &V, last: f64) -> Option<f64> {
    let entry = p["entryPrice"].as_f64().filter(|&n| n > 0.)?;
    let inverse =
        matches!(p["instrument"].as_str(), Some("put" | "short")) ^ (p["action"] == "sell");
    Some(rounded(
        (last - entry) / entry * if inverse { -100. } else { 100. },
    ))
}
fn valuation(p: &mut V, price: Option<f64>, history: &[stocks::Bar], full: bool) {
    let day = p["tradeDate"]
        .as_str()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    if full
        && p["entryPrice"].is_null()
        && let Some(day) = day
    {
        p["entryPrice"] = history
            .iter()
            .rev()
            .find(|b| b.day <= day)
            .map(|b| b.close)
            .into()
    }
    p["lastPrice"] = price.into();
    p["estimatedPnlPercent"] = price.and_then(|n| estimate(p, n)).into();
    if !full {
        return;
    }
    let mut gain = 0.0_f64;
    let mut loss = 0.0_f64;
    let mut any = false;
    let mut record = |price: f64| {
        if let Some(v) = estimate(p, price) {
            gain = gain.max(v);
            loss = loss.min(v);
            any = true
        }
    };
    if let Some(day) = day {
        for b in history.iter().filter(|b| b.day >= day) {
            record(b.close);
            if b.day > day {
                if let Some(n) = b.high {
                    record(n)
                }
                if let Some(n) = b.low {
                    record(n)
                }
            }
        }
    }
    if let Some(n) = price {
        record(n)
    }
    p["maxGainPercent"] = any.then_some(gain).into();
    p["maxDrawdownPercent"] = any.then_some(loss).into();
}
async fn prices(mut data: Vec<V>, full: bool) -> Vec<V> {
    let symbols = data
        .iter()
        .filter(|p| full || p["entryPrice"].as_f64().is_some_and(|x| x > 0.))
        .filter_map(|p| p["ticker"].as_str().map(String::from))
        .collect::<HashSet<_>>();
    // Quotes in the navbar and sidebar are optional. A slow provider should
    // never hold the whole menu open for a separate timeout per ticker.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let quotes = stream::iter(symbols)
        .map(|ticker| async move {
            let quote = if full {
                stocks::identify(&ticker).await
            } else if tokio::time::Instant::now() < deadline {
                tokio::time::timeout_at(deadline, stocks::identify(&ticker))
                    .await
                    .unwrap_or_default()
            } else {
                None
            };
            let mut bars = vec![];
            let mut price = None;
            if let Some((class, q)) = quote {
                price = q["price"].as_f64();
                if full {
                    bars = stocks::history(&ticker, class, 3653).await;
                }
            }
            (ticker, (price, bars))
        })
        .buffer_unordered(6)
        .collect::<HashMap<_, _>>()
        .await;
    for row in &mut data {
        let (price, bars) = quotes
            .get(row["ticker"].as_str().unwrap_or_default())
            .map(|(p, v)| (*p, v.as_slice()))
            .unwrap_or((None, &[]));
        valuation(row, price, bars, full)
    }
    data
}
async fn positions(app: &App, since: NaiveDate, limit: i64) -> Result<Vec<V>> {
    let sql = format!(
        r#"{MOVES} SELECT {COLUMNS} FROM moves WHERE "tradeDate">=$2::date ORDER BY "tradeDate" DESC,id DESC LIMIT $3"#
    );
    Ok(prices(rows(app, &sql, &[&*ALIASES, &since, &limit]).await?, false).await)
}
async fn recent(State(app): State<App>, h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    if !premium(&app, user).await? {
        return Ok(private(
            json!({"locked":true,"signedIn":user>0,"positions":[]}),
        ));
    }
    let since = q
        .get("since")
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .unwrap_or_else(|| (Utc::now() - Duration::hours(36)).date_naive());
    Ok(private(
        json!({"locked":false,"signedIn":true,"positions":positions(&app,since,50).await?}),
    ))
}
async fn trader(
    State(app): State<App>,
    h: HeaderMap,
    Path(slug): Path<String>,
) -> Result<Response> {
    let user = auth::viewer(&app, &h).await?;
    let slug = canonical(&slug);
    if !premium(&app, user).await? {
        let counts = rows(
            &app,
            &format!("{MOVES} SELECT count(*)::integer AS n FROM moves WHERE slug=$2"),
            &[&*ALIASES, &slug],
        )
        .await?;
        return Ok(private(json!({"locked":true,"count":counts[0]["n"]})));
    }
    let sql = format!(
        r#"{MOVES} SELECT {COLUMNS} FROM moves WHERE slug=$2 ORDER BY "tradeDate" DESC,id DESC"#
    );
    let positions = prices(rows(&app, &sql, &[&*ALIASES, &slug]).await?, true).await;
    let opening: Vec<_> = positions
        .iter()
        .filter(|p| matches!(p["action"].as_str(), Some("buy" | "swap")))
        .filter_map(|p| p["estimatedPnlPercent"].as_f64())
        .collect();
    let average =
        (!opening.is_empty()).then(|| rounded(opening.iter().sum::<f64>() / opening.len() as f64));
    Ok(private(
        json!({"locked":false,"count":positions.len(),"averagePnlPercent":average,"positions":positions}),
    ))
}
async fn following(app: &App, user: i32) -> Result<V> {
    let mut data=rows(app,r#"SELECT f.id AS "followId",u.id,u."userName",u."pictureUrl",count(*) OVER () AS total
 FROM "Follow" f JOIN "User" u ON u.id=f."followeeId" WHERE f."followerId"=$1 AND f."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL ORDER BY f.id DESC LIMIT 30"#,&[&user]).await?;
    let total = data
        .first()
        .and_then(|v| v["total"].as_i64())
        .unwrap_or_default();
    let next = if total > 30 {
        data.last().map(|v| v["followId"].clone())
    } else {
        None
    };
    for row in &mut data {
        if let Some(o) = row.as_object_mut() {
            o.remove("total");
            o.remove("followId");
        }
    }
    Ok(json!({"following":data,"total":total,"next":next}))
}
async fn moves(app: &App, user: i32) -> Result<V> {
    let recent = (Utc::now() - Duration::days(14)).date_naive();
    if !premium(app, user).await? {
        return Ok(json!({"locked":true,"recentSince":recent,"positions":[],"people":{}}));
    }
    let data = positions(app, NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(), 100).await?;
    let slugs = data
        .iter()
        .filter_map(|v| v["traderSlug"].as_str())
        .collect::<Vec<_>>();
    let list=rows(app,r#"SELECT p.slug,p.id,EXISTS(SELECT 1 FROM "PersonTradeWatch" w WHERE w."userId"=$2 AND w."personId"=p.id AND w."utcDeletedDateTime" IS NULL) AS watching FROM "Person" p WHERE p.slug=ANY($1::text[])"#,&[&slugs,&user]).await?;
    let mut people = json!({});
    for p in list {
        if let Some(slug) = p["slug"].as_str() {
            people[slug] = json!({"id":p["id"],"watching":p["watching"]})
        }
    }
    Ok(json!({"locked":false,"recentSince":recent,"positions":data,"people":people}))
}
async fn sidebar(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let user = actor(&app, &h, false).await?;
    let args: &[&(dyn ToSql + Sync)] = &[&user];
    let watched: &[&(dyn ToSql + Sync)] = &[&user, &true, &15_i32];
    let all: &[&(dyn ToSql + Sync)] = &[&user, &false, &15_i32];
    let pins: &[&(dyn ToSql + Sync)] = &[&user, &8_i64];
    let (
        status,
        watched_people,
        users,
        mut watched_trades,
        mut recent_trades,
        recent_pins,
        traders,
    ) = tokio::try_join!(
        rows(&app, include_str!("watch_all.sql"), args),
        rows(&app, include_str!("watch_people.sql"), args),
        following(&app, user),
        rows(&app, include_str!("filings.sql"), watched),
        rows(&app, include_str!("filings.sql"), all),
        rows(&app, include_str!("watch_pins.sql"), pins),
        moves(&app, user)
    )?;
    for row in watched_trades.iter_mut().chain(&mut recent_trades) {
        timestamp(row, "utcCreatedDateTime")
    }
    Ok(private(
        json!({"watchingAll":status[0]["watching"],"watcherCount":status[0]["watcherCount"],"watchedPeople":watched_people,"followingUsers":users,"watchedTrades":watched_trades,"recentTrades":recent_trades,"recentPins":recent_pins,"traderMoves":traders}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_direction_and_latest_quote() {
        let mut p = json!({"instrument":"put","entryPrice":100,"action":"buy"});
        assert_eq!(estimate(&p, 90.), Some(10.));
        p["action"] = "sell".into();
        valuation(&mut p, Some(90.), &[], true);
        assert_eq!(p["estimatedPnlPercent"], -10.);
        assert_eq!(p["maxGainPercent"], 0.);
        assert_eq!(p["maxDrawdownPercent"], -10.);
        p["entryPrice"] = V::Null;
        assert_eq!(estimate(&p, 0.), None)
    }
}
