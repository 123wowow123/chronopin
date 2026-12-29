// C-IV15 © 2026 Chronopin. Inputs are annual SEC facts, never quarterly results.
use super::*;
use futures_util::{StreamExt, stream};
use std::{
    collections::BTreeMap,
    sync::LazyLock,
    time::{Duration, Instant},
};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/stocks/{symbol}/hurdle", get(hurdle))
        .route("/api/valuation-maps/{slug}", get(maps))
}
fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn array(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn annual(r: &V) -> bool {
    ["10-K", "20-F", "40-F"]
        .iter()
        .any(|f| text(r, "form").starts_with(f))
}
fn year(r: &V) -> bool {
    let dates = (
        text(r, "start").parse::<NaiveDate>(),
        text(r, "end").parse::<NaiveDate>(),
    );
    matches!(dates,(Ok(a),Ok(b))if (340..=390).contains(&(b-a).num_days())) && annual(r)
}
fn series<'a>(facts: &'a V, names: &[&str], unit: &str) -> BTreeMap<&'a str, &'a V> {
    let mut best = BTreeMap::new();
    for key in names {
        let mut values = BTreeMap::<&str, &V>::new();
        for row in array(&facts[*key]["units"][unit])
            .iter()
            .filter(|r| year(r))
        {
            let date = text(row, "end");
            if values
                .get(date)
                .is_none_or(|r| text(r, "filed") < text(row, "filed"))
            {
                values.insert(date, row);
            }
        }
        if values.keys().next_back() > best.keys().next_back() {
            best = values
        }
    }
    best
}
#[derive(Clone, Debug)]
struct Facts {
    end: NaiveDate,
    currency: String,
    foreign: bool,
    income: f64,
    pay: f64,
    growth: Option<f64>,
    margin: Option<f64>,
    research: Option<f64>,
    cash: f64,
    debt: f64,
    equity: Option<f64>,
    shares: Option<f64>,
}
fn facts(mut raw: V, today: NaiveDate) -> Option<Facts> {
    let mut gaap = raw["facts"]["us-gaap"].take();
    if gaap.is_null() {
        gaap = json!({})
    }
    if let Some(other) = raw["facts"]["ifrs-full"].as_object() {
        for (from, to) in [
            ("ProfitLossAttributableToOwnersOfParent", "NetIncomeLoss"),
            ("Revenue", "Revenues"),
            ("CostOfSales", "CostOfRevenue"),
            ("AdjustmentsForSharebasedPayments", "ShareBasedCompensation"),
            (
                "CashAndCashEquivalents",
                "CashAndCashEquivalentsAtCarryingValue",
            ),
            ("Borrowings", "LongTermDebt"),
            ("EquityAttributableToOwnersOfParent", "StockholdersEquity"),
            (
                "Equity",
                "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest",
            ),
        ] {
            if gaap[to].is_null()
                && let Some(v) = other.get(from)
            {
                gaap[to] = v.clone()
            }
        }
        for (k, v) in other {
            if gaap[k].is_null() {
                gaap[k] = v.clone()
            }
        }
    }
    let names = ["NetIncomeLoss", "ProfitLoss"];
    let currency = names
        .iter()
        .filter_map(|k| gaap[*k]["units"].as_object())
        .flatten()
        .filter(|(unit, _)| unit.len() == 3 && unit.bytes().all(|b| b.is_ascii_uppercase()))
        .filter_map(|(unit, list)| {
            let end = array(list)
                .iter()
                .filter(|r| year(r))
                .map(|r| text(r, "end"))
                .max()?;
            Some((end, unit == "USD", unit))
        })
        .max()?
        .2;
    let income = series(&gaap, &names, currency);
    let (&end, r) = income.last_key_value()?;
    let foreign = !text(r, "form").starts_with("10-K");
    let date = end.parse::<NaiveDate>().ok()?;
    if (today - date).num_days() > if foreign { 730 } else { 610 } {
        return None;
    }
    let money = |names: &[&str]| series(&gaap, names, currency).get(end)?["val"].as_f64();
    let at = |names: &[&str]| {
        names.iter().find_map(|&name| {
            array(&gaap[name]["units"][currency])
                .iter()
                .filter(|v| text(v, "end") == end && annual(v))
                .max_by_key(|v| text(v, "filed"))?["val"]
                .as_f64()
        })
    };
    let revenues = series(
        &gaap,
        &[
            "Revenues",
            "RevenueFromContractWithCustomerExcludingAssessedTax",
            "SalesRevenueNet",
            "RevenueFromContractWithCustomerIncludingAssessedTax",
        ],
        currency,
    );
    let revenue = revenues
        .get(end)
        .and_then(|v| v["val"].as_f64())
        .filter(|n| *n > 0.);
    let growth = revenues
        .iter()
        .rev()
        .filter(|(d, _)| **d < end)
        .nth(2)
        .and_then(|(_, v)| v["val"].as_f64())
        .filter(|n| *n > 0.)
        .zip(revenue)
        .map(|(a, b)| (b / a).cbrt() - 1.);
    let profit = money(&["GrossProfit"]).or_else(|| {
        Some(
            revenue?
                - money(&[
                    "CostOfRevenue",
                    "CostOfGoodsAndServicesSold",
                    "CostOfGoodsSold",
                ])?,
        )
    });
    let research = money(&[
        "ResearchAndDevelopmentExpense",
        "ResearchAndDevelopmentExpenseExcludingAcquiredInProcessCost",
        "ResearchAndDevelopmentExpenseSoftwareExcludingAcquiredInProcessCost",
        "ResearchAndDevelopmentExpenseExcludingAcquiredInProcessCostAndPurchasedTechnology",
    ]);
    let shares =
        array(&raw["facts"]["dei"]["EntityCommonStockSharesOutstanding"]["units"]["shares"]);
    let count = shares
        .iter()
        .map(|r| (text(r, "end"), text(r, "filed")))
        .max()
        .and_then(|key| {
            if (date - key.0.parse::<NaiveDate>().ok()?).num_days() > 400 {
                return None;
            }
            Some(
                shares
                    .iter()
                    .filter(|r| (text(r, "end"), text(r, "filed")) == key)
                    .filter_map(|r| r["val"].as_f64())
                    .sum::<f64>(),
            )
        })
        .filter(|n| *n > 0.)
        .or_else(|| {
            series(
                &gaap,
                &[
                    "WeightedAverageNumberOfDilutedSharesOutstanding",
                    "WeightedAverageNumberOfSharesOutstandingBasic",
                ],
                "shares",
            )
            .get(end)?["val"]
                .as_f64()
        });
    Some(Facts {
        end: date,
        currency: currency.clone(),
        foreign,
        income: r["val"].as_f64()?,
        pay: money(&[
            "ShareBasedCompensation",
            "AllocatedShareBasedCompensationExpense",
        ])
        .unwrap_or_default(),
        growth,
        margin: profit.zip(revenue).map(|(a, b)| a / b),
        research: research.zip(revenue).map(|(a, b)| a / b),
        cash: at(&[
            "CashAndCashEquivalentsAtCarryingValue",
            "CashCashEquivalentsRestrictedCashAndRestrictedCashEquivalents",
        ])? + at(&[
            "MarketableSecuritiesCurrent",
            "ShortTermInvestments",
            "AvailableForSaleSecuritiesDebtSecuritiesCurrent",
        ])
        .unwrap_or_default(),
        debt: at(&[
            "LongTermDebt",
            "LongTermDebtNoncurrent",
            "DebtLongtermAndShorttermCombinedAmount",
        ])
        .unwrap_or_default()
            + at(&["LongTermDebtCurrent", "ShortTermBorrowings", "DebtCurrent"])
                .unwrap_or_default(),
        equity: at(&[
            "StockholdersEquity",
            "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest",
        ]),
        shares: count,
    })
}
fn tier(sic: Option<u32>, roic: Option<f64>, f: &Facts, full: bool) -> Option<(&'static str, f64)> {
    if roic.or(f.margin).or(f.research).is_none() {
        return None;
    }
    let points = [
        roic >= Some(0.15),
        f.margin >= Some(0.5),
        f.research >= Some(0.08),
        full,
    ]
    .into_iter()
    .filter(|b| *b)
    .count();
    let exposed = matches!(sic?,7310..=7399|8700..=8749|2711..=2741|6199|4822..=4899);
    Some(if exposed {
        if f.research.is_some_and(|x| x < 0.02) {
            ("Wood", 20.)
        } else if points == 4 {
            ("Castle", 80.)
        } else if points == 3 {
            ("Chapel", 60.)
        } else {
            ("Stone", 40.)
        }
    } else if points >= 3 {
        ("Fortress", 100.)
    } else if points > 0 {
        ("Castle", 80.)
    } else {
        ("Stone", 40.)
    })
}
fn estimate(
    symbol: &str,
    f: &Facts,
    price: f64,
    rate: f64,
    cap: Option<f64>,
    sic: Option<u32>,
) -> Option<V> {
    if price <= 0. || rate <= 0. {
        return None;
    }
    let shares = if f.foreign { None } else { f.shares };
    let from_cap = shares.is_none();
    let shares = shares.or_else(|| Some(cap? / price)).filter(|n| *n > 0.)?;
    for weight in [1., 0.5] {
        let earnings = f.income - weight * f.pay;
        if earnings <= 0. {
            continue;
        }
        let roic = f
            .equity
            .map(|e| e + f.debt - f.cash)
            .filter(|c| *c > 0.)
            .map(|c| earnings / c);
        let growth = f
            .growth
            .unwrap_or(0.03)
            .min(roic.unwrap_or(0.03))
            .clamp(0., 0.25);
        let leveraged = f.debt - f.cash > 8. * earnings;
        let cash = if leveraged {
            0.
        } else {
            (f.cash - f.debt) / rate / shares
        };
        let mut last = earnings / rate / shares;
        let mut stream = cash;
        for year in 1..=15 {
            stream += last / 1.15_f64.powi(year);
            if year != 15 {
                last *= 1.
                    + match year {
                        1..=4 => growth,
                        5..=9 => growth + (0.03 - growth) * f64::from(year - 4) / 6.,
                        _ => 0.03,
                    }
            }
        }
        let dividend = stream + last * 1.03 / (0.15 - 0.03) / 1.15_f64.powi(15);
        let exit = stream + last * 12. / 1.15_f64.powi(15);
        let hurdle = (dividend + exit) / 2.;
        if !hurdle.is_finite() || hurdle <= 0. {
            continue;
        }
        let ratio = price / hurdle;
        let t = tier(sic, roic, f, weight == 1.);
        let clamp = |v: f64| v.clamp(0., 100.);
        let components = [
            t.map(|(_, score)| score),
            f.margin.map(|m| clamp(m * 100.)),
            roic.map(|r| clamp(r / 0.3 * 100.)),
        ];
        let quality = components.iter().flatten().sum::<f64>()
            / components.iter().flatten().count().max(1) as f64;
        let shareholder = if f.income > 0. {
            clamp(earnings / f.income * 100.)
        } else {
            0.
        };
        let valuation = clamp(100. * (4_f64.ln() - ratio.ln()) / 8_f64.ln());
        let score = ((0.25 * shareholder + 0.4 * quality + 0.35 * valuation) * 10.).round() / 10.;
        return Some(
            json!({"formula":"C-IV15","copyright":"© 2026 Chronopin","symbol":symbol,"price":price,"hurdlePrice":hurdle,"dividendModel":dividend,"exitModel":exit,"ratio":ratio,"growth":growth,"roic":roic,"stockCompWeight":weight,"leveraged":leveraged,"sharesFromMarketCap":from_cap,"foreign":f.foreign,"convertedFrom":(f.currency!="USD").then_some(&f.currency),"tier":t.map(|(name,_)|name),"score":score,"sic":sic,"fiscalYearEnd":f.end,"assumptions":{"rate":0.15,"years":15,"terminalGrowth":0.03,"exitMultiple":12,"blend":0.5,"maxGrowth":0.25}}),
        );
    }
    None
}
type FactCache = HashMap<u64, (Instant, Option<Facts>)>;
async fn financials(cik: u64) -> Option<Facts> {
    static CACHE: LazyLock<std::sync::Mutex<FactCache>> = LazyLock::new(Default::default);
    if let Some((_, data)) = CACHE
        .lock()
        .ok()?
        .get(&cik)
        .filter(|(t, _)| t.elapsed().as_secs() < 86400)
    {
        return data.clone();
    }
    let raw = external::json(
        &format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik:010}.json"),
        0,
    )
    .await?;
    let data = facts(raw, Utc::now().date_naive());
    let mut cache = CACHE.lock().ok()?;
    if cache.len() > 4096 {
        cache.clear()
    }
    cache.insert(cik, (Instant::now(), data.clone()));
    data
}
fn name_key(raw: &str) -> String {
    raw.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            !matches!(
                *w,
                "holdings"
                    | "holding"
                    | "corp"
                    | "corporation"
                    | "inc"
                    | "co"
                    | "company"
                    | "group"
                    | "plc"
                    | "ltd"
                    | "limited"
                    | "the"
                    | "sa"
                    | "nv"
                    | "llc"
                    | "lp"
            )
        })
        .collect()
}
async fn lookup(symbol: &str) -> Option<(u64, Facts)> {
    static TICKERS: tokio::sync::Mutex<Option<(Instant, HashMap<String, (u64, String)>)>> =
        tokio::sync::Mutex::const_new(None);
    let (cik, title) = {
        let mut map = TICKERS.lock().await;
        if map
            .as_ref()
            .is_none_or(|(time, _)| time.elapsed() >= Duration::from_secs(86400))
        {
            let list =
                external::json("https://www.sec.gov/files/company_tickers.json", 86400).await?;
            *map = Some((
                Instant::now(),
                list.as_object()?
                    .values()
                    .filter_map(|v| {
                        Some((
                            text(v, "ticker").to_uppercase(),
                            (v["cik_str"].as_u64()?, text(v, "title").to_owned()),
                        ))
                    })
                    .collect(),
            ))
        }
        map.as_ref()?.1.get(&symbol.replace('.', "-"))?.clone()
    };
    if let Some(f) = financials(cik).await {
        return Some((cik, f));
    }
    let key = name_key(&title);
    if key.is_empty() {
        return None;
    }
    let words = title
        .split_whitespace()
        .filter(|w| !name_key(w).is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let split = regex::Regex::new("([a-z])([A-Z])")
        .ok()?
        .replace_all(&words, "$1 $2");
    let mut tried = HashSet::from([cik]);
    for query in [&words[..], split.as_ref()] {
        let url = format!(
            "https://efts.sec.gov/LATEST/search-index?keysTyped={}",
            url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>()
        );
        let Some(data) = external::json(&url, 86400).await else {
            continue;
        };
        for row in array(&data["hits"]["hits"]).iter().take(30) {
            if name_key(text(&row["_source"], "entity")) == key
                && let Ok(old) = text(row, "_id").parse::<u64>()
                && tried.insert(old)
                && let Some(data) = financials(old).await
            {
                return Some((old, data));
            }
        }
    }
    None
}
async fn load(symbol: &str, class: &str, price: f64) -> Option<(u64, V)> {
    let (cik, f) = lookup(symbol).await?;
    let rate = if f.currency == "USD" {
        1.
    } else {
        external::json(
            &format!(
                "https://api.frankfurter.dev/v1/latest?base=USD&symbols={}",
                f.currency
            ),
            86400,
        )
        .await?["rates"][&f.currency]
            .as_f64()?
    };
    let cap = if f.foreign || f.shares.is_none() {
        let result = external::json(
            &format!("https://api.nasdaq.com/api/quote/{symbol}/summary?assetclass={class}"),
            3600,
        )
        .await?;
        text(&result["data"]["summaryData"]["MarketCap"], "value")
            .replace(['$', ','], "")
            .parse()
            .ok()
    } else {
        None
    };
    let sic = external::json(
        &format!("https://data.sec.gov/submissions/CIK{cik:010}.json"),
        86400,
    )
    .await
    .and_then(|v| text(&v, "sic").parse::<u32>().ok())
    .filter(|n| *n > 0);
    Some((cik, estimate(symbol, &f, price, rate, cap, sic)?))
}
async fn identify(symbol: &str) -> Option<(&'static str, f64)> {
    let normalized = stocks::normalize(symbol)?;
    let (class, q) = if let Some(v) = stocks::identify(&normalized).await {
        v
    } else if symbol.contains('-') {
        stocks::identify(&normalized.replace('-', ".")).await?
    } else {
        return None;
    };
    Some((class, q["price"].as_f64()?))
}
async fn hurdle(
    State(app): State<App>,
    h: HeaderMap,
    Path(symbol): Path<String>,
) -> Result<Response> {
    if !people::premium(&app, auth::viewer(&app, &h).await?).await? {
        return Err(S::FORBIDDEN);
    }
    let symbol = stocks::normalize(&symbol).ok_or(BAD)?;
    let (class, price) = identify(&symbol).await.ok_or(MISSING)?;
    let (_, result) = load(&symbol, class, price).await.ok_or(MISSING)?;
    Ok((
        [(header::CACHE_CONTROL, "private, max-age=3600")],
        Json(result),
    )
        .into_response())
}
fn worth(holding: &V) -> bool {
    holding["identifierType"] != "cusip"
        && holding["weightPercent"].as_f64().is_some_and(|n| n > 0.)
}
fn ratio(bars: &[stocks::Bar]) -> Option<f64> {
    let last = bars.last()?.close;
    let high = bars
        .iter()
        .rev()
        .take(252)
        .map(|b| b.high.unwrap_or(b.close))
        .reduce(f64::max)?;
    (last > 0. && high > 0.).then(|| (last / high).min(1.))
}
fn place(p: &V, ratios: &HashMap<String, f64>) -> Option<V> {
    let mut placed = vec![];
    let mut unplaced = vec![];
    for h in array(&p["holdings"]) {
        let symbol = text(h, "symbol");
        let reason = if h["identifierType"] == "cusip" {
            "identifier"
        } else if !worth(h) {
            "weight"
        } else if let Some(value) = ratios.get(symbol) {
            placed.push(json!({"symbol":symbol,"name":h["name"],"side":h["side"],"weight":h["weightPercent"],"ratio":value}));
            continue;
        } else {
            "quote"
        };
        unplaced.push(json!({"symbol":symbol,"name":h["name"],"reason":reason}));
    }
    placed.sort_by(|a, b| {
        b["weight"]
            .as_f64()
            .partial_cmp(&a["weight"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    (!placed.is_empty())
        .then(|| json!({"key":p["key"],"name":p["name"],"placed":placed,"unplaced":unplaced}))
}
fn point(
    cik: u64,
    h: &V,
    published: &[V],
    names: &HashMap<String, String>,
    held: &HashSet<String>,
) -> V {
    let symbol = text(h, "symbol");
    let published = published
        .iter()
        .find(|r| r["symbol"] == symbol)
        .unwrap_or(&V::Null);
    let tier = published["tier"]
        .as_str()
        .or(h["tier"].as_str())
        .unwrap_or("Unrated");
    let mut notes = vec![];
    if h["stockCompWeight"] == 0.5 {
        notes.push("50% stock pay".to_string())
    }
    if h["leveraged"] == true {
        notes.push("debt not deducted".into())
    }
    if h["sharesFromMarketCap"] == true {
        notes.push("shares from market cap".into())
    }
    if let Some(currency) = h["convertedFrom"].as_str() {
        notes.push(format!("converted from {currency}"))
    }
    if let Ok(day) = text(h, "fiscalYearEnd").parse::<NaiveDate>()
        && (Utc::now().date_naive() - day).num_days() > 456
    {
        notes.push(format!("latest filing: year ended {day}"))
    }
    json!({"symbol":symbol,"name":names.get(symbol).map(String::as_str).unwrap_or(symbol),"tier":tier,"estimate":true,
 "price":published["price"].as_f64().or(h["price"].as_f64()),"iv15Low":h["hurdlePrice"],"iv15High":null,"score":h["score"],"held":held.contains(symbol),"asOf":h["fiscalYearEnd"],
 "sourceUrl":format!("https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=10-K"),"note":(!notes.is_empty()).then(||notes.join(", "))})
}
async fn maps(State(app): State<App>, h: HeaderMap, Path(slug): Path<String>) -> Result<Response> {
    if !people::premium(&app, auth::viewer(&app, &h).await?).await? {
        return Ok(private(json!({"locked":true})));
    }
    let (name, profiles) = holdings::profiles(&app, &slug).await?;
    static PUBLISHED: LazyLock<Option<V>> = LazyLock::new(|| {
        let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
        serde_json::from_slice(
            &std::fs::read(format!("{root}/src/server/data/personIv15.json")).ok()?,
        )
        .ok()
    });
    let published = PUBLISHED.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let mut points = array(&published["people"])
        .iter()
        .find(|person| person["name"] == name)
        .map(|r| array(&r["points"]).to_vec())
        .unwrap_or_default();
    let mut symbols = vec![];
    let mut seen = HashSet::new();
    let mut names = HashMap::new();
    let mut held = HashSet::new();
    for row in &points {
        let symbol = text(row, "symbol").to_owned();
        if seen.insert(symbol.clone()) {
            symbols.push(symbol)
        }
    }
    for row in array(&profiles).iter().flat_map(|p| array(&p["holdings"])) {
        let symbol = text(row, "symbol").to_owned();
        names.insert(symbol.clone(), text(row, "name").to_string());
        if !worth(row) {
            continue;
        }
        if seen.insert(symbol.clone()) {
            symbols.push(symbol.clone())
        }
        if row["side"] == "long" {
            held.insert(symbol);
        }
    }
    let mut targets = held.clone();
    for p in &points {
        let symbol = text(p, "symbol").to_owned();
        names.insert(symbol.clone(), text(p, "name").to_owned());
        targets.insert(symbol);
    }
    let mut ratios = HashMap::new();
    let mut estimates = vec![];
    let results = stream::iter(symbols.into_iter().map(|symbol| {
        let requested = targets.contains(&symbol);
        async move {
            let norm = stocks::normalize(&symbol)?;
            let (class, price) = identify(&norm).await?;
            let (bars, h) = tokio::join!(stocks::history(&norm, class, 380), async {
                if requested {
                    load(&norm, class, price).await
                } else {
                    None
                }
            });
            Some((symbol, ratio(&bars), h))
        }
    }))
    .buffered(4)
    .collect::<Vec<_>>()
    .await;
    for (symbol, r, h) in results.into_iter().flatten() {
        if let Some(r) = r {
            ratios.insert(symbol, r);
        }
        if let Some((cik, h)) = h {
            estimates.push(point(cik, &h, &points, &names, &held))
        }
    }
    let maps = array(&profiles)
        .iter()
        .filter_map(|p| place(p, &ratios))
        .collect::<Vec<_>>();
    points.extend(estimates);
    Ok(private(json!({"locked":false,"maps":maps,"iv15":points})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn annual_filings_and_valuations() {
        let row = |val: f64| json!({"units":{"USD":[{"form":"10-K","start":"2025-01-01","end":"2025-12-31","filed":"2026-02-01","val":val},{"form":"10-Q","start":"2025-10-01","end":"2025-12-31","filed":"2026-02-10","val":10000}]}});
        let raw = json!({"facts":{"us-gaap":{"NetIncomeLoss":row(120.),"ShareBasedCompensation":row(20.),"CashAndCashEquivalentsAtCarryingValue":row(200.),"StockholdersEquity":row(700.),"Revenues":row(400.),"GrossProfit":row(300.)}}});
        assert!(facts(raw.clone(), "2029-01-01".parse().unwrap()).is_none());
        let mut f = facts(raw, "2026-03-31".parse().unwrap()).unwrap();
        assert_eq!(f.income, 120.);
        let v = estimate("TEST", &f, 25., 1., Some(250.), Some(3000)).unwrap();
        assert_eq!(v["tier"], "Fortress");
        assert_eq!(v["roic"], 0.2);
        assert_eq!(v["sharesFromMarketCap"], true);
        assert_eq!(v["growth"], 0.03);
        let expected = 10. * 1.03_f64.powi(14) / 1.15_f64.powi(15) * 12.
            + 20.
            + (1..=15)
                .map(|n| 10. * 1.03_f64.powi(n - 1) / 1.15_f64.powi(n))
                .sum::<f64>();
        assert!((v["exitModel"].as_f64().unwrap() - expected).abs() < 1e-8);
        f.pay = 180.;
        f.debt = 500.;
        let v = estimate("TEST", &f, 25., 1., Some(250.), Some(3000)).unwrap();
        assert_eq!(v["stockCompWeight"], 0.5);
        assert_eq!(v["leveraged"], true);
        assert!(estimate("TEST", &f, 25., 1., None, None).is_none());
    }
    #[test]
    fn placement_and_multiple_share_classes() {
        let p = json!({"holdings":[{"symbol":"X","weightPercent":10},{"symbol":"Y","identifierType":"cusip","weightPercent":50},{"symbol":"Z"},{"symbol":"W","weightPercent":1}]});
        let map = place(&p, &HashMap::from([("X".to_owned(), 0.95)])).unwrap();
        assert_eq!(map["placed"][0]["symbol"], "X");
        let reasons = array(&map["unplaced"])
            .iter()
            .map(|v| text(v, "reason"))
            .collect::<Vec<_>>();
        assert_eq!(reasons, ["identifier", "weight", "quote"]);
        assert_eq!(
            name_key("ExxonMobil Holdings Inc."),
            name_key("Exxon Mobil Corporation")
        );
    }
}
