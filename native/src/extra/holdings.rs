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
    let body = serde_json::to_vec(&portfolios).map_err(db_error)?;
    let tag = format!("\"{}\"", hex::encode(Sha256::digest(&body)));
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
