use super::*;
use chrono::{Datelike, Duration};
use futures_util::{StreamExt, stream};
use std::collections::BTreeMap;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/stocks/{symbol}", get(stock))
        .route("/api/trades/high-volume", get(volume))
        .route("/api/trades/outlook", get(outlook))
        .route("/api/trades/search-interest", get(interest))
}
pub(super) fn normalize(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let symbol = raw.strip_prefix('$').unwrap_or(raw);
    (symbol.len() <= 10
        && symbol
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && symbol
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')))
    .then(|| symbol.to_ascii_uppercase())
}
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
fn number(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.replace(['$', ',', '%', ' '], "").parse().ok())
        .filter(|x| x.is_finite())
}
fn parse_quote(symbol: &str, raw: &V) -> Option<V> {
    let info = raw.get("primaryData").is_some();
    let data = if info { &raw["primaryData"] } else { raw };
    let raw_name = raw[if info { "companyName" } else { "company" }]
        .as_str()
        .unwrap_or(symbol)
        .trim();
    let name = [
        " Class A Common Stock",
        " Class B Common Stock",
        " Class C Common Stock",
        " Common Stock",
        " Ordinary Shares",
    ]
    .iter()
    .find_map(|suffix| raw_name.strip_suffix(suffix))
    .unwrap_or(raw_name);
    let price = number(&data["lastSalePrice"])?;
    Some(
        json!({"symbol":symbol,"name":name,"price":price,"change":number(&data["netChange"]),"changePercent":number(&data["percentageChange"]),"marketStatus":raw["marketStatus"],"asOf":data[if info{"lastTradeTimestamp"}else{"timeAsOf"}].as_str().filter(|s|!s.is_empty())}),
    )
}
async fn request(symbol: &str, class: &str, kind: &str, extra: &str, ttl: u64) -> Option<V> {
    let s = normalize(symbol)?.to_ascii_lowercase();
    if !matches!(class, "stocks" | "etf") {
        return None;
    }
    let url = format!("https://api.nasdaq.com/api/quote/{s}/{kind}?assetclass={class}{extra}");
    let mut body = external::json(&url, ttl).await?;
    Some(body.get_mut("data")?.take())
}
pub(super) async fn quote(symbol: &str, class: &str) -> Option<V> {
    for kind in ["info", "chart"] {
        if let Some(v) = request(symbol, class, kind, "", 45)
            .await
            .and_then(|v| parse_quote(symbol, &v))
        {
            return Some(v);
        }
    }
    None
}
pub(super) async fn identify(symbol: &str) -> Option<(&'static str, V)> {
    for kind in ["info", "chart"] {
        let (stock, etf) = tokio::join!(
            request(symbol, "stocks", kind, "", 45),
            request(symbol, "etf", kind, "", 45)
        );
        for (class, r) in [("stocks", stock), ("etf", etf)] {
            if let Some(v) = r.and_then(|v| parse_quote(symbol, &v)) {
                return Some((class, v));
            }
        }
    }
    None
}
#[derive(Debug, Clone)]
pub(super) struct Bar {
    pub day: NaiveDate,
    pub close: f64,
    pub high: Option<f64>,
    pub low: Option<f64>,
    volume: Option<f64>,
}
fn parse_bars(raw: &V) -> Vec<Bar> {
    let mut bars = raw["tradesTable"]["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Bar {
                day: NaiveDate::parse_from_str(r["date"].as_str()?, "%m/%d/%Y").ok()?,
                close: number(&r["close"])?,
                high: number(&r["high"]),
                low: number(&r["low"]),
                volume: number(&r["volume"]),
            })
        })
        .collect::<Vec<_>>();
    bars.sort_by_key(|b| b.day);
    bars
}
pub(super) async fn history(symbol: &str, class: &str, days: i64) -> Vec<Bar> {
    let now = Utc::now().date_naive();
    let from = now - Duration::days(days);
    request(
        symbol,
        class,
        "historical",
        &format!("&fromdate={from}&todate={now}&limit=9999"),
        600,
    )
    .await
    .map(|v| parse_bars(&v))
    .unwrap_or_default()
}
async fn daily(symbol: &str) -> Vec<Bar> {
    for class in ["stocks", "etf"] {
        let mut bars = history(symbol, class, 1450).await;
        bars.retain(|b| b.volume.is_some());
        if !bars.is_empty() {
            return bars;
        }
    }
    vec![]
}
async fn stock(Path(symbol): Path<String>) -> Result<Response> {
    let symbol = normalize(&symbol).ok_or(BAD)?;
    let (class, mut q) = identify(&symbol).await.ok_or(MISSING)?;
    let bars = history(&symbol, class, 366).await;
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
    let mut results = stream::iter(symbols)
        .map(|s| async move {
            let bars = daily(&s).await;
            (s, bars)
        })
        .buffered(6);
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
#[cfg(test)]
mod tests {
    use super::*;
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
