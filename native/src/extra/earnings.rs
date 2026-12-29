use super::*;
use std::sync::LazyLock;
static ANNUAL: LazyLock<V> = LazyLock::new(|| {
    let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
    std::fs::read(format!("{root}/src/server/data/earningsAnnual.json"))
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default()
});
fn list(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn number(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| n.is_finite())
}
fn thousands(v: &V) -> Option<f64> {
    let s = v.as_str()?.trim();
    let raw = s
        .trim_start_matches('-')
        .trim_start_matches('$')
        .trim()
        .replace(',', "");
    let n = raw.parse::<f64>().ok()? * 1000.;
    n.is_finite()
        .then_some(if s.starts_with('-') { -n } else { n })
}
fn us_day(v: &V) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(v.as_str()?.trim(), "%m/%d/%Y").ok()
}
fn month_end(v: &V) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(&format!("01 {}", v.as_str()?.trim()), "%d %b %Y")
        .ok()?
        .checked_add_months(chrono::Months::new(1))?
        .pred_opt()
}
fn eps(history: &V, forecast: &V) -> Vec<V> {
    let mut entries = vec![];
    let mut newest = None;
    for item in list(history) {
        let label = &item["fiscalQtrEnd"];
        if let (Some(end), Some(actual)) = (month_end(label), number(&item["eps"])) {
            newest = newest.max(Some(end));
            entries.push(json!({"label":label,"end":end,"reported":us_day(&item["dateReported"]),"estimate":number(&item["consensusForecast"]),"actual":actual}));
        }
    }
    if let Some(last) = newest {
        let mut seen = HashSet::new();
        for item in list(forecast) {
            let label = &item["fiscalEnd"];
            if let Some(end) = month_end(label).filter(|&d| d > last && seen.insert(d)) {
                entries.push(json!({"label":label,"end":end,"reported":null,"estimate":number(&item["consensusEPSForecast"]),"actual":null}));
            }
        }
    }
    entries.sort_by(|a, b| a["end"].as_str().cmp(&b["end"].as_str()));
    entries
}
fn periods(table: &V) -> Vec<V> {
    let find = |name: &str| list(&table["rows"]).iter().find(|v| v["value1"] == name);
    let Some(revenue) = find("Total Revenue") else {
        return vec![];
    };
    let net = find("Net Income Applicable to Common Shareholders").or_else(|| find("Net Income"));
    let mut result = vec![];
    for k in ["value2", "value3", "value4", "value5"] {
        if let (Some(date), Some(value)) = (
            us_day(&table["headers"][k]),
            thousands(&revenue[k]).filter(|n| *n > 0.),
        ) {
            result.push(json!({"end":date,"label":date.format("%b %Y").to_string(),"revenue":value,"earnings":net.and_then(|r|thousands(&r[k]))}));
        }
    }
    result.sort_by(|a, b| a["end"].as_str().cmp(&b["end"].as_str()));
    result
}
async fn fetch(path: String) -> V {
    external::json(&format!("https://api.nasdaq.com/api/{path}"), 600)
        .await
        .and_then(|mut v| v.get_mut("data").map(V::take))
        .unwrap_or_default()
}
async fn trends(symbol: &str) -> V {
    let (surprise, forecast, q, a) = tokio::join!(
        fetch(format!("company/{symbol}/earnings-surprise")),
        fetch(format!("analyst/{symbol}/earnings-forecast")),
        fetch(format!("company/{symbol}/financials?frequency=2")),
        fetch(format!("company/{symbol}/financials?frequency=1"))
    );
    let eps = eps(
        &surprise["earningsSurpriseTable"]["rows"],
        &forecast["quarterlyForecast"]["rows"],
    );
    let quarterly = periods(&q["incomeStatementTable"]);
    if eps.is_empty() && quarterly.is_empty() {
        return V::Null;
    }
    json!({"symbol":symbol,"eps":eps,"annual":periods(&a["incomeStatementTable"]),"quarterly":quarterly})
}
fn combine(mut trends: V, symbol: &str, company: &str, entry: &V) -> V {
    if !trends.is_null() {
        trends["company"] = company.into();
    }
    if entry.is_null()
        || !list(&trends["quarterly"]).is_empty()
        || !list(&trends["annual"]).is_empty()
    {
        return trends;
    }
    let mut periods = list(&entry["periods"]).to_vec();
    periods.sort_by_key(|p| p["year"].as_i64());
    let annual=periods.iter().filter_map(|p|{
 let year=p["year"].as_i64()?;
 Some(json!({"label":year.to_string(),"end":format!("{year}-12-31"),"revenue":p["revenue"],"earnings":p["earnings"]}))
 }).collect::<Vec<_>>();
    json!({"symbol":symbol,"company":company,"eps":list(&trends["eps"]),"annual":annual,"quarterly":[],"source":entry["source"],"currency":entry["currency"]})
}
pub(super) async fn handler(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let row=rows(&app,r#"SELECT co.name,t.symbol FROM "Pin" p LEFT JOIN "Company" co ON co.id=p."companyId"
 LEFT JOIN "PinTicker" t ON t."pinId"=p.id AND t."assetClass"='stocks' AND t.relation='company' AND t."utcRemovedDateTime" IS NULL
 WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL ORDER BY t.id LIMIT 1"#,&[&id]).await?.pop().unwrap_or_default();
    let symbol = row["symbol"]
        .as_str()
        .and_then(stocks::normalize)
        .unwrap_or_default();
    let mut data = if symbol.is_empty() {
        V::Null
    } else {
        trends(&symbol).await
    };
    if let Some(name) = row["name"].as_str() {
        data = combine(data, &symbol, name, &ANNUAL[name]);
    }
    Ok((
        [(
            "cache-control",
            "public, max-age=600, stale-while-revalidate=3600",
        )],
        Json(json!({"trends":data})),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_and_predictions() {
        let quarters = eps(
            &json!([{"fiscalQtrEnd":"Feb 2024","eps":"1.3"}]),
            &json!([{"fiscalEnd":"Feb 2024"},{"fiscalEnd":"May 2024"}]),
        );
        assert_eq!(quarters[0]["end"], "2024-02-29");
        assert_eq!(quarters.len(), 2);
        assert_eq!(thousands(&json!("$-1,234.5")), Some(-1234500.));
        assert_eq!(
            periods(
                &json!({"headers":{"value2":"2/29/2024"},"rows":[{"value1":"Total Revenue","value2":"$50"}]})
            )[0]["revenue"],
            50000.
        );
        let r = combine(
            V::Null,
            "",
            "Test",
            &json!({"periods":[{"year":2024,"revenue":20}],"currency":"NZD"}),
        );
        assert_eq!(r["annual"][0]["end"], "2024-12-31");
    }
}
