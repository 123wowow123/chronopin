use super::*;
use chrono::Datelike;
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
const DOWN: S = S::BAD_GATEWAY;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/eci-chart", get(eci))
        .route("/api/pins/{id}/time-horizon", get(horizon))
        .route("/api/pins/{id}/param-chart", get(parameters))
        .route("/api/pins/{id}/model-chart", get(performance))
}
fn arr(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
include!("../model_frontier.rs");
fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn key(v: &V) -> &str {
    text(v, "key")
}
fn rx(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}
fn model_key(raw: &str) -> String {
    static PATTERNS: LazyLock<[Regex; 8]> = LazyLock::new(|| {
        [
            rx(r":(?:free|batch|extended|thinking|nitro|floor|exacto)$"),
            rx(r"\b(mistral|magistral)[- ]medium\b"),
            rx(r"\s*\([^)]*\)\s*"),
            rx(
                r"(?:[- ](?:xhigh|high|medium|low|minimal|max|thinking|reasoning|non-thinking|no-thinking|adaptive|preview|\d+k))+$",
            ),
            rx(r"[- ](?:20\d{2}-?\d{2}-?\d{2}|\d{2}-20\d{2}|\d{4}|\d{6,8})$"),
            rx(r"[-_\s]+"),
            rx(r"\bmediumx\b"),
            rx(r"\b([ov]) (\d)"),
        ]
    });
    let re = &*PATTERNS;
    let mut s = raw.trim().to_lowercase();
    s = re[0].replace(&s, "").into_owned();
    s = re[1].replace_all(&s, "$1 mediumx").into_owned();
    s = re[2]
        .replace_all(s.rsplit('/').next().unwrap_or_default(), " ")
        .trim()
        .to_string();
    for _ in 0..3 {
        let next = re[4].replace(&re[3].replace(&s, ""), "").into_owned();
        if next == s {
            break;
        }
        s = next;
    }
    let mut bytes = s.into_bytes();
    for i in 1..bytes.len().saturating_sub(1) {
        if bytes[i] == b'-'
            && bytes[i - 1].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && !bytes.get(i + 2).is_some_and(u8::is_ascii_alphanumeric)
        {
            bytes[i] = b'.'
        }
    }
    let s = String::from_utf8(bytes).expect("ASCII substitution");
    let s = re[5].replace_all(&s, " ");
    re[7]
        .replace_all(&re[6].replace_all(s.trim(), "medium"), "$1$2")
        .into_owned()
}
fn video_key(name: &str) -> String {
    static TAIL: LazyLock<Regex> =
        LazyLock::new(|| rx(r"\s+(?:a\d+b|v?\d+b|standard|preview|video)$"));
    let raw = model_key(name);
    let s = TAIL.replace(raw.trim_start_matches("dreamina "), "");
    if s == "grok imagine" {
        "grok imagine video".into()
    } else {
        s.into_owned()
    }
}
type Words = Vec<String>;
fn words(name: &str) -> Words {
    let mut result = String::new();
    let mut previous = false;
    for c in name.to_ascii_lowercase().chars() {
        if previous && c.is_ascii_digit() {
            result.push(' ')
        }
        result.push(if c.is_ascii_alphanumeric() || matches!(c, '.' | '+') {
            c
        } else {
            ' '
        });
        previous = c.is_ascii_alphabetic();
    }
    result.split_whitespace().map(str::to_owned).collect()
}
fn contains(title: &[String], run: &[String]) -> bool {
    !run.is_empty() && title.windows(run.len()).any(|s| s == run)
}
fn matches(title: &[String], run: &[String]) -> bool {
    static SIZE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\d+(?:\.\d+)?[bm]$"));
    if contains(title, run) {
        return true;
    }
    if run.len() < 3 || !SIZE.is_match(&run[run.len() - 1]) {
        return false;
    }
    let (size, family) = run.split_last().unwrap();
    title
        .windows(family.len())
        .enumerate()
        .any(|(i, s)| s == family && title[i + family.len()..].contains(size))
}
fn tail(s: &str) -> bool {
    matches!(s, "it" | "instruct" | "chat" | "base" | "turbo")
}
fn release(name: &str) -> Option<String> {
    static MODEL: LazyLock<Regex> = LazyLock::new(|| {
        rx(
            r"\b(claude(?: (?:opus|sonnet|haiku|fable|mythos))?|gpt|o|gemini|llama|composer|grok|deepseek [rv]|qwen|glm|kimi k|minimax m|mistral (?:small|medium|large)|gemma|mimo v|granite|veo|sora|wan|kling|seedance|grok imagine|gemini omni|hailuo|runway gen|luma ray|pixverse|skyreels|happyhorse) \d+(?:\.\d+)*(o)?(?: (mini|nano|pro|flash|ultra|lite|sonnet|opus|haiku|codex))?\b",
        )
    });
    let normalized = words(name).join(" ");
    let m = MODEL.captures(&normalized)?;
    let mut line = m[1].to_owned();
    if m.get(2).is_some() {
        line.push('o')
    }
    if let Some(v) = m.get(3) {
        line.push(' ');
        line.push_str(v.as_str());
    }
    Some(line)
}
#[derive(Clone)]
struct Pin {
    id: i32,
    title: String,
    words: Words,
    date: String,
    line: Option<String>,
}
impl Pin {
    fn new(row: &V) -> Option<Self> {
        let title = row["title"].as_str()?;
        Some(Self {
            id: i32::try_from(row["id"].as_i64()?).ok()?,
            title: title.into(),
            words: words(title),
            date: text(row, "date").into(),
            line: release(title),
        })
    }
    fn href(&self) -> String {
        crate::pages::pin_path(self.id, &self.title)
    }
}
struct Context {
    current: Pin,
    pins: Vec<Pin>,
    video: bool,
    ai: bool,
}
async fn context(app: &App, id: i32) -> Result<Context> {
    let row = rows(
        app,
        r#"SELECT id,title,to_char("utcStartDateTime" AT TIME ZONE 'UTC','YYYY-MM-DD') AS date,
 EXISTS(SELECT 1 FROM "PinTag" WHERE "pinId"=p.id AND name='Video Generation') AS video,
 EXISTS(SELECT 1 FROM "PinTag" WHERE "pinId"=p.id AND name IN('AI','AI Models')) AS ai
 FROM "Pin" p WHERE p.id=$1 AND "utcDeletedDateTime" IS NULL"#,
        &[&id],
    )
    .await?
    .pop()
    .ok_or(MISSING)?;
    let current = Pin::new(&row).ok_or(MISSING)?;
    let pins=rows(app,r#"SELECT p.id,p.title,to_char(p."utcStartDateTime" AT TIME ZONE 'UTC','YYYY-MM-DD') AS date FROM "Pin" p JOIN "PinTag" t ON t."pinId"=p.id WHERE t.name='AI Models' AND p."utcDeletedDateTime" IS NULL ORDER BY p."utcStartDateTime",p.id"#,&[]).await?.iter().filter_map(Pin::new).collect();
    let video = row["video"] == true
        || current
            .words
            .iter()
            .any(|w| matches!(w.as_str(), "sora" | "veo" | "happywan"))
        || current.line.as_deref().is_some_and(|s| {
            matches!(
                s,
                "wan"
                    | "kling"
                    | "seedance"
                    | "grok imagine"
                    | "gemini omni"
                    | "hailuo"
                    | "runway gen"
                    | "luma ray"
                    | "pixverse"
                    | "skyreels"
                    | "happyhorse"
            )
        });
    Ok(Context {
        current,
        pins,
        video,
        ai: row["ai"] == true,
    })
}
fn pin_for<'a>(pins: &'a [Pin], run: &[String], keys: &[Words]) -> Option<&'a Pin> {
    let mut run = run;
    let longer = keys
        .iter()
        .filter(|w| w.len() > run.len() && w.starts_with(run))
        .map(|w| {
            let mut w = w.as_slice();
            while w.len() > run.len() && tail(&w[w.len() - 1]) {
                w = &w[..w.len() - 1]
            }
            w
        })
        .filter(|w| w.len() > run.len())
        .collect::<Vec<_>>();
    while !run.is_empty() {
        let mut first = None;
        for p in pins.iter().filter(|p| matches(&p.words, run)) {
            first.get_or_insert(p);
            if !longer.iter().any(|k| matches(&p.words, k)) {
                return Some(p);
            }
        }
        if first.is_some() || !tail(&run[run.len() - 1]) {
            return first;
        }
        run = &run[..run.len() - 1]
    }
    None
}
fn ranked(data: &[V], title: &[String], field: &str, keys: &[Words]) -> Vec<usize> {
    let named: Vec<_> = keys
        .iter()
        .enumerate()
        .filter_map(|(i, k)| {
            let mut run = k.as_slice();
            while field == "elo" && run.len() > 1 && tail(&run[run.len() - 1]) {
                run = &run[..run.len() - 1]
            }
            ((field == "elo" && matches(title, run)) || contains(title, k)).then_some(i)
        })
        .collect();
    let mut own = named
        .iter()
        .copied()
        .filter(|&i| {
            !named
                .iter()
                .any(|&j| keys[j].len() > keys[i].len() && contains(&keys[j], &keys[i]))
        })
        .collect::<Vec<_>>();
    let score = |i: usize| num(&data[i][field]).unwrap_or_default();
    own.sort_by(|&a, &b| score(b).total_cmp(&score(a)));
    own
}
fn chronological(data: &[V], ctx: &Context, field: &str) -> Option<V> {
    let keys = data.iter().map(|v| words(key(v))).collect::<Vec<_>>();
    let own = ranked(data, &ctx.current.words, field, &keys);
    let main = own.first().copied();
    if main.is_none() && field == "eci" {
        return None;
    }
    let mut points = vec![];
    for (i, entry) in data.iter().enumerate() {
        let mut row = entry.clone();
        let mine = own.contains(&i);
        let pin = if Some(i) == main {
            Some(&ctx.current)
        } else {
            pin_for(&ctx.pins, &keys[i], &keys)
        };
        if let Some(pin) = pin {
            row["pinId"] = pin.id.into();
            if Some(i) != main {
                row["href"] = pin.href().into()
            }
        }
        if row["date"].is_null() {
            let date = if mine {
                Some(&ctx.current.date)
            } else {
                pin.map(|p| &p.date)
            };
            let Some(day) = date else { continue };
            row["date"] = day.clone().into();
        }
        row["thread"] = (ctx.current.line.is_some()
            && ((field == "params" && mine) || pin.is_some_and(|p| p.line == ctx.current.line)))
        .into();
        points.push(row)
    }
    if points.is_empty() {
        return None;
    }
    points.sort_by(|a, b| text(a, "date").cmp(text(b, "date")));
    let mut result = json!({"points":points,"pinned":main.map(|i|key(&data[i]))});
    if own.len() > 1 {
        result["also"] = json!(own[1..].iter().map(|&i| key(&data[i])).collect::<Vec<_>>())
    }
    Some(result)
}
fn scores(raw: &str) -> Result<Vec<V>> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(raw.as_bytes());
    let headers = reader.headers().map_err(|_| DOWN)?.clone();
    let ix = |name: &str| headers.iter().position(|s| s == name);
    let (name, eci, date) = (
        ix("Display name").ok_or(DOWN)?,
        ix("eci").ok_or(DOWN)?,
        ix("date").ok_or(DOWN)?,
    );
    let mut seen = HashSet::new();
    let mut points = vec![];
    for record in reader.records() {
        let r = record.map_err(|_| DOWN)?;
        let field = |i: Option<usize>| {
            i.and_then(|i| r.get(i))
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let (Some(name), Some(score), Some(date)) = (
            field(Some(name)),
            field(Some(eci))
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite()),
            field(Some(date)).and_then(|s| s.parse::<NaiveDate>().ok()),
        ) else {
            continue;
        };
        let key = model_key(name);
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        let num = |s: &str| {
            field(ix(s))
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite())
        };
        points.push(json!({"name":name,"key":key,"eci":score,"date":date,"organization":field(ix("Organization")),"low":num("eci_ci_low"),"high":num("eci_ci_high"),"open":field(ix("Accessibility group")).is_some_and(|s|s.to_lowercase().contains("open"))}))
    }
    points.sort_by(|a, b| {
        text(a, "date")
            .cmp(text(b, "date"))
            .then_with(|| num(&b["eci"]).unwrap().total_cmp(&num(&a["eci"]).unwrap()))
    });
    let mut best = f64::NEG_INFINITY;
    for p in &mut points {
        let score = num(&p["eci"]).unwrap();
        p["frontier"] = (score > best).into();
        best = best.max(score)
    }
    Ok(points)
}
async fn index() -> Result<Vec<V>> {
    let csv = external::text("https://epoch.ai/data/eci_scores.csv", 3600)
        .await
        .ok_or(DOWN)?;
    scores(&csv)
}
fn reply(data: Option<V>, ttl: &'static str) -> Response {
    match data {
        Some(v) => ([("cache-control", ttl)], Json(v)).into_response(),
        None => S::NO_CONTENT.into_response(),
    }
}
async fn eci(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let ctx = context(&app, id).await?;
    Ok(reply(
        chronological(&index().await?, &ctx, "eci"),
        "public, max-age=3600",
    ))
}
#[derive(Default)]
struct Universe {
    points: Vec<V>,
    unscored: Vec<V>,
    unpriced: Vec<V>,
    published: Option<String>,
    dates: HashMap<String, String>,
    aliases: HashMap<String, Vec<String>>,
}
fn prices(data: &V, universe: &mut Universe, video: bool) -> BTreeMap<String, V> {
    let mut out: BTreeMap<String, V> = BTreeMap::new();
    if video {
        for row in arr(data) {
            let id = key(row).to_owned();
            universe.aliases.insert(
                id.clone(),
                arr(&row["aliases"])
                    .iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect(),
            );
            out.insert(id,json!({"key":key(row),"name":row["name"],"organization":row["organization"],"price":row["price"],"year":row["year"]}));
        }
        return out;
    }
    for v in arr(&data["data"]) {
        let id = text(v, "id");
        if id.is_empty() || id.ends_with(":free") || id.ends_with(":batch") {
            continue;
        }
        let (Some(a), Some(b), Some(t)) = (
            num(&v["pricing"]["prompt"]),
            num(&v["pricing"]["completion"]),
            v["created"]
                .as_i64()
                .and_then(|s| DateTime::from_timestamp(s, 0)),
        ) else {
            continue;
        };
        if a <= 0. || b <= 0. {
            continue;
        }
        let key = model_key(id);
        let price = (5. * a + b) / 6. * 1e6;
        let raw = v["name"].as_str().unwrap_or(id);
        let name = raw.split_once(':').map(|(_, s)| s.trim()).unwrap_or(raw);
        let date = t.date_naive().to_string();
        let first = universe
            .dates
            .entry(key.clone())
            .or_insert_with(|| date.clone());
        if date < *first {
            *first = date
        }
        let row = out.entry(key.clone()).or_insert_with(
            || json!({"name":name,"key":key,"price":price,"year":t.year(),"organization":null}),
        );
        row["price"] = price.min(num(&row["price"]).unwrap_or(price)).into();
        row["year"] = i64::from(t.year())
            .min(row["year"].as_i64().unwrap_or_default())
            .into();
    }
    out
}
fn combine(arena: &[V], raw_prices: &V, video: bool) -> Universe {
    let mut result = Universe::default();
    let mut prices = prices(raw_prices, &mut result, video);
    let mut scores: BTreeMap<String, V> = BTreeMap::new();
    for row in arena {
        let name = text(row, "model_name");
        let Some(elo) = num(&row["rating"]) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if let Some(s) = row["leaderboard_publish_date"].as_str() {
            if video {
                result
                    .published
                    .get_or_insert_with(|| s.chars().take(10).collect());
            } else if result.published.as_deref().is_none_or(|p| s > p) {
                result.published = Some(s.into())
            }
        }
        let key = if video {
            let raw = video_key(name);
            result
                .aliases
                .iter()
                .find(|(_, aliases)| aliases.contains(&raw))
                .map(|(k, _)| k.clone())
                .unwrap_or(raw)
        } else {
            model_key(name)
        };
        if key.is_empty() {
            continue;
        }
        let elo = elo.round() as i64;
        if scores
            .get(&key)
            .and_then(|v| v["elo"].as_i64())
            .is_some_and(|s| s >= elo)
        {
            continue;
        }
        scores.insert(
            key.clone(),
            json!({"key":key,"name":name,"organization":row["organization"],"elo":elo}),
        );
    }
    for (key, mut row) in scores {
        if let Some(mut price) = prices.remove(&key) {
            if !video {
                price["name"] = row["name"].take()
            }
            if price["organization"].is_null() {
                price["organization"] = row["organization"].take()
            }
            price["elo"] = row["elo"].take();
            result.points.push(price);
        } else {
            result.unpriced.push(row)
        }
    }
    result.unscored = prices.into_values().collect();
    frontier(&mut result.points);
    result
}
async fn rankings(video: bool) -> Result<Vec<V>> {
    let mut rows = vec![];
    let kind = if video { "text_to_video" } else { "text" };
    for page in 0..if video { 1 } else { 8 } {
        let url = format!(
            "https://datasets-server.huggingface.co/rows?dataset=lmarena-ai/leaderboard-dataset&config={kind}&split=latest&offset={}&length=100",
            page * 100
        );
        let mut data = external::json(&url, 3600).await.ok_or(DOWN)?;
        let previous = rows.len();
        for item in data["rows"].as_array_mut().ok_or(DOWN)? {
            let row = item["row"].take();
            if row["category"] == "overall" || (video && row["category"].is_null()) {
                rows.push(row)
            }
        }
        if rows.len() - previous < 100 {
            break;
        }
    }
    Ok(rows)
}
async fn rates(video: bool) -> Result<V> {
    if !video {
        return external::json("https://openrouter.ai/api/v1/models", 3600)
            .await
            .ok_or(DOWN);
    }
    let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
    let raw = tokio::fs::read(format!("{root}/src/server/data/videoModelPrices.json"))
        .await
        .map_err(db_error)?;
    serde_json::from_slice(&raw).map_err(db_error)
}
// Cost and parameter charts share one provider refresh. Keep the last good
// snapshot for up to one additional hour when a provider is unavailable.
const FRESH: Duration = Duration::from_secs(3600);
const RETRY: Duration = Duration::from_secs(15);

#[derive(Default)]
struct ChartCache {
    good: Option<(Instant, Arc<Universe>)>,
    retry_at: Option<Instant>,
}

impl ChartCache {
    fn cached(&self, now: Instant) -> Option<Result<Arc<Universe>>> {
        let waiting = self.retry_at.is_some_and(|until| now < until);
        if let Some((loaded, data)) = &self.good {
            let age = now.saturating_duration_since(*loaded);
            if age < FRESH || (waiting && age < FRESH * 2) {
                return Some(Ok(data.clone()));
            }
        }
        waiting.then_some(Err(DOWN))
    }
}

async fn universe(video: bool) -> Result<Arc<Universe>> {
    static CACHE: LazyLock<[tokio::sync::Mutex<ChartCache>; 2]> = LazyLock::new(Default::default);
    let mut cache = CACHE[usize::from(video)].lock().await;
    if let Some(result) = cache.cached(Instant::now()) {
        return result;
    }
    for attempt in 0..2 {
        if let Ok((rows, prices)) = tokio::try_join!(rankings(video), rates(video)) {
            let data = Arc::new(combine(&rows, &prices, video));
            if !data.points.is_empty() {
                cache.good = Some((Instant::now(), data.clone()));
                cache.retry_at = None;
                return Ok(data);
            }
        }
        if attempt == 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
    }
    let now = Instant::now();
    cache.retry_at = Some(now + RETRY);
    cache.cached(now).unwrap_or(Err(DOWN))
}
fn chart(ctx: &Context, data: &Universe) -> Option<V> {
    if ctx.video && data.points.is_empty() {
        return None;
    }
    let words_of = |v: &V| words(key(v));
    let keys = data.points.iter().map(words_of).collect::<Vec<_>>();
    let mut named = ranked(&data.points, &ctx.current.words, "elo", &keys);
    let aliases = |v: &V| data.aliases.get(key(v)).into_iter().flatten();
    let title_matches = |v: &V| {
        contains(&ctx.current.words, &words_of(v))
            || aliases(v).any(|s| contains(&ctx.current.words, &words(s)))
    };
    if ctx.video {
        named = data
            .points
            .iter()
            .enumerate()
            .filter_map(|(i, v)| title_matches(v).then_some(i))
            .collect();
        named.sort_by_key(|&i| std::cmp::Reverse(key(&data.points[i]).len()));
        named.truncate(1);
    }
    let main = named.first().copied();
    let mut chart = json!({"pinned":null,"pinnedYear":null,"publishedOn":data.published});
    if ctx.video {
        chart["kind"] = "video".into()
    }
    let mut years = BTreeSet::new();
    let mut points = vec![];
    for (i, raw) in data.points.iter().enumerate() {
        let mut row = raw.clone();
        let current = main == Some(i);
        let pin = if current {
            Some(&ctx.current)
        } else {
            pin_for(&ctx.pins, &keys[i], &keys)
                .or_else(|| aliases(raw).find_map(|s| pin_for(&ctx.pins, &words(s), &keys)))
        };
        if let Some(pin) = pin {
            row["pinId"] = pin.id.into();
            row["href"] = pin.href().into();
            row["thread"] = (ctx.current.line.is_some()
                && pin.line == ctx.current.line
                && (!ctx.video || !current))
                .into();
        } else if !ctx.video {
            continue;
        }
        if current {
            chart["pinned"] = row["key"].clone();
            chart["pinnedYear"] = row["year"].clone()
        }
        if let Some(y) = row["year"].as_i64() {
            years.insert(y);
        }
        points.push(row)
    }
    if main.is_none() {
        let mut known = false;
        for (name, options) in [("unscored", &data.unscored), ("unpriced", &data.unpriced)] {
            if let Some(raw) = options
                .iter()
                .filter(|v| title_matches(v))
                .max_by_key(|v| key(v).len())
            {
                let mut item = raw.clone();
                if item["year"].is_null() {
                    item["year"] = ctx
                        .current
                        .date
                        .get(..4)
                        .and_then(|s| s.parse::<i32>().ok())
                        .into()
                }
                if let Some(y) = item["year"].as_i64() {
                    years.insert(y);
                }
                chart["pinnedYear"] = item["year"].clone();
                chart[name] = item;
                known = true;
                break;
            }
        }
        if !known {
            if ctx.current.line.is_none() && !ctx.ai && !ctx.video {
                return None;
            }
            chart["performanceUnpublished"] = true.into();
        }
    } else {
        let also = named
            .iter()
            .skip(1)
            .map(|&i| key(&data.points[i]))
            .filter(|&k| points.iter().any(|v| key(v) == k))
            .collect::<Vec<_>>();
        if !also.is_empty() {
            chart["also"] = json!(also)
        }
    }
    chart["points"] = V::Array(points);
    chart["years"] = json!(years.into_iter().rev().collect::<Vec<_>>());
    Some(chart)
}
async fn performance(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let ctx = context(&app, id).await?;
    let data = universe(ctx.video).await?;
    let payload = chart(&ctx, &data);
    let ttl = if payload.as_ref().is_some_and(|p| !p["pinned"].is_null()) {
        "public, max-age=3600"
    } else {
        "public, max-age=600"
    };
    Ok(reply(payload, ttl))
}
fn calibration(data: &V) -> Result<Vec<V>> {
    let mut output = BTreeMap::new();
    for (table, open) in [
        ("calibration_points", true),
        ("proprietary_estimates", false),
    ] {
        for row in arr(&data[table]) {
            let name = text(row, "model")
                .trim_end_matches("-thinking")
                .trim_end_matches("-think");
            let key = model_key(name);
            let Some(params) =
                num(&row[if open { "params_B" } else { "estimated_B" }]).filter(|n| *n > 0.)
            else {
                continue;
            };
            let thinking = row["thinking"] == true;
            if key.is_empty()
                || matches!(output.get(&key), Some((false, _)))
                || (thinking && output.contains_key(&key))
            {
                continue;
            }
            let interval = |s: &str| num(&row[s]).filter(|n| !open && *n > 0.);
            output.insert(key.clone(),(thinking,json!({"key":key,"name":name,"organization":row["vendor"],"params":params,"low":interval("pi_lo"),"high":interval("pi_hi"),"open":open})));
        }
    }
    if output.is_empty() {
        return Err(DOWN);
    }
    Ok(output.into_values().map(|(_, v)| v).collect())
}
async fn parameters(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let ctx = context(&app, id).await?;
    if ctx.video {
        return Ok(S::NO_CONTENT.into_response());
    }
    let (study, universe, scores) = tokio::join!(
        external::json("https://01.me/research/ikp/data/calibration.json", 3600),
        universe(false),
        index()
    );
    let universe = universe?;
    let mut models = calibration(&study.ok_or(DOWN)?)?;
    if chart(&ctx, &universe).is_none() {
        return Ok(S::NO_CONTENT.into_response());
    }
    let mut dates = universe.dates.clone();
    let mut names = HashMap::new();
    for p in universe
        .points
        .iter()
        .chain(&universe.unpriced)
        .chain(&universe.unscored)
        .chain(scores.unwrap_or_default().iter())
    {
        names.insert(key(p).to_owned(), p["name"].clone());
        if let Some(date) = p["date"].as_str() {
            dates.insert(key(p).to_owned(), date.to_string());
        }
    }
    for row in &mut models {
        if let Some(name) = names.get(key(row)) {
            row["name"] = name.clone()
        }
        if let Some(date) = dates.get(key(row)) {
            row["date"] = date.clone().into()
        }
    }
    Ok(reply(
        chronological(&models, &ctx, "params"),
        "public, max-age=3600",
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comparison_refresh_does_not_extend_stale_data() {
        let now = Instant::now();
        let mut cache = ChartCache {
            good: Some((now, Arc::new(Universe::default()))),
            retry_at: None,
        };
        assert!(matches!(cache.cached(now), Some(Ok(_))));
        assert!(cache.cached(now + FRESH).is_none());
        cache.retry_at = Some(now + FRESH + RETRY);
        assert!(matches!(cache.cached(now + FRESH), Some(Ok(_))));
        assert!(cache.cached(now + FRESH + RETRY).is_none());
        cache.retry_at = Some(now + FRESH * 2 + RETRY);
        assert!(matches!(cache.cached(now + FRESH * 2), Some(Err(_))));
        cache.good = None;
        assert!(matches!(cache.cached(now + FRESH * 2), Some(Err(_))));
        assert!(cache.cached(now + FRESH * 2 + RETRY).is_none());
    }
    #[test]
    fn keys_and_sizes() {
        assert_eq!(
            model_key("vendor/Claude-Opus-4-6-thinking-20260501"),
            "claude opus 4.6"
        );
        assert_eq!(model_key("mistral-medium"), "mistral medium");
        assert_eq!(model_key("granite-4.2-8b"), "granite 4.2 8b");
        assert!(matches(
            &words("Llama 3.1 8B, 70B and 405B"),
            &words("llama 3.1 70b")
        ));
    }
    #[test]
    fn earliest_date_and_highest_score() {
        let points=scores("Display name,date,eci,Accessibility group\nFoo,2026-03-01,3,Open\nBar,2026-02-01,5,Closed\nBaz,2026-02-01,7,Open").unwrap();
        assert_eq!(points[0]["key"], "baz");
        assert_eq!(points[0]["frontier"], true);
        assert_eq!(points[1]["frontier"], false);
        let sizes=calibration(&json!({"calibration_points":[{"model":"one","params_B":7}],"proprietary_estimates":[{"model":"one-thinking","estimated_B":9,"thinking":true}]})).unwrap();
        assert_eq!(sizes.len(), 1);
        assert_eq!(sizes[0]["params"], 7.);
    }
    #[test]
    fn cost_frontier_and_aliases() {
        let mut points = vec![
            json!({"price":2,"year":2026,"elo":17}),
            json!({"price":1,"year":2026,"elo":18}),
            json!({"price":2,"year":2025,"elo":12}),
        ];
        frontier(&mut points);
        assert_eq!(points[0]["frontier"], false);
        assert_eq!(points[2]["frontier"], true);
        let v = combine(
            &[json!({"model_name":"HappyWan","rating":7.3})],
            &json!([{"key":"wan 4.0","aliases":["happywan"],"price":1,"name":"Wan","year":2026}]),
            true,
        );
        assert_eq!(v.points[0]["key"], "wan 4.0");
    }
}

// METR publishes the scalar metrics below as a block mapping. Restrict
// parsing to this schema and never expand YAML aliases or custom tags.
fn metr_name(slug: &str) -> String {
    static DATE: LazyLock<Regex> = LazyLock::new(|| rx(r"_\d{4}_\d{2}_\d{2}|_\d{8}$"));
    static GPT: LazyLock<Regex> = LazyLock::new(|| rx(r"^gpt(\d)"));
    static CLAUDE: LazyLock<Regex> =
        LazyLock::new(|| rx(r"^claude ([4-9])(?: (\d))? (opus|sonnet|haiku)$"));
    static VERSION: LazyLock<Regex> = LazyLock::new(|| rx(r"\b(\d) (\d)\b"));
    let s = DATE.replace_all(slug.trim_end_matches("_inspect"), "");
    let s = GPT.replace(&s, "gpt_$1").replace('_', " ");
    let s = CLAUDE.replace(&s, "claude $3 $1 $2");
    let s = VERSION
        .replace_all(s.trim(), "$1.$2")
        .replace("mythos preview early", "mythos preview (early)");
    let mut name = s
        .split_whitespace()
        .map(|word| {
            if word == "gpt" {
                return "GPT".into();
            }
            if word.starts_with('o') && word.as_bytes().get(1).is_some_and(u8::is_ascii_digit) {
                return word.to_owned();
            }
            let mut letters = word.chars();
            let first = letters.next().unwrap_or_default().to_ascii_uppercase();
            format!("{first}{}", letters.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ");
    if name.starts_with("GPT ") && name.as_bytes().get(4).is_some_and(u8::is_ascii_digit) {
        name.replace_range(3..4, "-");
    }
    name.replace("Davinci 002", "Davinci-002")
}
fn horizons(raw: &str) -> Result<Vec<V>> {
    // Keep input ordering for releases that share a date.
    let mut models = Vec::<(String, V)>::new();
    let mut parents = Vec::<(usize, &str)>::new();
    let mut found = false;
    for line in raw.lines() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let Some((k, value)) = body.split_once(':') else {
            continue;
        };
        let k = k.trim().trim_matches(['\'', '"']);
        if k.starts_with('#') || k.starts_with('-') {
            continue;
        }
        let value = value
            .split('#')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches(['\'', '"']);
        while parents.last().is_some_and(|(depth, _)| *depth >= indent) {
            parents.pop();
        }
        if parents.is_empty() && k == "results" {
            found = true;
        }
        if parents.first().is_some_and(|(_, root)| *root == "results") {
            if parents.len() == 1 {
                models.push((k.to_owned(), json!({})));
            } else if let Some((_, point)) = models.last_mut() {
                if parents.len() == 2 && k == "release_date" {
                    point["date"] = value.into();
                }
                if parents.len() == 4 && parents[2].1 == "metrics" {
                    let field = match parents[3].1 {
                        "p50_horizon_length" => "p50",
                        "p80_horizon_length" => "p80",
                        _ => continue,
                    };
                    let property = match k {
                        "estimate" => "minutes",
                        "ci_low" => "low",
                        "ci_high" => "high",
                        _ => continue,
                    };
                    if let Ok(n) = value.parse::<f64>()
                        && n.is_finite()
                    {
                        point[field][property] = n.into();
                    }
                }
            }
        }
        if value.is_empty() {
            parents.push((indent, k));
        }
    }
    if !found {
        return Err(DOWN);
    }
    let mut counts = HashMap::<String, usize>::new();
    let mut points = Vec::new();
    for (slug, mut point) in models {
        if text(&point, "date").parse::<NaiveDate>().is_err() {
            continue;
        }
        for field in ["p50", "p80"] {
            let v = &point[field];
            point[field] = if v["minutes"].as_f64().is_some_and(|m| m > 0.) {
                json!({"minutes":v["minutes"],"low":v["low"],"high":v["high"]})
            } else {
                V::Null
            };
        }
        if point["p50"].is_null() && point["p80"].is_null() {
            continue;
        }
        let name = metr_name(&slug);
        *counts.entry(name.clone()).or_default() += 1;
        point["name"] = name.into();
        points.push(point);
    }
    for p in &mut points {
        let name = text(p, "name").to_owned();
        let mut k = name.to_lowercase();
        if counts[&name] > 1 {
            let day = text(p, "date").parse::<NaiveDate>().map_err(|_| DOWN)?;
            k.push_str(&format!(" {day}"));
            p["name"] = format!("{name} ({})", day.format("%b %Y")).into();
        }
        p["key"] = k.into();
    }
    points.sort_by(|a, b| text(a, "date").cmp(text(b, "date")));
    Ok(points)
}
fn horizon_chart(mut points: Vec<V>, ctx: &Context) -> Option<V> {
    let date = rx(r" \d{4}-\d{2}-\d{2}$");
    let keys = points.iter().map(|p| words(key(p))).collect::<Vec<_>>();
    let own = points
        .iter()
        .filter(|p| contains(&ctx.current.words, &words(&date.replace(key(p), ""))))
        .max_by_key(|p| (key(p).len(), text(p, "date")))?
        .get("key")?
        .clone();
    for point in &mut points {
        if point["key"] == own {
            point["pinId"] = ctx.current.id.into();
        } else if let Some(pin) = pin_for(&ctx.pins, &words(&date.replace(key(point), "")), &keys) {
            point["pinId"] = pin.id.into();
            point["href"] = pin.href().into();
        }
    }
    Some(json!({"points":points,"pinned":own}))
}
async fn horizon(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let ctx = context(&app, id).await?;
    let body = external::text("https://metr.org/assets/benchmark_results_1_1.yaml", 3600)
        .await
        .ok_or(DOWN)?;
    Ok(reply(
        horizon_chart(horizons(&body)?, &ctx),
        "public, max-age=3600",
    ))
}
#[cfg(test)]
mod horizon_tests {
    use super::*;
    #[test]
    fn metrics_and_duplicate_releases() {
        assert_eq!(metr_name("claude_4_1_opus"), "Claude Opus 4.1");
        assert_eq!(metr_name("gpt4o"), "GPT-4o");
        let sample = "results:\n  claude_3_5_sonnet_20241020_inspect:\n    release_date: 2024-10-20\n    metrics:\n      p50_horizon_length:\n        estimate: 22\n        ci_low: 10\n  claude_3_5_sonnet_20240620_inspect:\n    release_date: '2024-06-20'\n    metrics:\n      p80_horizon_length:\n        estimate: 6.2\n";
        let rows = horizons(sample).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], "Claude 3.5 Sonnet (Jun 2024)");
        assert_eq!(rows[1]["p50"]["low"], 10.);
        assert_eq!(rows[1]["key"], "claude 3.5 sonnet 2024-10-20");
        let current = Pin::new(&json!({"id":12,"title":"Claude 3.5 Sonnet launches"})).unwrap();
        let ctx = Context {
            current,
            pins: vec![],
            video: false,
            ai: true,
        };
        assert_eq!(horizon_chart(rows, &ctx).unwrap()["points"][1]["pinId"], 12);
    }
}
