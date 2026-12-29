use super::*;
use regex::Regex;
use std::sync::LazyLock;
const NOISE: &str = "games esports recurring daily weekly up-or-down crypto-prices hit-price multi-strikes hide-from-new tweets-markets daily-temperature weather views mention-markets";
const BROAD: &str = "politics elections world global-elections world-elections main-election macro-election-2 international-election-props finance economy business pop-culture culture sports geopolitics tech";
fn tags(v: &Value) -> Vec<&str> {
    array(&v["tags"])
        .iter()
        .map(|t| field(t, "slug"))
        .filter(|s| !s.is_empty())
        .collect()
}
fn noisy(v: &Value) -> bool {
    static GAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(vs\.?| v | -vs- )\b").unwrap());
    static FINALS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)championship|super bowl|finals?|world series|cup final|grand slam").unwrap()
    });
    let title = field(v, "title");
    tags(v)
        .iter()
        .any(|s| NOISE.split_whitespace().any(|bad| bad == *s))
        || GAME.is_match(title) && !FINALS.is_match(title)
}
fn skip_series(s: &str, count: usize) -> bool {
    if matches!(s, "KXBRENTMON" | "KXWTIMONTHLY") {
        return false;
    }
    static SKIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^KX(BTC|ETH|DOGE|SOL|XRP|SHIBA|INX|NASDAQ|USDJPY|EURUSD|GOLD|SILVER|HIGH|LOW|RAIN|SNOW|TEMP|AAAGAS|TRUTHSOCIAL|TWEETS|MENTION|TRUMPSAY|TRUMPACT|LLM\d|YTVIEWS|ALBUMEQUIV|ALBUMSTREAMS|SPOTIFY|TOPSONG|TOPALBUM|NETFLIXRANK|APPRANK)|(APP|POS|SHARE|CC|WEEKLY|TOTAL|SPREAD|BTTS|1H|TD)$").unwrap()
    });
    count >= 3
        || SKIP.is_match(s)
        || s.ends_with("FT") && !s.ends_with("DRAFT")
        || s.starts_with("KXWTI")
            && !["KXWTIMONTHLY", "KXWTIMAXM", "KXWTIMINM"]
                .iter()
                .any(|p| s.starts_with(p))
        || s.starts_with("KXBRENT") && !s.starts_with("KXBRENTMON")
}
fn volume(v: &Value) -> f64 {
    number(&v["volume"]).unwrap_or(0.)
}
fn round(v: &Value) -> Option<f64> {
    probability(v).map(|p| (p * 1000.).round() / 1000.)
}
fn poly_odds(v: &Value) -> Vec<Value> {
    static GENERIC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)^(candidate|person|party|player|team|other) [a-z]$").unwrap()
    });
    let markets = array(&v["markets"])
        .iter()
        .filter(|r| r["closed"] != true)
        .collect::<Vec<_>>();
    let mut odds = markets
        .iter()
        .filter_map(|r| {
            let label = if markets.len() == 1 {
                "Yes"
            } else {
                r["groupItemTitle"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| field(r, "question"))
            };
            if GENERIC.is_match(label) {
                return None;
            }
            let prices = if let Some(text) = r["outcomePrices"].as_str() {
                serde_json::from_str(text).unwrap_or_default()
            } else {
                r["outcomePrices"].clone()
            };
            Some(json!({"label":label,"chance":round(&prices[0])}))
        })
        .collect::<Vec<_>>();
    odds.sort_by(|a, b| {
        number(&b["chance"])
            .unwrap_or(-1.)
            .total_cmp(&number(&a["chance"]).unwrap_or(-1.))
    });
    odds.truncate(4);
    odds
}
type Covered = BTreeMap<(&'static str, String), i32>;
fn polys(events: &[Value], since: DateTime<Utc>, threshold: f64, pinned: &Covered) -> Vec<Value> {
    let mut rows = events
        .iter()
        .filter(|v| !noisy(v) && volume(v) >= threshold && token(field(v, "slug")))
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| volume(b).total_cmp(&volume(a)));
    let mut winners = vec![];
    let mut by_tag = BTreeMap::<&str, Vec<(usize, i64)>>::new();
    for e in rows {
        let tags = tags(e);
        let date = when(field(e, "endDate")).map(|t| t.timestamp());
        let specific = tags
            .iter()
            .copied()
            .filter(|s| !BROAD.split_whitespace().any(|b| b == *s))
            .collect::<Vec<_>>();
        if let Some(story) = date.and_then(|end| {
            specific
                .iter()
                .flat_map(|tag| by_tag.get(tag).into_iter().flatten())
                .find(|(_, prior)| end.abs_diff(*prior) <= 2 * 86400)
        }) {
            let entry: &mut Value = &mut winners[story.0];
            if !entry["related"].is_array() {
                entry["related"] = json!([])
            }
            let related = entry["related"].as_array_mut().unwrap();
            if related.len() < 12 {
                related.push(e["title"].clone());
            }
            continue;
        }
        if let Some(end) = date {
            for tag in specific {
                by_tag.entry(tag).or_default().push((winners.len(), end));
            }
        }
        let slug = field(e, "slug");
        let covered = std::iter::once(slug)
            .chain(array(&e["markets"]).iter().map(|m| field(m, "slug")))
            .find_map(|slug| pinned.get(&("Polymarket", slug.to_owned())));
        let listed = e["startDate"].as_str().or_else(|| e["createdAt"].as_str());
        winners.push(json!({"exchange":"Polymarket","url":format!("https://polymarket.com/event/{slug}"),"title":e["title"].as_str().unwrap_or(slug),"kind":tags.into_iter().take(5).collect::<Vec<_>>().join(", "),"closes":e["endDate"],"listed":listed,"isNew":listed.and_then(when).is_some_and(|d|d>=since),"volume":volume(e).round() as i64,"volume24h":number(&e["volume24hr"]).unwrap_or_default().round() as i64,"odds":poly_odds(e),"coveredByPin":covered}));
    }
    winners
}
#[derive(Default, Clone)]
struct Event {
    ticker: String,
    series: String,
    closes: String,
    listed: String,
    volume: f64,
    recent: f64,
}
fn aggregate(rows: &[Value]) -> Vec<Event> {
    let mut events = BTreeMap::new();
    for m in rows {
        let ticker = field(m, "event_ticker");
        if !token(ticker) {
            continue;
        }
        let e = events.entry(ticker).or_insert_with(|| Event {
            ticker: ticker.into(),
            series: ticker.split('-').next().unwrap_or_default().to_owned(),
            ..Default::default()
        });
        let price = number(&m["last_price_dollars"])
            .or_else(|| number(&m["last_price"]).map(|p| p / 100.))
            .unwrap_or_default();
        e.volume += number(&m["volume_fp"])
            .or_else(|| number(&m["volume"]))
            .unwrap_or_default()
            * price;
        e.recent += number(&m["volume_24h_fp"]).unwrap_or_default() * price;
        let close = field(m, "close_time");
        if close > e.closes.as_str() {
            e.closes = close.to_owned();
        }
        let listed = m["open_time"]
            .as_str()
            .unwrap_or_else(|| field(m, "created_time"));
        if e.listed.is_empty() || !listed.is_empty() && listed < e.listed.as_str() {
            e.listed = listed.to_owned();
        }
    }
    events.into_values().collect()
}
struct Window<'a> {
    since: DateTime<Utc>,
    threshold: f64,
    limit: usize,
    pinned: Covered,
    fixture: Option<&'a Value>,
    odds: BTreeMap<String, Value>,
}
impl Window<'_> {
    async fn kalshi(&mut self, items: &[Event]) -> Vec<Value> {
        let mut totals = BTreeMap::new();
        for e in items {
            *totals.entry(&e.series).or_insert(0) += 1;
        }
        let mut ordered = items
            .iter()
            .filter(|e| !skip_series(&e.series, totals[&e.series]) && e.volume >= self.threshold)
            .collect::<Vec<_>>();
        ordered.sort_by(|a, b| b.volume.total_cmp(&a.volume));
        let mut out = vec![];
        for e in ordered.into_iter().take(self.limit) {
            let series = e.series.to_lowercase();
            let ticker = e.ticker.to_lowercase();
            if !self.odds.contains_key(&e.ticker) {
                let odds = if let Some(v) = self.fixture {
                    v["kalshiOdds"][&e.ticker].clone()
                } else {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    prediction_odds(&format!(
                        "https://kalshi.com/markets/{series}/market/{ticker}"
                    ))
                    .await
                    .unwrap_or_default()
                };
                self.odds.insert(e.ticker.clone(), odds);
            }
            let odds = &self.odds[&e.ticker];
            let title = field(odds, "title");
            if title.is_empty() {
                continue;
            }
            let slug = title
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-")
                .chars()
                .take(80)
                .collect::<String>();
            let slug = if slug.is_empty() { "market" } else { &slug };
            let covered = self
                .pinned
                .get(&("Kalshi", e.ticker.clone()))
                .or_else(|| self.pinned.get(&("Kalshi", e.series.clone())));
            out.push(json!({"exchange":"Kalshi","url":format!("https://kalshi.com/markets/{series}/{slug}/{ticker}"),"title":title,"kind":e.series,"closes":odds["closeTime"].as_str().unwrap_or(&e.closes),"listed":e.listed,"isNew":when(&e.listed).is_some_and(|d|d>=self.since),"volume":number(&odds["volume"]).unwrap_or(e.volume).round() as i64,"volume24h":e.recent.round() as i64,"odds":array(&odds["outcomes"]).iter().take(4).map(|r|json!({"label":r["label"],"chance":round(&r["probability"])})).collect::<Vec<_>>(),"coveredByPin":covered}));
        }
        out
    }
    async fn rank(&mut self, k: &[Event], p: &[Value], skip: &BTreeSet<String>) -> Vec<Value> {
        let mut merged = self.kalshi(k).await;
        merged.extend(polys(p, self.since, self.threshold, &self.pinned));
        merged.retain(|v| !skip.contains(field(v, "url")));
        merged.sort_by(|a, b| volume(b).total_cmp(&volume(a)));
        merged.truncate(self.limit);
        merged
    }
}
async fn load(
    name: &str,
    query: String,
    fixture: Option<&Value>,
    problems: &mut Vec<String>,
) -> Vec<Value> {
    if let Some(cache) = fixture {
        return array(&cache[name]).to_owned();
    }
    let mut rows = vec![];
    let kalshi = name.starts_with("kalshi");
    let mut cursor = String::new();
    let n = if name.starts_with("polyTop") { 60 } else { 100 };
    for page in 0..if kalshi {
        80
    } else if n == 60 {
        1
    } else {
        5
    } {
        let url = if kalshi {
            format!("{KALSHI}/markets?status=open&limit=1000&mve_filter=exclude&{query}{cursor}")
        } else {
            let order = if name == "polyTop24h" {
                "volume24hr"
            } else {
                "volume"
            };
            format!(
                "https://gamma-api.polymarket.com/events?active=true&closed=false&order={order}&ascending=false&limit={n}&offset={}&{query}",
                page * n
            )
        };
        let Some(reply) = market_json(&url).await else {
            problems.push(format!("{name}: page {} unavailable", page + 1));
            break;
        };
        if kalshi {
            rows.extend_from_slice(array(&reply["markets"]));
            let next = field(&reply, "cursor");
            if next.is_empty() {
                break;
            }
            cursor = format!(
                "&cursor={}",
                url::form_urlencoded::byte_serialize(next.as_bytes()).collect::<String>()
            );
            tokio::time::sleep(Duration::from_millis(150)).await;
        } else {
            rows.extend_from_slice(array(&reply));
            if array(&reply).len() < n {
                break;
            }
        }
    }
    rows
}
pub(super) async fn run(db: &Client, id: i32, v: &Value, cache: Option<&Value>) -> Result<Value> {
    let now = cache
        .and_then(|x| when(field(x, "now")))
        .unwrap_or_else(Utc::now);
    let prior=db.query_one(r#"SELECT max(j."utcFinishedDateTime") FROM "JobRun" j JOIN "JobRun" r ON r."jobId"=j."jobId" WHERE r.id=$1 AND j.status='ok'"#,&[&id]).await?.get::<_,Option<DateTime<Utc>>>(0);
    let since = (now - chrono::Duration::days(1)).min(prior.unwrap_or(now));
    let to = now + chrono::Duration::days(v["days"].as_i64().unwrap_or(7).clamp(1, 14));
    let iso = |d: DateTime<Utc>| d.to_rfc3339_opts(SecondsFormat::Millis, true);
    let mut pinned = Covered::new();
    for r in db.query(r#"SELECT p.id,links.url FROM "Pin" p CROSS JOIN LATERAL (SELECT p."sourceUrl" AS url UNION ALL SELECT x.url FROM "PinReference" x WHERE x."pinId"=p.id) links WHERE p."utcDeletedDateTime" IS NULL AND links.url ~* '(kalshi\.com|polymarket\.(us|com))/' ORDER BY p.id"#,&[]).await?{
        if let Some(key)=market_key(r.get(1)){pinned.entry(key).or_insert(r.get(0));}
    }
    let mut problems = vec![];
    let week = aggregate(
        &load(
            "kalshiWeek",
            format!(
                "min_close_ts={}&max_close_ts={}",
                now.timestamp(),
                to.timestamp()
            ),
            cache,
            &mut problems,
        )
        .await,
    );
    let mut recent = aggregate(
        &load(
            "kalshiNew",
            format!("min_created_ts={}", since.timestamp()),
            cache,
            &mut problems,
        )
        .await,
    );
    recent.retain(|e| when(&e.closes).is_some_and(|d| d > to));
    let pw = load(
        "polyWeek",
        format!("end_date_min={}&end_date_max={}", iso(now), iso(to)),
        cache,
        &mut problems,
    )
    .await;
    let pn = load(
        "polyNew",
        format!("start_date_min={}&end_date_min={}", iso(since), iso(to)),
        cache,
        &mut problems,
    )
    .await;
    let mut popular = load("polyTopVol", String::new(), cache, &mut problems).await;
    popular.extend(load("polyTop24h", String::new(), cache, &mut problems).await);
    let mut seen = BTreeSet::new();
    popular.retain(|x| seen.insert(field(x, "slug").to_owned()));
    let mut window = Window {
        since,
        threshold: v["minVolume"].as_i64().unwrap_or(10000).clamp(0, 10000000) as f64,
        limit: v["limit"].as_u64().unwrap_or(30).clamp(1, 60) as usize,
        pinned,
        fixture: cache,
        odds: BTreeMap::new(),
    };
    let this = window.rank(&week, &pw, &BTreeSet::new()).await;
    let new = window
        .rank(
            &recent,
            &pn,
            &this.iter().map(|x| field(x, "url").to_owned()).collect(),
        )
        .await;
    let interesting = window
        .rank(
            &[week.clone(), recent.clone()].concat(),
            &popular,
            &BTreeSet::new(),
        )
        .await;
    Ok(
        json!({"window":{"from":iso(now),"to":iso(to),"newSince":iso(since)},"read":{"kalshiEvents":week.len()+recent.len(),"polymarketEvents":pw.len()+pn.len()+popular.len()},"interesting":interesting,"thisWeek":this,"newlyListed":new,"problems":problems}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suppresses_recurring_noise() {
        assert!(skip_series("KXNASA", 3));
        assert!(!skip_series("KXDRAFT", 2));
        assert!(skip_series("KXWTI", 1));
        assert!(!skip_series("KXWTIMONTHLY", 10));
        assert!(noisy(&json!({"title":"A vs B"})));
        assert!(!noisy(&json!({"title":"Cup Final A vs B"})));
        assert!(noisy(&json!({"tags":[{"slug":"daily"}]})));
    }
    #[test]
    fn groups_stories_and_filters_placeholders() {
        let rows = json!([{"slug":"main","title":"First","tags":[{"slug":"space"}],"volume":100,"endDate":"2026-01-01T00:00:00Z","markets":[{"groupItemTitle":"Candidate A","outcomePrices":"[0.9]"},{"groupItemTitle":"Known","outcomePrices":"[0.8125]"}]},{"slug":"other","title":"Second","tags":[{"slug":"space"}],"volume":20,"endDate":"2026-01-02T00:00:00Z"},{"slug":"last","title":"Third","tags":[{"slug":"space"}],"volume":15,"endDate":"2026-01-06T00:00:00Z"}]);
        let v = polys(array(&rows), Utc::now(), 0., &Covered::new());
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["related"][0], "Second");
        assert_eq!(v[0]["odds"], json!([{"label":"Known","chance":0.813}]));
    }
    #[test]
    fn dollars_and_cents() {
        let rows = json!([{"event_ticker":"KXONE-A","volume_fp":"20","last_price_dollars":"0.5"},{"event_ticker":"KXONE-A","volume":10,"last_price":20}]);
        assert_eq!(aggregate(array(&rows))[0].volume, 12.);
    }
}
