use super::*;
use futures_util::{StreamExt, stream};
#[derive(Debug, Clone)]
pub(super) struct Market {
    source: &'static str,
    key: String,
    kind: &'static str,
    url: String,
}
pub(super) fn parse(raw: &str) -> Option<Market> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return None;
    }
    let host = url.host_str()?.trim_start_matches("www.");
    let parts = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let (source, key, kind) = match host {
        "kalshi.com" if parts.first() == Some(&"markets") => {
            let (slug, kind) = if let Some(s) = parts.get(3) {
                (s, "event")
            } else {
                (parts.get(1)?, "series")
            };
            ("Kalshi", slug.to_ascii_uppercase(), kind)
        }
        "polymarket.com" => {
            let i = parts
                .iter()
                .position(|s| matches!(*s, "event" | "market"))?;
            let (k, slug) = if parts[i] == "market" {
                ("market", parts.get(i + 1)?)
            } else if let Some(s) = parts.get(i + 2) {
                ("market", s)
            } else {
                ("event", parts.get(i + 1)?)
            };
            ("Polymarket", slug.to_string(), k)
        }
        "polymarket.us" if parts.first() == Some(&"event") => {
            ("Polymarket US", parts.get(1)?.to_string(), "event")
        }
        _ => return None,
    };
    if !safe_id(&key) {
        return None;
    }
    Some(Market {
        source,
        key,
        kind,
        url: url.to_string(),
    })
}
fn safe_id(s: &str) -> bool {
    (1..=256).contains(&s.len())
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
pub(super) async fn references(app: &App, id: i32) -> Result<Vec<Market>> {
    let data=rows(app,r#"SELECT p."sourceUrl" AS url,ARRAY(SELECT r.url FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY r.id) AS refs FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id]).await?.pop().ok_or(MISSING)?;
    let mut seen = HashSet::new();
    Ok(std::iter::once(&data["url"])
        .chain(data["refs"].as_array().into_iter().flatten())
        .filter_map(|v| parse(v.as_str()?))
        .filter(|m| seen.insert((m.source, m.kind, m.key.clone())))
        .collect())
}
const KALSHI: &str = "https://api.elections.kalshi.com/trade-api/v2";
const US: &str = "https://gateway.polymarket.us/v1";
fn num(v: &V) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite())
}
fn list(v: &V) -> Vec<V> {
    match v {
        V::Array(a) => a.clone(),
        V::String(s) => serde_json::from_str(s).unwrap_or_default(),
        _ => vec![],
    }
}
fn book(last: Option<f64>, bid: Option<f64>, ask: Option<f64>) -> Option<f64> {
    let (Some(b), Some(a)) = (bid, ask) else {
        return last;
    };
    if a <= 0. || a < b {
        return last;
    }
    match last {
        Some(p) if p >= b && p <= a => Some(p),
        Some(p) if a - b > 0.5 => Some(p.clamp(b, a)),
        _ => Some(((a + b) * 500_000.).round() / 1e6),
    }
}
fn kalshi_chance(m: &V) -> Option<f64> {
    match m["result"].as_str() {
        Some("yes") => return Some(1.),
        Some("no") => return Some(0.),
        _ => (),
    }
    let get = |k: &str| num(&m[format!("{k}_dollars")]).or_else(|| num(&m[k]).map(|n| n / 100.));
    book(
        get("last_price").filter(|&p| p > 0.),
        get("yes_bid"),
        get("yes_ask"),
    )
}
fn volume(m: &V) -> Option<f64> {
    Some(
        num(&m["volume_fp"]).or_else(|| num(&m["volume"]))?
            * num(&m["last_price_dollars"]).or_else(|| num(&m["last_price"]).map(|v| v / 100.))?,
    )
}
fn kalshi(event: &V, markets: &[V]) -> V {
    let open = |v: &V| {
        matches!(
            v["status"].as_str(),
            Some("active" | "open" | "initialized" | "unopened")
        )
    };
    let closed = !markets.iter().any(open);
    let live = markets
        .iter()
        .filter(|m| closed || open(m))
        .collect::<Vec<_>>();
    let series = event["series_ticker"].as_str().unwrap_or_default();
    let mut outcomes = vec![];
    for m in &live {
        let chance = kalshi_chance(m);
        let ticker = m["ticker"].as_str().unwrap_or_default();
        let history = format!("kalshi:{series}:{ticker}");
        if live.len() == 1 {
            outcomes.push(json!({"label":"Yes","probability":chance,"history":history}));
            outcomes.push(json!({"label":"No","probability":chance.map(|x|1.-x),"history":format!("{history}:no")}));
        } else {
            outcomes.push(json!({"label":m["yes_sub_title"].as_str().or_else(||m["title"].as_str()),"probability":chance,"history":history,"volume":volume(m)}))
        }
    }
    let title = event["title"].as_str().unwrap_or("").trim();
    let label = std::iter::once(title)
        .chain(
            event["sub_title"]
                .as_str()
                .unwrap_or("")
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty() && !title.to_lowercase().contains(&s.to_lowercase())),
        )
        .collect::<Vec<_>>()
        .join(" ");
    let mut dollars = markets.iter().filter_map(volume).peekable();
    let volume = dollars.peek().is_some().then(|| dollars.sum::<f64>());
    json!({"title":label,"closed":closed,"volume":volume,"outcomes":outcomes,"closeTime":markets.iter().filter_map(|m|m["close_time"].as_str()).max()})
}
fn poly_outcomes(m: &V) -> Vec<V> {
    let prices = list(&m["outcomePrices"]);
    let tokens = list(&m["clobTokenIds"]);
    list(&m["outcomes"]).into_iter().enumerate().map(|(i,v)|{
 json!({"label":v,"probability":prices.get(i).and_then(num),"history":tokens.get(i).and_then(V::as_str).map(|s|format!("polymarket:{s}"))})
 }).collect()
}
fn poly(event: &V, single: bool) -> V {
    let closed = event["closed"] == true;
    let markets = list(&event["markets"]);
    let mut outcomes = vec![];
    if single {
        outcomes = poly_outcomes(event)
    } else if markets.len() == 1 {
        outcomes = poly_outcomes(&markets[0])
    } else {
        let yes = |m: &V| {
            poly_outcomes(m)
                .into_iter()
                .find(|o| {
                    o["label"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case("yes"))
                })
                .unwrap_or(V::Null)
        };
        let decided = markets
            .iter()
            .any(|m| m["closed"] == true && num(&yes(m)["probability"]) == Some(1.));
        for m in &markets {
            if m["active"] == false || (!closed && !decided && m["closed"] == true) {
                continue;
            }
            let mut side = yes(m);
            if side.is_null() {
                continue;
            }
            side["label"] = m["groupItemTitle"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| m["question"].as_str())
                .into();
            side["volume"] = num(&m["volume"]).into();
            side["image"] = m["image"]
                .as_str()
                .or_else(|| m["icon"].as_str())
                .filter(|s| s.starts_with("https://"))
                .into();
            outcomes.push(side)
        }
    }
    json!({"title":event[if single{"question"}else{"title"}],"closed":closed,"outcomes":outcomes,"volume":num(&event["volume"]),"closeTime":event["endDate"]})
}
async fn us_event(event: &V) -> V {
    let closed = event["closed"] == true;
    let markets = list(&event["markets"])
        .into_iter()
        .filter(|m| closed || m["closed"] != true)
        .take(60)
        .collect::<Vec<_>>();
    let single = markets.len() == 1;
    let sides=stream::iter(markets).map(|m|async move{
 let Some(slug)=m["slug"].as_str().filter(|s|safe_id(s))else{return vec![]};
 let sides=list(&m["marketSides"]);
 let side=|long:bool|sides.iter().find(|s|s["long"]==long);
 let p=if m["closed"]==true{side(true).and_then(|s|num(&s["price"]))}else{
 external::json(&format!("{US}/markets/{slug}/bbo"),20).await.and_then(|v|num(&v["marketData"]["currentPx"]["value"]))
 };
 if single{
 vec![json!({"label":side(true).and_then(|s|s["description"].as_str()).unwrap_or("Yes"),"history":format!("polymarketus:{slug}"),"probability":p}),
 json!({"label":side(false).and_then(|s|s["description"].as_str()).unwrap_or("No"),"history":format!("polymarketus:{slug}:short"),"probability":p.map(|n|1.-n)})]
 }else{vec![json!({"label":m["title"].as_str().or_else(||m["question"].as_str()),"history":format!("polymarketus:{slug}"),"probability":p})]}
 }).buffered(5).collect::<Vec<_>>().await;
    json!({"title":event["title"],"closed":closed,"outcomes":sides.into_iter().flatten().collect::<Vec<_>>(),"closeTime":event["endDate"]})
}
pub(super) async fn odds(m: Market) -> Result<Option<V>> {
    let key = &m.key;
    let mut value = match m.source {
        "Kalshi" => {
            let series = m.kind == "series";
            let url = if series {
                format!(
                    "{KALSHI}/events?series_ticker={key}&status=open&with_nested_markets=true&limit=1"
                )
            } else {
                format!("{KALSHI}/events/{key}?with_nested_markets=true")
            };
            let data = external::json(&url, 20).await.ok_or(S::BAD_GATEWAY)?;
            let event = if series {
                &data["events"][0]
            } else {
                &data["event"]
            };
            let mut markets = list(&event["markets"]);
            if markets.is_empty() {
                markets = list(&data["markets"])
            }
            kalshi(event, &markets)
        }
        "Polymarket" => {
            let data = external::json(
                &format!("https://gamma-api.polymarket.com/{}s?slug={key}", m.kind),
                20,
            )
            .await
            .ok_or(S::BAD_GATEWAY)?;
            poly(&data[0], m.kind == "market")
        }
        _ => {
            let data = external::json(&format!("{US}/events/slug/{key}"), 20)
                .await
                .ok_or(S::BAD_GATEWAY)?;
            us_event(&data["event"]).await
        }
    };
    let Some(out) = value["outcomes"].as_array_mut().filter(|a| !a.is_empty()) else {
        return Ok(None);
    };
    for o in out.iter_mut() {
        if let Some(map) = o.as_object_mut() {
            map.retain(|k, v| k == "probability" || !v.is_null())
        }
    }
    out.sort_by(|a, b| {
        num(&b["probability"])
            .unwrap_or(-1.)
            .total_cmp(&num(&a["probability"]).unwrap_or(-1.))
    });
    value["url"] = m.url.into();
    value["source"] = m.source.into();
    value["fetchedAt"] = Utc::now()
        .to_rfc3339_opts(SecondsFormat::Millis, true)
        .into();
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null())
    }
    Ok(Some(value))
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
