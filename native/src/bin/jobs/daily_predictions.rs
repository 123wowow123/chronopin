//! Daily prediction discovery, initial odds snapshots, and settlement.
use super::*;
use crate::sources::{market_json, market_key, prediction_odds};
use chrono::{DateTime, SecondsFormat, Utc};
use std::collections::{BTreeMap, BTreeSet};
#[path = "daily_predictions/scan.rs"]
mod scan;
const KALSHI: &str = "https://api.elections.kalshi.com/trade-api/v2";
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn when(s: &str) -> Option<DateTime<Utc>> {
    s.parse().ok()
}
fn token(s: &str) -> bool {
    (1..=256).contains(&s.len())
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn probability(v: &Value) -> Option<f64> {
    number(v).filter(|n| (0.0..=1.0).contains(n))
}
fn settled(rows: &[Value]) -> &'static str {
    if rows
        .iter()
        .any(|o| probability(&o["probability"]).is_some_and(|p| p >= 0.99))
    {
        "resolved"
    } else {
        "void"
    }
}
fn candle(c: &Value) -> Option<f64> {
    let last = probability(&c["price"]["close_dollars"])
        .or_else(|| probability(&c["price"]["previous_dollars"]));
    match (
        probability(&c["yes_bid"]["close_dollars"]),
        probability(&c["yes_ask"]["close_dollars"]),
    ) {
        (Some(b), Some(a)) if a >= b && a > 0. => match last {
            Some(p) if (b..=a).contains(&p) => Some(p),
            Some(p) if a - b > 0.5 => Some(p.clamp(b, a)),
            _ => Some(((a + b) * 500_000.).round() / 1_000_000.),
        },
        _ => last,
    }
}
fn latest(v: &Value, at: i64, kalshi: bool, no: bool) -> Option<f64> {
    let (key, time) = if kalshi {
        ("candlesticks", "end_period_ts")
    } else {
        ("history", "t")
    };
    array(&v[key])
        .iter()
        .filter_map(|r| {
            let t = number(&r[time])? as i64;
            if t > at || t < at - 3 * 86400 {
                return None;
            }
            let p = if kalshi {
                candle(r)?
            } else {
                probability(&r["p"])?
            };
            Some((t, if no { 1. - p } else { p }))
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}
async fn previous(history: &str, at: i64, fixture: Option<&Value>) -> Option<f64> {
    let parts = history.split(':').collect::<Vec<_>>();
    let start = at - 3 * 86400;
    let (url, k, no) = match parts.as_slice() {
        ["kalshi", series, ticker, rest @ ..] if token(series) && token(ticker) => (
            format!(
                "{KALSHI}/series/{series}/markets/{ticker}/candlesticks?start_ts={start}&end_ts={at}&period_interval=60"
            ),
            true,
            rest.first() == Some(&"no"),
        ),
        ["polymarket", id] if token(id) => (
            format!(
                "https://clob.polymarket.com/prices-history?market={id}&startTs={start}&endTs={at}&fidelity=60"
            ),
            false,
            false,
        ),
        _ => return None,
    };
    let reply = if let Some(cache) = fixture {
        cache["history"][history].clone()
    } else {
        market_json(&url).await?
    };
    latest(&reply, at, k, no)
}
const LINKS: &str = r#"WITH selected AS (
 SELECT p.id,p."sourceUrl",
 coalesce(p."dateConfidence"='estimated' OR EXISTS(SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND t.name='Predicted'::citext),false) AS predicted,
 ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY r.id) AS refs
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND
 (p."sourceUrl" ~* '(kalshi\.com|polymarket\.(com|us))/' OR EXISTS(SELECT FROM "PinReference" r WHERE r."pinId"=p.id AND r.url ~* '(kalshi\.com|polymarket\.(com|us))/')))
 SELECT s.* FROM selected s WHERE $1::boolean OR s.predicted OR EXISTS(SELECT FROM "PredictionRecord" o WHERE o."pinId"=s.id AND o.status='open')
 ORDER BY CASE WHEN $1 THEN 0 ELSE (SELECT count(*) FROM "PredictionRecord" x WHERE x."pinId"=s.id) END, CASE WHEN $1 THEN s.id ELSE -s.id END LIMIT $2"#;
fn increment(totals: &mut Value, k: &str) {
    totals[k] = json!(totals[k].as_u64().unwrap_or(0) + 1);
}
struct PinMarket<'a> {
    pin: i32,
    predicted: bool,
    url: &'a str,
    source: &'a str,
}

async fn one(
    db: &Client,
    market: PinMarket<'_>,
    historical: bool,
    apply: bool,
    cache: Option<&Value>,
    totals: &mut Value,
) -> Result<()> {
    let PinMarket {
        pin,
        predicted,
        url,
        source,
    } = market;
    let existing = db
        .query_opt(
            r#"SELECT status FROM "PredictionRecord" WHERE "pinId"=$1 AND "marketUrl"=$2"#,
            &[&pin, &url],
        )
        .await?;
    if existing
        .as_ref()
        .is_some_and(|r| historical || r.get::<_, &str>(0) != "open")
        || (!historical && existing.is_none() && !predicted)
    {
        return Ok(());
    }
    let data = if let Some(c) = cache {
        c["odds"][url].clone()
    } else {
        prediction_odds(url).await.unwrap_or_default()
    };
    let outcomes = array(&data["outcomes"]);
    if outcomes.is_empty() {
        return Ok(());
    }
    let closed = data["closed"] == true;
    let snapshot = json!(
        outcomes
            .iter()
            .take(25)
            .map(|r| json!({"label":r["label"],"probability":probability(&r["probability"])}))
            .collect::<Vec<_>>()
    );
    let status = settled(array(&snapshot));
    let question = field(&data, "title");
    let volume = number(&data["volume"]).filter(|v| *v >= 0.);
    let close = when(field(&data, "closeTime"));
    if historical{
        if !closed{increment(totals,"open");return Ok(())}
        let Some(close)=close else{return Ok(())};
        let at=close.timestamp()-7*86400;
        let mut before=vec![];
        for row in outcomes.iter().take(25){
            if let Some(p)=previous(field(row,"history"),at,cache).await{before.push(json!({"label":row["label"],"probability":p}));}
        }
        increment(totals,"markets");
        if before.is_empty(){increment(totals,"noHistory");return Ok(())}
        if !apply||db.execute(r#"INSERT INTO "PredictionRecord"("pinId","marketUrl",source,question,outcomes,volume,"closeTime",status,"finalOutcomes",basis,"utcSnapshotDateTime","utcResolvedDateTime") VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,'historical',to_timestamp($10),$7) ON CONFLICT ("pinId","marketUrl") DO NOTHING"#,&[&pin,&url,&source,&question,&json!(before),&volume,&close,&status,&snapshot,&(at as f64)]).await?==1{increment(totals,"recorded")}
    }else if existing.is_none(){
        if closed{increment(totals,"skipped");return Ok(())}
        if !apply||db.execute(r#"INSERT INTO "PredictionRecord"("pinId","marketUrl",source,question,outcomes,volume,"closeTime") VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT ("pinId","marketUrl") DO NOTHING"#,&[&pin,&url,&source,&question,&snapshot,&volume,&close]).await?==1{increment(totals,"recorded")}
    }else if closed&&(!apply||db.execute(r#"UPDATE "PredictionRecord" SET status=$3,"finalOutcomes"=$4,"utcResolvedDateTime"=now() WHERE "pinId"=$1 AND "marketUrl"=$2 AND status='open'"#,&[&pin,&url,&status,&snapshot]).await?==1){
        increment(totals,if status=="resolved"{"settled"}else{"voided"});
    }
    Ok(())
}
pub(super) async fn call(
    db: &mut Client,
    _root: &Path,
    id: i32,
    tool: &str,
    v: &Value,
) -> Result<Value> {
    let fixture = env::var_os("CHRONOPIN_PREDICTIONS_FILE")
        .map(|path| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(path)?)?) })
        .transpose()?;
    let cache = fixture.as_ref();
    if cache.is_none() && env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Provide CHRONOPIN_PREDICTIONS_FILE for offline replay".into());
    }
    if tool == "prediction_markets" {
        return scan::run(db, id, v, cache).await;
    }
    if tool != "prediction_accuracy" {
        return Err("Unknown prediction tool".into());
    }
    let historical = v["historical"] == true;
    let apply = v["apply"] == true;
    let limit = v["limit"]
        .as_i64()
        .unwrap_or(if historical { 1000 } else { 2000 })
        .clamp(1, 10000);
    let mut totals = if historical {
        json!({"pins":0,"markets":0,"recorded":0,"noHistory":0,"open":0})
    } else {
        json!({"pins":0,"recorded":0,"settled":0,"voided":0,"skipped":0})
    };
    let mut errors = vec![];
    for row in db.query(LINKS, &[&historical, &limit]).await? {
        let pin: i32 = row.get(0);
        let mut seen = BTreeSet::new();
        for url in row
            .get::<_, Option<String>>(1)
            .into_iter()
            .chain(row.get::<_, Vec<String>>(3))
        {
            let Some((source, key)) = market_key(&url) else {
                continue;
            };
            if !seen.insert((source, key)) {
                continue;
            }
            if let Err(e) = one(
                db,
                PinMarket {
                    pin,
                    predicted: row.get(2),
                    url: &url,
                    source,
                },
                historical,
                apply,
                cache,
                &mut totals,
            )
            .await
            {
                errors.push(format!("Pin {pin}: {e}"));
            }
        }
        if !seen.is_empty() {
            increment(&mut totals, "pins")
        }
    }
    if !errors.is_empty() {
        totals["problems"] = json!(errors)
    }
    let event = json!([{"tool":tool,"at":chrono::Utc::now(),"detail":format!("{} pins, {} recorded, historical={historical}, apply={apply}",totals["pins"],totals["recorded"])}]);
    if db
        .execute(
            r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,
            &[&id, &event],
        )
        .await?
        != 1
    {
        return Err("Job already closed".into());
    }
    Ok(totals)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outcomes_and_window() {
        assert_eq!(settled(&[json!({"probability":0.989})]), "void");
        assert_eq!(settled(&[json!({"probability":0.99})]), "resolved");
        let v =
            json!({"history":[{"t":100000,"p":0.4},{"t":300001,"p":0.95},{"t":200000,"p":0.7}]});
        assert_eq!(latest(&v, 300000, false, false), Some(0.7));
        assert_eq!(latest(&v, 800000, false, false), None);
        let v = json!({"candlesticks":[{"end_period_ts":1,"yes_bid":{"close_dollars":"0.20"},"yes_ask":{"close_dollars":"0.30"}}]});
        assert_eq!(latest(&v, 1, true, true), Some(0.75));
    }
}
