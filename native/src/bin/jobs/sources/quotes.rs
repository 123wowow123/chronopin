// Shared by the HTTP server and administrative CLI.
pub(crate) fn normalize(raw: &str) -> Option<String> {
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
pub(crate) async fn identify(symbol: &str) -> Option<(&'static str, V)> {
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
