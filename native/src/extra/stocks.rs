use super::*;
use chrono::{Datelike, Duration};
use futures_util::{StreamExt, stream};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration as Timeout, Instant};
use tokio::sync::OnceCell;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/stocks/{symbol}", get(stock))
        .route("/api/trades/high-volume", get(volume))
        .route("/api/trades/outlook", get(outlook))
        .route("/api/trades/search-interest", get(interest))
}
include!("../bin/jobs/sources/quotes.rs");
fn symbols(q: &Params) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let result = q
        .get("symbols")
        .into_iter()
        .flat_map(|s| s.split(','))
        .filter_map(normalize)
        .filter(|s| seen.insert(s.clone()))
        .take(41)
        .collect::<Vec<_>>();
    if result.is_empty() || result.len() > 40 {
        Err(BAD)
    } else {
        Ok(result)
    }
}
// Chart arrays are parallel. A missing close or volume must not shift the
// values on the following dates. Never combine prices from different feeds.
fn chart_bars(symbol: &str, data: &V, today: NaiveDate) -> Vec<Bar> {
    let result = &data["chart"]["result"][0];
    let meta = &result["meta"];
    if meta["symbol"].as_str() != Some(symbol)
        || meta["currency"] != "USD"
        || !matches!(meta["instrumentType"].as_str(), Some("EQUITY" | "ETF"))
    {
        return vec![];
    }
    let quote = &result["indicators"]["quote"][0];
    let mut bars = BTreeMap::new();
    for (i, time) in result["timestamp"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(date) = time
            .as_i64()
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        else {
            continue;
        };
        let day = date.date_naive();
        let (Some(close), Some(volume)) = (number(&quote["close"][i]), number(&quote["volume"][i]))
        else {
            continue;
        };
        if close <= 0. || volume < 0. || day > today || day < today - Duration::days(1450) {
            continue;
        }
        bars.insert(
            day,
            Bar {
                day,
                close,
                volume: Some(volume),
                high: number(&quote["high"][i]),
                low: number(&quote["low"][i]),
            },
        );
    }
    bars.into_values().collect()
}
// All visitors see the same public series. Coalesce simultaneous lookups
// across rankings, the outlook and hover charts. A cancelled task releases
// the cell for a waiter, and a provider failure never poisons the next retry.
type DailySeries = Arc<OnceCell<Vec<Bar>>>;
static HISTORIES: LazyLock<Mutex<HashMap<String, (Instant, DailySeries)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
async fn daily(symbol: &str) -> Vec<Bar> {
    let Some(symbol) = normalize(symbol) else {
        return Vec::new();
    };
    let series = {
        let now = Instant::now();
        let mut cache = HISTORIES.lock().unwrap_or_else(|err| err.into_inner());
        cache.retain(|_, (expiry, entry)| {
            *expiry > now && entry.get().is_none_or(|bars| !bars.is_empty())
        });
        if cache.len() >= 256
            && !cache.contains_key(&symbol)
            && let Some(key) = cache
                .iter()
                .min_by_key(|(_, (expires, _))| *expires)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&key);
        }
        cache
            .entry(symbol.clone())
            .or_insert_with(|| (now + Timeout::from_secs(600), Arc::new(OnceCell::new())))
            .1
            .clone()
    };
    series.get_or_init(|| load_daily(&symbol)).await.clone()
}
async fn load_daily(symbol: &str) -> Vec<Bar> {
    let today = Utc::now().date_naive();
    let mut bars = tokio::time::timeout(Timeout::from_secs(2), history(symbol, "stocks", 1450))
        .await
        .unwrap_or_default();
    bars.retain(|b| b.volume.is_some() && b.close > 0.);
    if !bars.is_empty() {
        return bars;
    }
    // Nasdaq sometimes returns no history even for listed stocks. Use a
    // bounded, cached daily series, including US share classes such as BRK.B.
    let key = symbol.replace('.', "-");
    let url =
        format!("https://query1.finance.yahoo.com/v8/finance/chart/{key}?interval=1d&range=5y");
    if let Some(data) = external::json(&url, 0).await {
        let alternate = chart_bars(&key, &data, today);
        if !alternate.is_empty() {
            return alternate;
        }
    }
    let mut bars = tokio::time::timeout(Timeout::from_secs(2), history(symbol, "etf", 1450))
        .await
        .unwrap_or_default();
    bars.retain(|b| b.volume.is_some() && b.close > 0.);
    bars
}
async fn stock(Path(symbol): Path<String>) -> Result<Response> {
    let symbol = normalize(&symbol).ok_or(BAD)?;
    let (quote, mut bars) = tokio::join!(
        tokio::time::timeout(Timeout::from_secs(3), identify(&symbol)),
        daily(&symbol)
    );
    let mut q = if let Ok(Some((_, quote))) = quote {
        quote
    } else {
        // When live quotes are unavailable, label the last daily close and
        // keep the chart useful without inventing a current market price.
        let last = bars
            .last()
            .filter(|b| b.day >= Utc::now().date_naive() - Duration::days(7))
            .ok_or(MISSING)?;
        let previous = bars.iter().rev().nth(1);
        json!({"symbol":symbol,"name":symbol,"price":last.close,"priceDate":last.day,"delayed":true,
            "change":previous.map(|b|last.close-b.close),"changePercent":previous.map(|b|(last.close/b.close-1.)*100.)})
    };
    let start = Utc::now().date_naive() - Duration::days(366);
    bars.retain(|b| b.day >= start);
    let closes = bars
        .into_iter()
        .map(|b| {
            let mut row = json!({"day":b.day,"close":b.close});
            if let Some(h) = b.high {
                row["high"] = h.into()
            }
            if let Some(l) = b.low {
                row["low"] = l.into()
            }
            row
        })
        .collect::<Vec<_>>();
    q["closes"] = closes.into();
    if let Some(m) = q.as_object_mut() {
        m.remove("marketStatus");
        m.remove("asOf");
    }
    Ok((
        [(
            header::CACHE_CONTROL,
            "public, max-age=300, stale-while-revalidate=600",
        )],
        Json(q),
    )
        .into_response())
}
async fn interest(State(app): State<App>, Query(q): Query<Params>) -> Result<Response> {
    let symbols = symbols(&q)?;
    let saved=rows(&app,r#"SELECT symbol,series FROM "StockSearchInterest" WHERE symbol=ANY($1::text[]) AND days=3 AND "utcReadDateTime">now()-interval '36 hours'"#,&[&symbols]).await?;
    let mut series = json!({});
    for symbol in symbols {
        series[symbol] = V::Null;
    }
    for row in saved {
        if let Some(sym) = row["symbol"].as_str() {
            series[sym] = row["series"].clone()
        }
    }
    Ok(Json(json!({"series":series})).into_response())
}
fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}
fn actual(bars: &[Bar], week: NaiveDate) -> Option<f64> {
    let before = bars.iter().rev().find(|b| b.day < week && b.close > 0.)?;
    let last = bars
        .iter()
        .rev()
        .find(|b| b.day >= week && monday(b.day) == week)?;
    Some(last.close / before.close - 1.)
}
fn trend(bars: &[Bar]) -> V {
    let mut result = None;
    let mut days = 0;
    for pair in bars.windows(2).rev() {
        let delta = pair[1].close - pair[0].close;
        if delta == 0. {
            break;
        }
        let direction = if delta > 0. { "up" } else { "down" };
        if result.is_some_and(|prev| prev != direction) {
            break;
        }
        result = Some(direction);
        days += 1;
    }
    result
        .map(|dir| json!({"dir":dir,"days":days}))
        .unwrap_or(V::Null)
}
fn above(bars: &[Bar]) -> Option<f64> {
    let mut weeks = BTreeMap::new();
    for bar in bars {
        weeks.insert(monday(bar.day), bar.close);
    }
    if weeks.len() < 200 {
        return None;
    }
    let avg = weeks.values().rev().take(200).sum::<f64>() / 200.;
    if avg > 0. {
        Some(bars.last()?.close / avg - 1.)
    } else {
        None
    }
}
fn hits(bars: &[Bar], since: NaiveDate) -> Vec<V> {
    let mut out = Vec::new();
    for i in (50..bars.len()).rev() {
        let bar = &bars[i];
        if bar.day < since {
            break;
        }
        let prev = bars[i - 1].close;
        let avg = bars[i - 50..i].iter().filter_map(|b| b.volume).sum::<f64>() / 50.;
        let volume = bar.volume.unwrap_or(0.);
        if prev <= 0. || prev == bar.close || bar.close <= 0. || avg <= 0. || volume < 2. * avg {
            continue;
        }
        let mut up = 0;
        let mut down = 0;
        for pair in bars[i..].windows(2) {
            if pair[1].close > pair[0].close {
                up += 1
            } else if pair[1].close < pair[0].close {
                down += 1
            }
        }
        out.push(json!({"day":bar.day,"change":bar.close/prev-1.,"multiple":volume/avg,"sinceChange":bars[bars.len()-1].close/bar.close-1.,"up":up,"down":down}))
    }
    out
}
async fn weekly(app: &App, week: NaiveDate, symbols: &[String]) -> Result<HashMap<String, V>> {
    let data=rows(app,r#"SELECT symbol,"predictedPct"::float8 AS predicted,"latestPredictedPct"::float8 AS "latestPredicted",reason,"utcCreatedDateTime" AS "predictedAt","utcGeneratedDateTime" AS "updatedAt" FROM "StockWeekForecast" WHERE "weekOf"=$1 AND symbol=ANY($2::text[])"#,&[&week,&symbols]).await?;
    let mut out = HashMap::new();
    for mut row in data {
        timestamp(&mut row, "predictedAt");
        timestamp(&mut row, "updatedAt");
        if let Some(V::String(symbol)) = row.as_object_mut().and_then(|m| m.remove("symbol")) {
            out.insert(symbol, row);
        }
    }
    Ok(out)
}
fn week_json(f: Option<&V>, bars: &[Bar], week: NaiveDate) -> V {
    let f = f.unwrap_or(&V::Null);
    json!({"predicted":f["predicted"],"latestPredicted":f["latestPredicted"],"actual":actual(bars,week),"reason":f["reason"],"predictedAt":f["predictedAt"],"updatedAt":f["updatedAt"]})
}
async fn volume(State(app): State<App>, Query(p): Query<Params>) -> Result<Response> {
    let symbols = symbols(&p)?;
    let now = Utc::now().date_naive();
    let since = now - Duration::days(i64::from(integer(&p, "days", 14, 84) - 1));
    let week = monday(now);
    let forecasts = weekly(&app, week, &symbols).await?;
    let mut stocks = vec![];
    let mut unchecked = vec![];
    let deadline = tokio::time::Instant::now() + Timeout::from_secs(24);
    let mut results = stream::iter(symbols)
        .map(|s| async move {
            let bars = tokio::time::timeout_at(deadline, daily(&s))
                .await
                .unwrap_or_default();
            (s, bars)
        })
        .buffer_unordered(6);
    while let Some((symbol, bars)) = results.next().await {
        if bars.is_empty() {
            unchecked.push(symbol);
            continue;
        }
        let days = hits(&bars, since);
        if !days.is_empty() {
            stocks.push(json!({"symbol":symbol,"days":days,"trend":trend(&bars),"aboveWeekly":above(&bars),"week":week_json(forecasts.get(&symbol),&bars,week)}));
        }
    }
    Ok(Json(json!({"stocks":stocks,"unchecked":unchecked})).into_response())
}
async fn outlook(State(app): State<App>) -> Result<Response> {
    let mut picks=rows(&app,r#"SELECT side,symbol,name,"weekOf",rationale,evidence,"utcGeneratedDateTime" AS "generatedAt" FROM "StockOutlook" ORDER BY side"#,&[]).await?;
    for pick in &mut picks {
        timestamp(pick, "generatedAt");
        let symbol = pick["symbol"].as_str().ok_or(MISSING)?.to_owned();
        let week = pick["weekOf"]
            .as_str()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .ok_or(MISSING)?;
        let f = weekly(&app, week, std::slice::from_ref(&symbol)).await?;
        pick["week"] = week_json(f.get(&symbol), &daily(&symbol).await, week);
    }
    Ok(public(json!({"picks":picks})))
}

pub(crate) async fn enrich_markets(stocks: Vec<V>) -> Vec<V> {
    let since = Utc::now().date_naive() - Duration::days(13);
    stream::iter(stocks)
        .map(|mut s| async move {
            let bars = daily(s["symbol"].as_str().unwrap_or_default()).await;
            let last = bars.last();
            s["lastDay"] = json!(last.map(|b| b.day));
            s["lastClose"] = json!(last.map(|b| b.close));
            s["fiveSessionChange"] = json!(
                last.zip(bars.iter().rev().nth(5))
                    .filter(|(_, b)| b.close > 0.)
                    .map(|(a, b)| a.close / b.close - 1.)
            );
            s["highVolumeDays"] = json!(hits(&bars, since));
            s["streak"] = if bars.is_empty() {
                V::Null
            } else {
                trend(&bars)
            };
            s["aboveWeekly"] = json!(above(&bars));
            s
        })
        .buffered(6)
        .collect()
        .await
}
pub(crate) async fn signals(symbol: &str) -> Option<Vec<V>> {
    let bars = daily(symbol).await;
    if bars.is_empty() {
        None
    } else {
        Some(hits(&bars, Utc::now().date_naive() - Duration::days(3)))
    }
}
pub(crate) async fn entry_price(symbol: &str, on: NaiveDate) -> Option<f64> {
    daily(symbol)
        .await
        .into_iter()
        .rev()
        .find(|b| b.day <= on && b.day >= on - Duration::days(7))
        .map(|b| b.close)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_keeps_dates_and_volume_aligned() {
        let data = json!({"chart":{"result":[{"meta":{"symbol":"BRK-B","currency":"USD","instrumentType":"EQUITY"},
            "timestamp":[1735689600,1735776000,1735862400,1735948800,1736035200],
            "indicators":{"quote":[{"volume":[128,320,403,null,900],"close":[12,null,14,15,16]}]}}]}});
        let today = NaiveDate::from_ymd_opt(2025, 1, 4).unwrap();
        let bars = chart_bars("BRK-B", &data, today);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[1].day.to_string(), "2025-01-03");
        assert_eq!((bars[1].close, bars[1].volume), (14., Some(403.)));
        assert!(chart_bars("ABC", &data, today).is_empty());
        assert!(chart_bars("BRK-B", &json!({"chart":{"result":null}}), today).is_empty());
    }
    #[test]
    fn quote_parser_and_symbol_bounds() {
        let q=parse_quote("XYZ",&json!({"companyName":"XYZ Common Stock","primaryData":{"lastSalePrice":"$1,025.45","percentageChange":"-3.5%"}})).unwrap();
        assert_eq!(q["price"], 1025.45);
        assert_eq!(q["name"], "XYZ");
        assert_eq!(normalize(" $Ab.c ").as_deref(), Some("AB.C"));
        assert!(normalize("A/B").is_none());
    }
    #[test]
    fn history_and_volume() {
        let day = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let mut bars = (0..53)
            .map(|i| Bar {
                day: day + Duration::days(i),
                close: 100. + i as f64,
                high: None,
                low: None,
                volume: Some(100.),
            })
            .collect::<Vec<_>>();
        bars[50].volume = Some(200.);
        let hits = hits(&bars, day);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["up"], 2);
        assert_eq!(trend(&bars)["days"], 52);
        assert!(above(&bars).is_none());
    }
}
