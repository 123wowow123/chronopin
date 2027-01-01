use super::*;
use futures_util::{StreamExt, stream};
include!("../bin/jobs/sources/odds.rs");
pub(super) async fn references(app: &App, id: i32) -> Result<Vec<Market>> {
    let data=rows(app,r#"SELECT p."sourceUrl" AS url,ARRAY(SELECT r.url FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY r.id) AS refs FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id]).await?.pop().ok_or(MISSING)?;
    let mut seen = HashSet::new();
    Ok(std::iter::once(&data["url"])
        .chain(data["refs"].as_array().into_iter().flatten())
        .filter_map(|v| parse(v.as_str()?))
        .filter(|m| seen.insert((m.source, m.kind, m.key.clone())))
        .collect())
}
async fn history(key: &str) -> Result<Vec<V>> {
    let parts = key.split(':').collect::<Vec<_>>();
    if parts.iter().any(|s| !safe_id(s)) {
        return Ok(vec![]);
    }
    let now = Utc::now().timestamp();
    let url = match parts.as_slice() {
        ["kalshi", series, ticker, ..] => format!(
            "{KALSHI}/series/{series}/markets/{ticker}/candlesticks?start_ts={}&end_ts={now}&period_interval=60",
            now - 7 * 86400
        ),
        ["polymarket", ticker] => format!(
            "https://clob.polymarket.com/prices-history?market={ticker}&interval=1w&fidelity=60"
        ),
        ["polymarketus", slug, ..] => {
            format!("{US}/price-history?symbol={slug}&fixedInterval=INTERVAL_1W&fidelity=1")
        }
        _ => return Ok(vec![]),
    };
    let data = external::json(&url, 600).await.ok_or(S::BAD_GATEWAY)?;
    let mut hour = None;
    Ok(data[if parts[0] == "kalshi" {
        "candlesticks"
    } else {
        "history"
    }]
    .as_array()
    .into_iter()
    .flatten()
    .filter_map(|r| {
        let (time, chance) = match parts[0] {
            "kalshi" => {
                let chance = book(
                    num(&r["price"]["close_dollars"])
                        .or_else(|| num(&r["price"]["previous_dollars"])),
                    num(&r["yes_bid"]["close_dollars"]),
                    num(&r["yes_ask"]["close_dollars"]),
                )?;
                (
                    num(&r["end_period_ts"])? as i64,
                    if parts.get(3) == Some(&"no") {
                        1. - chance
                    } else {
                        chance
                    },
                )
            }
            "polymarket" => (num(&r["t"])? as i64, num(&r["p"])?),
            _ => {
                let t = num(&r["timestamp"])? as i64;
                let v = num(&r[if parts.get(2) == Some(&"short") {
                    "shortPrice"
                } else {
                    "longPrice"
                }])?;
                if hour == Some(t / 3600) {
                    return None;
                }
                hour = Some(t / 3600);
                (t, v)
            }
        };
        Some(json!([time, chance]))
    })
    .collect())
}
pub(super) async fn trend(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let Some(m) = references(&app, id).await?.into_iter().next() else {
        return Ok(S::NO_CONTENT.into_response());
    };
    let Some(v) = odds(m).await? else {
        return Ok(S::NO_CONTENT.into_response());
    };
    let Some(o) = v["outcomes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| o["history"].is_string())
    else {
        return Ok(S::NO_CONTENT.into_response());
    };
    let points = history(o["history"].as_str().unwrap_or_default()).await?;
    if points.len() < 2 {
        return Ok(S::NO_CONTENT.into_response());
    }
    Ok((
        [(header::CACHE_CONTROL, "public, max-age=600")],
        Json(json!({"source":v["source"],"title":v["title"],"label":o["label"],"points":points})),
    )
        .into_response())
}

impl Market {
    pub(super) fn alert_key(&self) -> String {
        format!(
            "{}:{}",
            match self.source {
                "Kalshi" => "k",
                "Polymarket" => "p",
                _ => "u",
            },
            self.key
        )
    }
    pub(super) fn stored(&self) -> V {
        let mut value = json!({"source":self.source,"kind":self.kind,"url":self.url});
        value[if self.source == "Kalshi" {
            "ticker"
        } else {
            "slug"
        }] = self.key.clone().into();
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn citation_host_and_kind() {
        assert_eq!(
            parse("https://polymarket.com/event/test/child")
                .unwrap()
                .kind,
            "market"
        );
        assert_eq!(
            parse("https://kalshi.com/markets/kx/test/event")
                .unwrap()
                .key,
            "EVENT"
        );
        assert!(parse("https://polymarket.com.invalid/event/foo").is_none());
        assert!(parse("https://polymarket.com/event/%2Fetc").is_none());
    }
    #[test]
    fn two_sided_contract() {
        let v = kalshi(
            &json!({"series_ticker":"TEST"}),
            &[json!({"ticker":"Q","status":"active","last_price":70,"yes_bid":35,"yes_ask":45})],
        );
        assert_eq!(v["outcomes"][0]["probability"], 0.4);
        assert_eq!(v["outcomes"][1]["probability"], 0.6);
        let v = poly(
            &json!({"outcomes":"[\"Yes\",\"No\"]","outcomePrices":["0.35","0.65"],"clobTokenIds":["1","2"]}),
            true,
        );
        assert_eq!(v["outcomes"][1]["history"], "polymarket:2")
    }
}
