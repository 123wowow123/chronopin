use super::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

// The public projection has a defined field order because the edit token is
// SHA-256 over the serialized portfolio list. Omitted optional keys and null
// quantities have distinct meanings to an importing client.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Holding {
    symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    identifier_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    name: String,
    currency: String,
    side: String,
    weight_percent: Option<V>,
    shares: Option<V>,
    cost_basis: Option<V>,
    market_value: Option<V>,
    #[serde(skip_serializing_if = "Option::is_none")]
    market_value_low: Option<V>,
    #[serde(skip_serializing_if = "Option::is_none")]
    market_value_high: Option<V>,
    cost_source_url: Option<String>,
    value_source_url: Option<String>,
    valuation_date: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Performance {
    as_of: String,
    start_date: Option<String>,
    monthly: Option<V>,
    ytd: Option<V>,
    one_year: Option<V>,
    all_time: Option<V>,
    disclosure: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Portfolio {
    key: String,
    name: String,
    scope: String,
    as_of: String,
    checked_at: String,
    source_url: String,
    source_data_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    filed_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    coverage_note: Option<String>,
    complete: bool,
    undisclosed_count: Option<V>,
    undisclosed_weight_percent: Option<V>,
    holdings: Vec<Holding>,
    performance: Option<Performance>,
}
fn text(v: &V, k: &str) -> Option<String> {
    v[k].as_str().map(|s| s.trim().to_owned())
}
fn url(v: &V, k: &str) -> Option<String> {
    text(v, k).filter(|s| url::Url::parse(s).is_ok_and(|u| u.scheme() == "https"))
}
fn number(x: f64) -> V {
    if x.fract() == 0. && x.abs() < 9e15 {
        V::from(x as i64)
    } else {
        V::from(x)
    }
}
fn num(v: &V, k: &str) -> Option<V> {
    v[k].as_f64().map(number)
}
fn holding(v: &V) -> Option<Holding> {
    Some(Holding {
        symbol: text(v, "symbol")?.to_ascii_uppercase(),
        identifier_type: text(v, "identifierType"),
        owner: text(v, "owner"),
        name: text(v, "name")?,
        currency: text(v, "currency")
            .unwrap_or_else(|| "USD".into())
            .to_ascii_uppercase(),
        side: if v["side"] == "short" {
            "short"
        } else {
            "long"
        }
        .into(),
        weight_percent: num(v, "weightPercent"),
        shares: num(v, "shares"),
        cost_basis: num(v, "costBasis"),
        market_value: num(v, "marketValue"),
        market_value_low: num(v, "marketValueLow"),
        market_value_high: num(v, "marketValueHigh"),
        cost_source_url: url(v, "costSourceUrl"),
        value_source_url: url(v, "valueSourceUrl"),
        valuation_date: text(v, "valuationDate"),
    })
}
fn performance(v: &V) -> Option<Performance> {
    let ratio = |k: &str| {
        v[k].as_f64()
            .map(|n| number((n * 1e12 + 0.5).floor() / 1e12))
    };
    Some(Performance {
        as_of: text(v, "asOf")?,
        start_date: text(v, "startDate"),
        monthly: ratio("monthly"),
        ytd: ratio("ytd"),
        one_year: ratio("oneYear"),
        all_time: ratio("allTime"),
        disclosure: text(v, "disclosure")?,
    })
}
fn portfolio(v: &V) -> Option<Portfolio> {
    Some(Portfolio {
        key: text(v, "key")?,
        name: text(v, "name")?,
        scope: text(v, "scope")?,
        as_of: text(v, "asOf")?,
        checked_at: text(v, "checkedAt")?,
        source_url: url(v, "sourceUrl")?,
        source_data_url: url(v, "sourceDataUrl"),
        filed_date: text(v, "filedDate"),
        coverage_note: text(v, "coverageNote"),
        complete: v["complete"].as_bool()?,
        undisclosed_count: num(v, "undisclosedCount"),
        undisclosed_weight_percent: num(v, "undisclosedWeightPercent"),
        holdings: v["holdings"]
            .as_array()?
            .iter()
            .map(holding)
            .collect::<Option<Vec<_>>>()?,
        performance: performance(&v["performance"]),
    })
}
type Catalog = HashMap<String, Vec<V>>;
static CATALOG: LazyLock<Option<Catalog>> = LazyLock::new(|| {
    let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
    let mut all = Catalog::new();
    for suffix in ["", "Primary", "Insiders", "Reported"] {
        let data = std::fs::read(format!(
            "{root}/src/server/data/personHoldings{suffix}.json"
        ))
        .ok()?;
        let profiles: V = serde_json::from_slice(&data).ok()?;
        for p in profiles["profiles"].as_array()? {
            all.entry(text(p, "name")?)
                .or_default()
                .extend(p["portfolios"].as_array()?.iter().cloned());
        }
    }
    Some(all)
});
fn priority(scope: &str) -> i32 {
    match scope {
        "personal" => 0,
        "fund" => 1,
        _ => 2,
    }
}
fn combine<'a>(input: impl Iterator<Item = &'a V>) -> Result<Vec<Portfolio>> {
    let mut map = HashMap::new();
    for v in input {
        let p = portfolio(v).ok_or(S::SERVICE_UNAVAILABLE)?;
        map.insert(p.key.clone(), p);
    }
    let mut data = map.into_values().collect::<Vec<_>>();
    data.sort_by(|a, b| {
        priority(&a.scope)
            .cmp(&priority(&b.scope))
            .then(b.as_of.cmp(&a.as_of))
            .then(a.key.cmp(&b.key))
    });
    Ok(data)
}
pub(super) async fn profiles(app: &App, slug: &str) -> Result<(String, V)> {
    let row=rows(app,r#"SELECT p.name,h.portfolios FROM "Person" p LEFT JOIN "PersonHoldings" h ON h."personId"=p.id WHERE p.slug=$1"#,&[&slug]).await?.pop().ok_or(MISSING)?;
    let name = row["name"].as_str().ok_or(MISSING)?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let result = combine(
        data.get(name)
            .into_iter()
            .flatten()
            .chain(row["portfolios"].as_array().into_iter().flatten()),
    )?;
    Ok((name.to_owned(), json!(result)))
}
pub(super) async fn get(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let row=rows(&app,r#"SELECT p.name,h.portfolios FROM "Person" p LEFT JOIN "PersonHoldings" h ON h."personId"=p.id WHERE p.id=$1"#,&[&id]).await?.pop().ok_or(MISSING)?;
    let name = row["name"].as_str().ok_or(MISSING)?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let portfolios = combine(
        data.get(name)
            .into_iter()
            .flatten()
            .chain(row["portfolios"].as_array().into_iter().flatten()),
    )?;
    let tag = etag(&portfolios)?;
    Ok((
        [
            (header::CACHE_CONTROL, "no-cache".to_owned()),
            (header::ETAG, tag),
        ],
        Json(json!({"portfolios":portfolios})),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_override_catalog_and_keep_metadata() {
        let mut first = json!({"key":"test","scope":"fund","asOf":"2026-01-01","checkedAt":"2026-03-01","sourceUrl":"https://example.org/","name":"A","complete":true,"holdings":[{"symbol":"abc","name":"ABC","owner":"self"}]});
        let old = first.clone();
        first["name"] = "B".into();
        let result = combine([&old, &first].into_iter()).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "B");
        assert_eq!(result[0].holdings[0].symbol, "ABC");
        assert_eq!(result[0].holdings[0].owner.as_deref(), Some("self"));
        assert_eq!(result[0].holdings[0].currency, "USD");
    }
}
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(BAD) }
}
fn valid_str(v: &V, k: &str, n: usize) -> Result<()> {
    check(v[k].as_str().is_some_and(|s| {
        !s.trim().is_empty() && !s.contains('\0') && s.trim().encode_utf16().count() <= n
    }))
}
fn range(v: &V, k: &str, min: f64, max: f64) -> Result<Option<f64>> {
    if v[k].is_null() {
        return Ok(None);
    }
    let n = v[k].as_f64().ok_or(BAD)?;
    check((min..=max).contains(&n))?;
    Ok(Some(n))
}
fn evidence(v: &V, k: &str, required: bool) -> Result<()> {
    if !required && v[k].is_null() {
        return Ok(());
    }
    valid_str(v, k, 2000)?;
    check(url(v, k).is_some())
}
fn date(v: &V, k: &str) -> Result<NaiveDate> {
    let raw = v[k].as_str().filter(|s| s.len() == 10).ok_or(BAD)?;
    raw.parse::<NaiveDate>()
        .ok()
        .filter(|d| *d <= Utc::now().date_naive())
        .ok_or(BAD)
}
fn allowed(v: &V, k: &str, options: &[&str]) -> Result<()> {
    check(v[k].is_null() || v[k].as_str().is_some_and(|s| options.contains(&s)))
}
fn validate(v: &V) -> Result<Portfolio> {
    valid_str(v, "name", 300)?;
    valid_str(v, "key", 120)?;
    allowed(v, "scope", &["personal", "fund", "strategy"])?;
    let as_of = date(v, "asOf")?;
    let checked = date(v, "checkedAt")?;
    check(checked >= as_of)?;
    if !v["filedDate"].is_null() {
        check((as_of..=checked).contains(&date(v, "filedDate")?))?
    }
    if !v["coverageNote"].is_null() {
        valid_str(v, "coverageNote", 3000)?
    }
    evidence(v, "sourceUrl", true)?;
    evidence(v, "sourceDataUrl", false)?;
    let count = range(v, "undisclosedCount", 0., 1e5)?.unwrap_or_default();
    let mut total = range(v, "undisclosedWeightPercent", 0., 100.)?.unwrap_or_default();
    check(count.fract() == 0. && (v["complete"] != true || (count == 0. && total == 0.)))?;
    let positions = v["holdings"]
        .as_array()
        .filter(|s| s.len() <= 2000)
        .ok_or(BAD)?;
    let mut seen = HashSet::new();
    for h in positions {
        valid_str(h, "symbol", 20)?;
        valid_str(h, "name", 300)?;
        allowed(h, "side", &["long", "short"])?;
        allowed(h, "owner", &["self", "spouse", "joint", "dependent"])?;
        allowed(h, "identifierType", &["ticker", "cusip"])?;
        if !h["currency"].is_null() {
            valid_str(h, "currency", 3)?
        }
        let pos = holding(h).ok_or(BAD)?;
        check(pos.currency.len() == 3 && pos.currency.bytes().all(|b| b.is_ascii_uppercase()))?;
        check(
            pos.symbol.as_bytes()[0].is_ascii_alphanumeric()
                && pos
                    .symbol
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".^:/-".contains(&b)),
        )?;
        if h["identifierType"] == "cusip" {
            check(pos.symbol.len() == 9 && pos.symbol.bytes().all(|b| b.is_ascii_alphanumeric()))?
        }
        check(seen.insert((pos.symbol, pos.side, pos.owner)))?;
        total += range(h, "weightPercent", 0., 100.)?.unwrap_or_default();
        range(h, "shares", 0., 1e15)?;
        let basis = range(h, "costBasis", 0., 1e15)?;
        let value = range(h, "marketValue", 0., 1e15)?;
        let lo = range(h, "marketValueLow", 0., 1e15)?;
        let hi = range(h, "marketValueHigh", 0., 1e15)?;
        check((hi.is_none() || lo.is_some() && lo <= hi) && (lo.is_none() || value.is_none()))?;
        let valuation = lo.is_some() || value.is_some();
        evidence(h, "costSourceUrl", basis.is_some())?;
        evidence(h, "valueSourceUrl", valuation)?;
        if valuation || !h["valuationDate"].is_null() {
            date(h, "valuationDate")?;
        }
    }
    check(total <= 101.)?;
    let mut v = v.clone();
    let perf = &mut v["performance"];
    if !perf.is_null() {
        valid_str(perf, "disclosure", 6000)?;
        let at = date(perf, "asOf")?;
        check(at <= checked)?;
        if !perf["startDate"].is_null() {
            check(date(perf, "startDate")? <= at)?
        }
        for k in ["monthly", "ytd", "oneYear", "allTime"] {
            if let Some(n) = range(perf, k, -1., 1e6)? {
                perf[k] = number((n * 1e12 + 0.5).floor() / 1e12)
            }
        }
    }
    portfolio(&v).ok_or(BAD)
}
fn etag(value: &[Portfolio]) -> Result<String> {
    let raw = serde_json::to_vec(value).map_err(db_error)?;
    Ok(format!("\"{}\"", hex::encode(Sha256::digest(raw))))
}
pub(super) async fn save(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    super::admin(&tx, user).await?;
    let name: String = tx
        .query_opt(
            r#"SELECT name::text FROM "Person" WHERE id=$1 FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .try_get(0)
        .map_err(db_error)?;
    let expected = h
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .ok_or(S::PRECONDITION_REQUIRED)?;
    let additions = v["portfolios"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or(BAD)?
        .iter()
        .map(validate)
        .collect::<Result<Vec<_>>>()?;
    let data = CATALOG.as_ref().ok_or(S::SERVICE_UNAVAILABLE)?;
    let stored: V = tx
        .query_opt(
            r#"SELECT portfolios FROM "PersonHoldings" WHERE "personId"=$1"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.try_get(0))
        .transpose()
        .map_err(db_error)?
        .unwrap_or_default();
    let mut next = combine(
        data.get(&name)
            .into_iter()
            .flatten()
            .chain(stored.as_array().into_iter().flatten()),
    )?;
    if etag(&next)? != expected {
        return Err(S::PRECONDITION_FAILED);
    }
    let mut seen = HashSet::new();
    for addition in additions {
        check(seen.insert(addition.key.clone()))?;
        if let Some(old) = next.iter_mut().find(|item| item.key == addition.key) {
            if addition.as_of < old.as_of
                || addition.checked_at < old.checked_at
                || addition
                    .performance
                    .as_ref()
                    .zip(old.performance.as_ref())
                    .is_some_and(|(a, b)| a.as_of < b.as_of)
            {
                return Err(S::CONFLICT);
            }
            *old = addition;
        } else {
            next.push(addition)
        }
    }
    let value = serde_json::to_value(next).map_err(db_error)?;
    tx.execute(r#"INSERT INTO "PersonHoldings" ("personId",portfolios) VALUES ($1,$2) ON CONFLICT ("personId") DO UPDATE SET portfolios=excluded.portfolios,"utcUpdatedDateTime"=now()"#,&[&id,&value]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(&app).await;
    get(State(app), Path(id)).await
}
#[cfg(test)]
mod validation_tests {
    use super::*;
    #[test]
    fn complete_values_require_evidence() {
        let mut row = json!({"key":"abc","name":"Portfolio","sourceUrl":"https://example.invalid","scope":"fund","asOf":"2025-03-01","checkedAt":"2025-04-01","complete":true,"holdings":[{"symbol":"ABC","name":"Stock","marketValue":100}]});
        assert!(validate(&row).is_err());
        row["holdings"][0]["valueSourceUrl"] = "https://example.invalid/value".into();
        row["holdings"][0]["valuationDate"] = "2025-03-01".into();
        assert!(validate(&row).is_ok());
        row["undisclosedCount"] = 1.into();
        assert!(validate(&row).is_err());
    }
}
