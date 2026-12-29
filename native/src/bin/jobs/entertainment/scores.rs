use super::*;
const BASE: &str = "https://api.elections.kalshi.com/trade-api/v2/events";
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn chance(m: &Value) -> Option<f64> {
    let dollars = |field: &str| {
        number(&m[format!("{field}_dollars")])
            .or_else(|| Some(number(&m[field])? / 100.))
            .filter(|v| (0.0..=1.).contains(v))
    };
    let last = dollars("last_price").filter(|v| *v > 0.);
    match (dollars("yes_bid"), dollars("yes_ask")) {
        (Some(b), Some(a)) if a >= b && a > 0. => {
            let mid = Some((a + b) / 2.);
            if a - b <= 0.15 { mid } else { last.or(mid) }
        }
        _ => last,
    }
}
// Fit non-increasing probabilities using weighted adjacent blocks, then
// integrate the interpolated survival function over integer scores.
fn expected(markets: &[&Value]) -> Option<f64> {
    let mut points = markets
        .iter()
        .filter_map(|m| {
            let x = number(&m["floor_strike"])?;
            (0.0..100.).contains(&x).then_some((x, chance(m)?))
        })
        .collect::<Vec<_>>();
    if points.is_empty() {
        return None;
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut blocks: Vec<(usize, f64)> = vec![];
    for (_, p) in &points {
        blocks.push((1, *p));
        while blocks.len() > 1 {
            let i = blocks.len() - 2;
            let (n, a) = blocks[i];
            let (m, b) = blocks[i + 1];
            if a >= b {
                break;
            }
            blocks.pop();
            blocks[i] = (n + m, (n as f64 * a + m as f64 * b) / (n + m) as f64);
        }
    }
    let mut curve = vec![(-1., 1.)];
    for (n, p) in blocks {
        for _ in 0..n {
            curve.push((points[curve.len() - 1].0, p))
        }
    }
    curve.push((100., 0.));
    let mut total = 0.;
    for k in 0..100 {
        let k = k as f64;
        let i = curve.partition_point(|v| v.0 < k);
        let (x, a) = curve[i - 1];
        let (y, b) = curve[i];
        total += a + (b - a) * (k - x) / (y - x);
    }
    Some(total.round())
}
fn resolved(markets: &[&Value]) -> Option<f64> {
    if let Some(v) = markets
        .iter()
        .filter_map(|m| number(&m["expiration_value"]))
        .find(|v| (0.0..=100.).contains(v))
    {
        return Some(v);
    }
    let strikes = |result: &str| {
        markets
            .iter()
            .filter(move |m| m["result"] == result)
            .filter_map(|m| number(&m["floor_strike"]))
            .collect::<Vec<_>>()
    };
    let yes = strikes("yes").into_iter().reduce(f64::max)?;
    let no = strikes("no").into_iter().reduce(f64::min)?;
    (no - yes == 1. && (0.0..=100.).contains(&no)).then_some(no)
}
fn convert(event: &Value, game: bool, year: i32) -> Option<Value> {
    let (site, series, slug, domain) = if game {
        (
            "Metacritic",
            "kxmc",
            "what-will-be-the-metacritic-score-for-movie",
            "metacritic.com",
        )
    } else {
        (
            "Rotten Tomatoes",
            "kxrt",
            "rotten-tomatoes-scores",
            "rottentomatoes.com",
        )
    };
    let ticker = event["event_ticker"].as_str()?.to_ascii_lowercase();
    if !ticker.starts_with(&format!("{series}-")) {
        return None;
    }
    let markets = event["markets"]
        .as_array()?
        .iter()
        .filter(|m| {
            m["strike_type"]
                .as_str()
                .is_some_and(|v| v.starts_with("greater"))
                && number(&m["floor_strike"]).is_some()
        })
        .collect::<Vec<_>>();
    let close = markets
        .iter()
        .filter_map(|m| m["close_time"].as_str())
        .max()?;
    let fits = |s: &str| year == 0 || s.parse::<i32>().is_ok_and(|n| n.abs_diff(year) <= 1);
    if !fits(close.get(..4)?) {
        return None;
    }
    let source = event["settlement_sources"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|m| link(m, "url", &[domain]).ok())
        .filter(|s| {
            Url::parse(s).is_ok_and(|u| !matches!(u.path().trim_matches('/'), "" | "game"))
        });
    if let Some(url) = source
        && let Some(m) = Regex::new(r"/m/[^/]*_((?:19|20)\d\d)/?$")
            .ok()?
            .captures(url)
        && !fits(&m[1])
    {
        return None;
    }
    let settled = markets
        .iter()
        .all(|m| m["result"] == "yes" || m["result"] == "no");
    let score = if settled {
        resolved(&markets)
    } else {
        expected(&markets)
    }?;
    Some(
        json!({"site":site,"settled":settled,"score":score,"siteUrl":source,"closeTime":close,"url":format!("https://kalshi.com/markets/{series}/{slug}/{ticker}")}),
    )
}
#[derive(Default)]
pub(super) struct Index(BTreeMap<bool, Vec<Value>>);
impl Index {
    pub(super) async fn find(
        &mut self,
        title: &str,
        year: i32,
        game: bool,
    ) -> Result<Option<Value>> {
        if let std::collections::btree_map::Entry::Vacant(e) = self.0.entry(game) {
            let mut rows = vec![];
            let mut cursor = String::new();
            for _ in 0..10 {
                let mut u = query(BASE, "series_ticker", if game { "KXMC" } else { "KXRT" })?;
                u.query_pairs_mut().append_pair("limit", "200");
                if !cursor.is_empty() {
                    u.query_pairs_mut().append_pair("cursor", &cursor);
                }
                let v = fetch(u).await?;
                let batch = v["events"].as_array().ok_or("Missing event list")?;
                rows.extend_from_slice(batch);
                cursor = v["cursor"].as_str().unwrap_or_default().into();
                if batch.is_empty() || cursor.is_empty() {
                    break;
                }
            }
            e.insert(rows);
        }
        let mut candidates = vec![];
        for row in &self.0[&game] {
            if !exact(title, row["sub_title"].as_str().unwrap_or("")) {
                continue;
            }
            let Some(ticker) = row["event_ticker"]
                .as_str()
                .filter(|s| s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
            else {
                continue;
            };
            let detail = fetch(query(
                &format!("{BASE}/{ticker}"),
                "with_nested_markets",
                "true",
            )?)
            .await?;
            if let Some(v) = convert(&detail["event"], game, year) {
                candidates.push(v)
            }
        }
        candidates.sort_by(|a, b| a["closeTime"].as_str().cmp(&b["closeTime"].as_str()));
        Ok(candidates.pop().map(|market| json!({"market":market})))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn score_boundaries() {
        let mut event = json!({"event_ticker":"KXMC-ABC","markets":[{"strike_type":"greater","floor_strike":72,"close_time":"2026-04-05","result":"yes"},{"strike_type":"greater","floor_strike":73,"result":"no"}]});
        assert_eq!(convert(&event, true, 2026).unwrap()["score"], 73.0);
        assert!(convert(&event, true, 2023).is_none());
        assert!(convert(&event, false, 2026).is_none());
        event["markets"][1]["floor_strike"] = json!(74);
        assert!(convert(&event, true, 2026).is_none());
        event["markets"][0]["expiration_value"] = json!("73.4");
        assert_eq!(convert(&event, true, 2026).unwrap()["score"], 73.4);
    }
    #[test]
    fn fit() {
        let a = json!({"floor_strike":20,"yes_ask":25,"yes_bid":15,"last_price":95});
        let b = json!({"floor_strike":79,"last_price_dollars":"0.80"});
        assert_eq!(chance(&a), Some(0.2));
        assert_eq!(expected(&[&a, &b]), Some(50.));
        assert_eq!(expected(&[]), None);
    }
}
