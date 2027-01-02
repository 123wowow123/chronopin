use super::*;
use crate::db_error;
use chrono::{Duration, Months, SubsecRound};
use tokio_postgres::types::ToSql;

// Tokenize quoted names, preserving apostrophes inside unquoted words.
pub(super) fn terms(s: &str) -> Vec<String> {
    let mut words = vec![];
    let mut word = String::new();
    let mut quote = None;
    for c in s.chars() {
        let c = match c {
            '“' | '”' => '"',
            '‘' | '’' => '\'',
            _ => c,
        };
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none()
            && (word.is_empty() || word.ends_with(':'))
            && matches!(c, '"' | '\'')
        {
            quote = Some(c);
        } else if c.is_whitespace() && quote.is_none() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn comparison(s: &str) -> (&str, &str) {
    for op in [">=", "<=", ">", "<", "="] {
        if let Some(v) = s.strip_prefix(op) {
            return (op, v);
        }
    }
    ("", s)
}
fn date_range(s: &str, tz: Tz) -> Result<(NaiveDate, NaiveDate)> {
    let today = Utc::now().with_timezone(&tz).date_naive();
    let d = match s {
        "today" => today,
        "yesterday" => today - Duration::days(1),
        "tomorrow" => today + Duration::days(1),
        _ if s.len() == 7 => {
            let first: NaiveDate = format!("{s}-01").parse().map_err(|_| BAD)?;
            return Ok((first, first.checked_add_months(Months::new(1)).ok_or(BAD)?));
        }
        _ => s.parse().map_err(|_| BAD)?,
    };
    Ok((d, d.succ_opt().ok_or(BAD)?))
}

#[derive(Default)]
struct Filter {
    params: Vec<Box<dyn ToSql + Send + Sync>>,
    text: Vec<String>,
}
impl Filter {
    fn bind<T: ToSql + Sync + Send + 'static>(&mut self, v: T) -> String {
        self.params.push(Box::new(v));
        format!("${}", self.params.len())
    }
    fn date(&mut self, k: &str, v: &str, tz: Tz) -> Result<String> {
        let (op, s) = comparison(v);
        let (from, to) = if let Some((a, b)) = s.split_once("..") {
            (date_range(a, tz)?.0, date_range(b, tz)?.1)
        } else {
            date_range(s, tz)?
        };
        let z = self.bind(tz.name());
        let column = match k {
            "date" => format!(
                r#"(p."utcStartDateTime" AT TIME ZONE CASE WHEN p."allDay" THEN 'UTC' ELSE {z}::text END)::date"#
            ),
            "posted" => format!(r#"(p."utcCreatedDateTime" AT TIME ZONE {z}::text)::date"#),
            _ => format!(r#"(u."utcCreatedDateTime" AT TIME ZONE {z}::text)::date"#),
        };
        let expr = match op {
            "<=" => format!("{column} < {}", self.bind(to)),
            "<" => format!("{column} < {}", self.bind(from)),
            ">=" => format!("{column} >= {}", self.bind(from)),
            ">" => format!("{column} >= {}", self.bind(to)),
            _ => format!(
                "({column} >= {} AND {column} < {})",
                self.bind(from),
                self.bind(to)
            ),
        };
        Ok(if k == "updated" {
            format!(r#"EXISTS(SELECT 1 FROM "PinUpdate" u WHERE u."pinId"=p.id AND {expr})"#)
        } else {
            expr
        })
    }
    fn predicate(&mut self, q: &str, tz: Tz) -> Result<String> {
        if q.len() > 2048 {
            return Err(BAD);
        }
        let words = terms(q);
        if words.len() > 48 {
            return Err(BAD);
        }
        let mut or = vec![];
        for group in words.split(|s| s.eq_ignore_ascii_case("or")) {
            let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut and = vec![];
            for term in group {
                if term.eq_ignore_ascii_case("and") {
                    continue;
                }
                let (key, v) = if term.starts_with('@') {
                    ("user", term.as_str())
                } else if let Some(ticker) = term
                    .strip_prefix('$')
                    .filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
                {
                    ("ticker", ticker)
                } else {
                    term.split_once(':').unwrap_or(("", term.as_str()))
                };
                let key = key.to_lowercase();
                let k = key.as_str();
                if v.is_empty() || k == "name" {
                    continue;
                }
                let val = match k {
                    "date" | "updated" | "posted" => self.date(k, v, tz)?,
                    "tag" | "category" | "-tag" => {
                        let a = self.bind(v.to_string());
                        format!(
                            r#"{} EXISTS (SELECT 1 FROM "PinTagView" t WHERE t."pinId"=p.id AND t.name={a}::text::citext)"#,
                            if k == "-tag" { "NOT" } else { "" }
                        )
                    }
                    "taste" | "carperf" | "dining" | "hotel" => {
                        let (kind, table) = match k {
                            "carperf" => ("car-performance", "PinCarPerf"),
                            "dining" => (k, "PinDining"),
                            "hotel" => (k, "PinHotel"),
                            _ => (k, "PinTaste"),
                        };
                        // Interpolate only the canonical column from the renderer's whitelist.
                        let test = if v.eq_ignore_ascii_case("any") {
                            String::new()
                        } else if let Some(axis) = analytics::axes(kind)
                            .iter()
                            .find(|axis| axis.eq_ignore_ascii_case(v))
                        {
                            format!(r#" AND f."{axis}" >= 3"#)
                        } else {
                            return Err(BAD);
                        };
                        format!(r#"EXISTS(SELECT 1 FROM "{table}" f WHERE f."pinId"=p.id{test})"#)
                    }
                    "rubric" => {
                        let year = v
                            .parse::<i32>()
                            .ok()
                            .filter(|n| (2020..=2100).contains(n))
                            .ok_or(BAD)?;
                        let param = self.bind(year);
                        let tests = ["PinCarPerf","PinGasCarPerf","PinGamePerf","PinAircraftPerf","PinLlmPerf","PinVideoPerf"].map(|table|
                            format!(r#"EXISTS(SELECT 1 FROM "{table}" f WHERE f."pinId"=p.id AND f."rubricYear"={param}::int)"#)
                        );
                        format!("({})", tests.join(" OR "))
                    }
                    "pin" => {
                        let ids = v
                            .split(',')
                            .filter_map(|s| s.split('=').next()?.parse::<i32>().ok())
                            .collect::<Vec<_>>();
                        format!("p.id=ANY({}::integer[])", self.bind(ids))
                    }
                    "user" => format!(
                        r#"EXISTS(SELECT 1 FROM "User" u WHERE u.id=p."userId" AND lower(ltrim(u."userName"::text,'@'))=lower({}))"#,
                        self.bind(v.trim_start_matches('@').to_owned())
                    ),
                    "company" => {
                        format!(r#"lower(c.name::text)=lower({})"#, self.bind(v.to_owned()))
                    }
                    "person" => {
                        let name = self.bind(v.to_owned());
                        format!(
                            r#"EXISTS(SELECT 1 FROM "PinPerson" l JOIN "Person" pe ON pe.id=l."personId" WHERE l."pinId"=p.id AND (lower(pe.name)=lower({name}) OR pe.slug=lower({name})))"#
                        )
                    }
                    "ticker" => {
                        let a = self.bind(v.to_owned());
                        format!(
                            r#"(upper(c."tickerSymbol"::text)=upper({a}) OR EXISTS(SELECT 1 FROM "PinTicker" t WHERE t."pinId"=p.id AND t."utcRemovedDateTime" IS NULL AND upper(t.symbol::text)=upper({a})))"#
                        )
                    }
                    "place" => format!(
                        "strpos(lower(p.address::text),lower({}))>0",
                        self.bind(v.to_owned())
                    ),
                    "site" => {
                        let host = v
                            .split("//")
                            .last()
                            .unwrap_or_default()
                            .split('/')
                            .next()
                            .unwrap_or_default()
                            .trim_start_matches("www.")
                            .to_lowercase();
                        let a = self.bind(host);
                        format!(
                            r#"right('.'||lower(split_part(p."sourceUrl",'/',3)),length({a})+1)='.'||{a}"#
                        )
                    }
                    "confidence" => match v {
                        "low" | "medium" | "high" => {
                            let clause = match v {
                                "low" => "<50",
                                "medium" => "BETWEEN 50 AND 74",
                                _ => ">=75",
                            };
                            format!(
                                r#"EXISTS(SELECT 1 FROM "PinConfidence" cf WHERE cf."pinId"=p.id AND cf.score {clause})"#
                            )
                        }
                        _ => format!(
                            r#"lower(p."dateConfidence"::text)=lower({})"#,
                            self.bind(if v == "unverified" { "unknown" } else { v }.to_owned())
                        ),
                    },
                    "platform" | "rated" => {
                        let column = if k == "platform" {
                            "platforms"
                        } else {
                            "maturityRating"
                        };
                        format!(
                            r#"EXISTS(SELECT 1 FROM "PinGameInfo" g WHERE g."pinId"=p.id AND strpos(lower(g."{column}"::text),lower({}))>0)"#,
                            self.bind(v.to_owned())
                        )
                    }
                    "power" if matches!(v, "generation" | "usage" | "storage") => {
                        let kind = self.bind(v.to_owned());
                        format!(
                            r#"EXISTS(SELECT 1 FROM "PinPower" f WHERE f."pinId"=p.id AND f.kind::text={kind})"#
                        )
                    }
                    "mw" | "power" | "energy" | "acres" | "sqft" | "rating" | "chips" | "water"
                    | "generators" | "cost" | "impact" => {
                        let (op, num) = comparison(v);
                        let op = if op.is_empty() { ">=" } else { op };
                        let n = num
                            .trim_end_matches('%')
                            .parse::<f64>()
                            .ok()
                            .filter(|n| n.is_finite())
                            .ok_or(BAD)?;
                        let a = self.bind(n);
                        let (table, col) = match k {
                            "impact" => ("PinMarketImpact", "weight"),
                            "mw" | "power" => ("PinPower", "megawatts"),
                            "energy" => ("PinEnergy", "gwh"),
                            "acres" => ("PinProject", "acres"),
                            "sqft" => ("PinProject", "sqft"),
                            "water" => ("PinDatacenter", "\"waterGallonsPerDay\""),
                            "generators" => ("PinDatacenter", "generators"),
                            "chips" => ("PinDatacenter", "chips"),
                            "rating" => ("PinRating", "score*100.0/nullif(\"scoreMax\",0)"),
                            _ => ("Pin", "price"),
                        };
                        if k == "cost" {
                            format!("p.price {op} {a}::float8")
                        } else {
                            format!(
                                r#"EXISTS(SELECT 1 FROM "{table}" f WHERE f."pinId"=p.id AND f.{col} {op} {a}::float8)"#
                            )
                        }
                    }
                    _ => {
                        self.text.push(term.to_string());
                        let a = self.bind(term.to_lowercase());
                        format!(
                            "(hit.id IS NOT NULL OR strpos(lower(p.title::text),{a})>0 OR strpos(lower(p.description::text),{a})>0 OR strpos(lower(p.address::text),{a})>0 OR strpos(lower(c.name::text),{a})>0)"
                        )
                    }
                };
                if matches!(
                    k,
                    "company"
                        | "rubric"
                        | "person"
                        | "user"
                        | "ticker"
                        | "pin"
                        | "site"
                        | "confidence"
                        | "place"
                ) || matches!(k, "date" | "posted" | "updated") && comparison(v).0.is_empty()
                {
                    fields.entry(key).or_default().push(val);
                } else {
                    and.push(val)
                }
            }
            and.extend(
                fields
                    .into_values()
                    .map(|v| format!("({})", v.join(" OR "))),
            );
            if !and.is_empty() {
                or.push(format!("({})", and.join(" AND ")))
            }
        }
        Ok(if or.is_empty() {
            "TRUE".into()
        } else {
            format!("({})", or.join(" OR "))
        })
    }
}
fn q(params: &Params) -> &str {
    params
        .get("q")
        .map(String::as_str)
        .unwrap_or_default()
        .trim()
}

// The existing FAISS service embeds only free text. It never receives
// account, location or watch filters, which stay in PostgreSQL.
fn parse_hits(body: &Value) -> Vec<(i32, f64)> {
    let mut seen = std::collections::HashSet::new();
    items(body, "res")
        .iter()
        .take(500)
        .filter_map(|row| {
            let id = i32::try_from(row["index"].as_i64()?).ok()?;
            let score = row["match"].as_f64()?;
            (id > 0 && score.is_finite() && seen.insert(id)).then_some((id, score))
        })
        .collect()
}
async fn semantic(text: &str) -> Vec<(i32, f64)> {
    use std::{sync::LazyLock, time::Duration};
    static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()
    });
    let Ok(base) = std::env::var("FAISS_URL") else {
        return vec![];
    };
    let Some(client) = CLIENT.as_ref() else {
        return vec![];
    };
    if text.is_empty() || base.is_empty() {
        return vec![];
    }
    let limit = std::env::var("FAISS_MAX_HITS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, 500)
        .to_string();
    let response = client
        .get(format!("{}/faiss/search", base.trim_end_matches('/')))
        .query(&[("q", text), ("model", "both"), ("k", limit.as_str())])
        .send()
        .await;
    if let Ok(res) = response
        && res.status().is_success()
        && let Ok(body) = res.json::<Value>().await
    {
        return parse_hits(&body);
    }
    vec![]
}

type PageLinks = Vec<(&'static str, String)>;

struct Matches {
    ids: Vec<(i32, f64)>,
    ranked: bool,
    date_links: Option<PageLinks>,
}

// HTML date searches open around now. API clients, other listings, and
// bookmarks that explicitly name an offset retain their existing ordering.
enum Window {
    Offset(i64),
    Search,
}

struct DateCursor {
    start: DateTime<Utc>,
    id: i32,
    earlier: Option<bool>,
}

impl DateCursor {
    fn read(p: &Params) -> Result<Self> {
        let Some(from) = p.get("from_date_time") else {
            return Ok(Self {
                start: Utc::now().trunc_subsecs(6),
                id: 0,
                earlier: None,
            });
        };
        let before = from.strip_prefix('-');
        Ok(Self {
            start: before.unwrap_or(from).parse().map_err(|_| BAD)?,
            id: p
                .get("last_pin_id")
                .and_then(|s| s.parse().ok())
                .filter(|&id| id > 0)
                .ok_or(BAD)?,
            earlier: Some(before.is_some()),
        })
    }

    // Each half can use the (start, id) index, including when many pins
    // share an instant. A single statement gives both halves one snapshot.
    fn sql(&self, select: &str, filter: &mut Filter, limit: i64) -> String {
        let key = format!("({}, {})", filter.bind(self.start), filter.bind(self.id));
        let take = filter.bind(limit);
        let half = |op: &str, order: &str| {
            format!(
                r#"({select} AND (p."utcStartDateTime", p.id) {op} {key}
               ORDER BY p."utcStartDateTime" {order}, p.id {order} LIMIT {take})"#
            )
        };
        let rows = match self.earlier {
            Some(true) => half("<", "DESC"),
            Some(false) => half(">", "ASC"),
            None => format!("{} UNION ALL {}", half("<", "DESC"), half(">", "ASC")),
        };
        format!("SELECT * FROM ({rows}) AS dates ORDER BY stamp,id")
    }

    // The extra row at either end is only a probe. Keep a way back for a
    // reader who navigated via the ordinary HTML pagination links.
    fn slice(
        &self,
        p: &Params,
        keys: &[(DateTime<Utc>, i32)],
        size: usize,
    ) -> (std::ops::Range<usize>, PageLinks) {
        let split = keys.partition_point(|key| *key < (self.start, self.id));
        let range = split.saturating_sub(size)..(split + size).min(keys.len());
        let mut links = Vec::new();
        let page = &keys[range.clone()];
        for (earlier, key, more) in [
            (true, page.first(), range.start > 0),
            (false, page.last(), range.end < keys.len()),
        ] {
            if let Some((start, id)) = key
                && (more || self.earlier == Some(!earlier))
            {
                let mut params = p.clone();
                let sign = if earlier { "-" } else { "" };
                params.insert(
                    "from_date_time".into(),
                    format!("{sign}{}", start.to_rfc3339()),
                );
                params.insert("last_pin_id".into(), id.to_string());
                links.push((if earlier { "previous" } else { "next" }, query(&params)));
            }
        }
        (range, links)
    }
}

fn ranked_view(params: &Params, filter: &Filter) -> bool {
    !q(params).is_empty()
        && match params.get("sort").map(String::as_str) {
            Some("date") => false,
            Some("relevance") => true,
            _ => !filter.text.is_empty(),
        }
}

// Search links use past/future. The public API also accepts start_past and
// start_future. Dates are relative to one instant, fixed across pagination.
fn event_span<'a>(p: &'a Params, side: &str) -> &'a str {
    p.get(side)
        .or_else(|| p.get(&format!("start_{side}")))
        .map(String::as_str)
        .filter(|s| !matches!(*s, "all" | ""))
        .unwrap_or_default()
}

pub(super) fn event_bound(
    span: &str,
    now: DateTime<Utc>,
    future: bool,
) -> Result<Option<DateTime<Utc>>> {
    if span.is_empty() {
        return Ok(None);
    }
    if span == "0d" {
        return Ok(Some(now));
    }
    let p = Params::from([("created_within".into(), span.to_owned())]);
    let past = timeline::cutoff(&p, now)?.ok_or(BAD)?;
    if !future {
        return Ok(Some(past));
    }
    let months = span
        .strip_suffix("mo")
        .and_then(|s| s.parse::<u32>().ok())
        .or_else(|| span.strip_suffix('y')?.parse::<u32>().ok()?.checked_mul(12));
    let end = match months {
        Some(n) => now.checked_add_months(Months::new(n)),
        None => now.checked_add_signed(now - past),
    };
    Ok(Some(end.ok_or(BAD)?))
}

async fn matches(
    app: &App,
    params: &Params,
    viewer: i32,
    tz: Tz,
    limit: i64,
    window: Window,
    extra: &str,
) -> Result<Matches> {
    let mut filter = Filter::default();
    let mut clause = filter.predicate(q(params), tz)?;
    let ranked = ranked_view(params, &filter);
    if ranked {
        let now = params
            .get("span_at")
            .and_then(|s| s.parse::<DateTime<Utc>>().ok())
            .unwrap_or_else(Utc::now);
        for (side, operator) in [("past", ">="), ("future", "<=")] {
            if let Some(bound) = event_bound(event_span(params, side), now, side == "future")? {
                let a = filter.bind(bound);
                clause += &format!(r#" AND p."utcStartDateTime"{operator}{a}"#);
            }
        }
    }
    if viewer > 0 {
        let a = filter.bind(viewer);
        clause += &format!(
            r#" AND NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (({a},p."userId"),(p."userId",{a})))
            AND NOT EXISTS(SELECT FROM "PinNotInterested" ni WHERE ni."userId"={a} AND ni."pinId"=p.id)
            AND NOT EXISTS(SELECT 1 FROM "CompanyBlock" cb WHERE cb."userId"={a} AND cb."companyId"=p."companyId")"#
        );
    }
    if params.get("f").is_some_and(|s| s == "watch") {
        if viewer == 0 {
            return Ok(Matches {
                ids: vec![],
                ranked,
                date_links: None,
            });
        }
        let a = filter.bind(viewer);
        clause += &format!(
            r#" AND (EXISTS(SELECT 1 FROM "Favorite" f WHERE f."pinId"=p.id AND f."userId"={a} AND f."utcDeletedDateTime" IS NULL)
            OR (EXISTS(SELECT 1 FROM "CompanyFollow" cf WHERE cf."companyId"=p."companyId" AND cf."userId"={a} AND cf."utcDeletedDateTime" IS NULL)
            AND EXISTS(SELECT 1 FROM "PinTagView" pt WHERE pt."pinId"=p.id AND (pt.name='Predicted'::citext OR (p."dateConfidence"='estimated' AND pt.name='Prediction Market'::citext)))))"#
        );
    }
    if params
        .get("predicted")
        .is_some_and(|s| matches!(s.as_str(), "0" | "false"))
    {
        clause += r#" AND NOT EXISTS(SELECT 1 FROM "PinTagView" pt WHERE pt."pinId"=p.id AND (pt.name='Predicted'::citext OR (p."dateConfidence"='estimated' AND pt.name='Prediction Market'::citext)))"#;
    }
    if let Some(since) = timeline::cutoff(params, Utc::now())? {
        let a = filter.bind(since);
        clause += &format!(
            r#" AND (p."utcCreatedDateTime">={a} OR EXISTS(SELECT 1 FROM "PinUpdate" u WHERE u."pinId"=p.id AND u."utcCreatedDateTime">={a}))"#
        );
    }
    let text = filter.text.join(" ");
    let hits = semantic(&text).await;
    let (hit_ids, scores): (Vec<_>, Vec<_>) = hits.into_iter().unzip();
    let (join, score) = if text.is_empty() {
        (String::new(), "1::float8".to_owned())
    } else {
        let join = format!(
            "LEFT JOIN unnest({}::integer[],{}::float8[]) hit(id,score) ON hit.id=p.id",
            filter.bind(hit_ids),
            filter.bind(scores)
        );
        let a = filter.bind(text.to_lowercase());
        let score = format!(
            "COALESCE(hit.score,0::float8) + CASE WHEN strpos(lower(p.title::text),{a})>0 THEN 1.0 ELSE 0.0 END"
        );
        (join, score)
    };
    let select = format!(
        r#"SELECT p.id,({score})::float8 AS score,p."utcStartDateTime" AS stamp
           FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" {join}
           WHERE p."utcDeletedDateTime" IS NULL AND ({clause}) AND ({extra})"#
    );
    let cursor = if matches!(window, Window::Search) && !ranked {
        Some(DateCursor::read(params)?)
    } else {
        None
    };
    let sql = if let Some(cursor) = &cursor {
        cursor.sql(&select, &mut filter, limit)
    } else {
        let offset = match window {
            Window::Offset(n) => n,
            Window::Search => 0,
        };
        // A far-future event can be an old post. Break relevance ties by
        // publication time before paging, and stabilize equal timestamps by ID.
        let order = if ranked {
            r#"score DESC, p."utcCreatedDateTime" DESC, p.id DESC"#
        } else {
            r#"p."utcStartDateTime" DESC, p.id DESC"#
        };
        format!(
            "{select} ORDER BY {order} LIMIT {} OFFSET {}",
            filter.bind(limit),
            filter.bind(offset)
        )
    };
    let args = filter
        .params
        .iter()
        .map(|p| p.as_ref() as &(dyn ToSql + Sync))
        .collect::<Vec<_>>();
    let client = app.db().await?;
    let rows = client.query(&sql, &args).await.map_err(db_error)?;
    let (range, date_links) = if let Some(cursor) = cursor {
        let keys = rows
            .iter()
            .map(|r| (r.get(2), r.get(0)))
            .collect::<Vec<_>>();
        let (range, links) = cursor.slice(params, &keys, limit as usize - 1);
        (range, Some(links))
    } else {
        (0..rows.len(), None)
    };
    let ids = rows[range].iter().map(|r| (r.get(0), r.get(1))).collect();
    Ok(Matches {
        ids,
        ranked,
        date_links,
    })
}
/// The upper watermark is taken before matching. The worker advances it only
/// after it has successfully obtained the matching IDs.
pub(crate) async fn alert_ids(
    app: &App,
    query: &str,
    viewer: i32,
    since: chrono::DateTime<chrono::Utc>,
    until: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<i32>> {
    let mut local = false;
    let text = query
        .split_whitespace()
        .filter(|word| {
            if matches!(
                word.to_ascii_lowercase().as_str(),
                "within:local" | "within:me"
            ) {
                local = true;
                false
            } else {
                true
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params = Params::from([("q".into(), text), ("sort".into(), "date".into())]);
    // Only integer timestamps and the database viewer ID are interpolated. The
    // complete user query is bound via Filter, as it is for interactive search.
    let mut extra = format!(
        r#"p."utcCreatedDateTime">to_timestamp({}::float8/1000000) AND p."utcCreatedDateTime"<=to_timestamp({}::float8/1000000)"#,
        since.timestamp_micros(),
        until.timestamp_micros()
    );
    if local {
        extra += &format!(
            r#" AND EXISTS(SELECT FROM "User" loc WHERE loc.id={viewer} AND loc."utcDeletedDateTime" IS NULL
        AND loc."locationLongitude" IS NOT NULL AND loc."locationLatitude" IS NOT NULL
        AND ST_DWithin(p.location,ST_SetSRID(ST_MakePoint(loc."locationLongitude"::float8,loc."locationLatitude"::float8),4326)::geography,160934.4))"#
        );
    }
    Ok(matches(
        app,
        &params,
        viewer,
        chrono_tz::UTC,
        100,
        Window::Offset(0),
        &extra,
    )
    .await?
    .ids
    .into_iter()
    .map(|(id, _)| id)
    .collect())
}
pub async fn search_ids(app: &App, query: &str) -> Result<Vec<i32>> {
    filtered_ids(app, query, 0, false, chrono_tz::UTC).await
}
pub async fn filtered_ids(
    app: &App,
    q: &str,
    viewer: i32,
    only_watched: bool,
    tz: Tz,
) -> Result<Vec<i32>> {
    let mut params = Params::from([("q".into(), q.to_owned()), ("sort".into(), "date".into())]);
    if only_watched {
        params.insert("f".into(), "watch".into());
    }
    Ok(
        matches(app, &params, viewer, tz, 50000, Window::Offset(0), "TRUE")
            .await?
            .ids
            .into_iter()
            .map(|(id, _)| id)
            .collect(),
    )
}
pub(crate) async fn cards(
    app: &App,
    ids: &[i32],
    viewer: i32,
    lang: Option<&str>,
) -> Result<Vec<Value>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let db = app.db().await?;
    let sql = format!(
        r#"SELECT row_to_json(r) FROM (WITH "picked" ("id") AS MATERIALIZED (SELECT unnest($2::integer[])), {}) r"#,
        include_str!("../../sql/cards.sql").replace("{order}", "ASC")
    );
    let stmt = db.prepare_cached(&sql).await.map_err(db_error)?;
    let mut pins = timeline::fold(db.query(&stmt, &[&viewer, &ids]).await.map_err(db_error)?);
    let order: HashMap<i32, usize> = ids.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    pins.sort_by_key(|p| order.get(&(id(p) as i32)).copied().unwrap_or(usize::MAX));
    timeline::translate(&db, &mut pins, ids, locale::current().or(lang)).await?;
    Ok(pins)
}

struct SearchPage {
    pins: Vec<Value>,
    links: PageLinks,
    ranked: bool,
}

async fn results(
    app: &App,
    p: &Params,
    tz: Tz,
    viewer: i32,
    extra: &str,
    limit: i64,
    search: bool,
) -> Result<SearchPage> {
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    if !(0..=1_000_000).contains(&offset) {
        return Err(BAD);
    }
    let window = if search && !p.contains_key("offset") {
        Window::Search
    } else {
        Window::Offset(offset)
    };
    let Matches {
        mut ids,
        ranked,
        date_links,
    } = matches(app, p, viewer, tz, limit + 1, window, extra).await?;
    let links = if let Some(links) = date_links {
        links
    } else {
        let mut links = Vec::new();
        for (rel, next) in [("previous", offset - limit), ("next", offset + limit)] {
            if !(0..=1_000_000).contains(&next) || next > offset && ids.len() <= limit as usize {
                continue;
            }
            let mut params = p.clone();
            params.insert("offset".into(), next.to_string());
            let relation = if search && !ranked {
                // A legacy offset counts from the newest pin.
                if rel == "next" { "previous" } else { "next" }
            } else {
                rel
            };
            links.push((relation, query(&params)));
        }
        ids.truncate(limit as usize);
        if search && !ranked {
            ids.reverse();
        }
        links
    };
    let (selected, scores): (Vec<i32>, Vec<f64>) = ids.into_iter().unzip();
    let mut pins = cards(app, &selected, viewer, p.get("lang").map(String::as_str)).await?;
    let by_id = selected.into_iter().zip(scores).collect::<HashMap<_, _>>();
    for pin in &mut pins {
        if let Some(score) = by_id.get(&(id(pin) as i32)) {
            pin["searchScore"] = json!(score);
        }
    }
    Ok(SearchPage {
        pins,
        links,
        ranked,
    })
}
pub(super) async fn api(
    State(app): State<App>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let tz = params
        .get("tz")
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| zone(&headers));
    let SearchPage { pins, links, .. } = results(
        &app,
        &params,
        tz,
        viewer,
        "TRUE",
        if params.contains_key("sort") {
            25
        } else {
            1000
        },
        false,
    )
    .await?;
    let value = links
        .iter()
        .map(|(rel, s)| format!(r#"<{}{}?{}>; rel="{}""#, app.origin, uri.path(), s, rel))
        .collect::<Vec<_>>()
        .join(", ");
    let mut res = Json(json!({"queryCount":pins.len(),"pins":pins})).into_response();
    if !value.is_empty() {
        res.headers_mut()
            .insert(header::LINK, value.parse().map_err(|_| BAD)?);
    }
    Ok(res)
}
// Bookmarked links from the original site call this filter "posted".
pub(super) fn posted_span(p: &mut Params) {
    if let Some(span) = p.remove("posted") {
        p.entry("created_within".into())
            .or_insert_with(|| if span == "all" { String::new() } else { span });
    }
}
pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(mut p): Query<Params>,
) -> Result<Html<String>> {
    posted_span(&mut p);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let title = if q(&p).is_empty() {
        "Search pins".to_owned()
    } else {
        format!("Pins matching “{}”", q(&p))
    };
    listing(&app, &p, zone(&headers), viewer, &title, "/search", "TRUE").await
}

mod context;
use context::search_context;

// Search pages share the timeline's filters, drawer and date rail. The
// relevance view instead packs cards in their original result order.
pub(super) fn event_controls(p: &Params, ranked: bool) -> String {
    let mut html = String::new();
    if ranked {
        html.push_str(r#"<fieldset data-event-span><legend>Time span</legend>"#);
    }
    for (side, label) in [("past", "Past"), ("future", "Future")] {
        let current = event_span(p, side);
        if !ranked {
            if !current.is_empty() {
                let _ = write!(
                    html,
                    r#"<input type="hidden" name="{side}" value="{}">"#,
                    esc(current)
                );
            }
            continue;
        }
        let _ = write!(html, r#"<label>{label}<select name="{side}">"#);
        let mut found = false;
        for (value, text) in [
            ("0d", "Now"),
            ("1d", "1 day"),
            ("1w", "1 week"),
            ("1mo", "1 month"),
            ("3mo", "3 months"),
            ("6mo", "6 months"),
            ("1y", "1 year"),
            ("2y", "2 years"),
            ("3y", "3 years"),
            ("4y", "4 years"),
            ("5y", "5 years"),
            ("", "All"),
        ] {
            let selected = if value == current {
                found = true;
                " selected"
            } else {
                ""
            };
            let _ = write!(html, r#"<option value="{value}"{selected}>{text}</option>"#);
        }
        if !found {
            let _ = write!(
                html,
                r#"<option value="{0}" selected>{0}</option>"#,
                esc(current)
            );
        }
        html.push_str("</select></label>");
    }
    if ranked {
        html.push_str("</fieldset>");
    }
    html
}

fn search_controls(p: &Params, ranked: bool, context: &str) -> String {
    let term = component(q(p));
    let watch = p.get("f").is_some_and(|v| v == "watch");
    let watched = if watch { "&amp;f=watch" } else { "" };
    let mut scope = format!("q={term}{watched}");
    for key in [
        "created_within",
        "created_since",
        "predicted",
        "lang",
        "past",
        "future",
        "start_past",
        "start_future",
    ] {
        if let Some(value) = p.get(key).filter(|s| !s.is_empty()) {
            let _ = write!(scope, "&amp;{key}={}", component(value));
        }
    }
    let sort = if ranked { "relevance" } else { "date" };
    let mut toggle = String::new();
    if !q(p).is_empty() {
        toggle.push_str(r#"<nav class="search-sort" aria-label="Sort"><span>Sort</span>"#);
        for (value, name, path) in [
            (
                "relevance",
                "Relevance",
                "M12 3.5 13.9 9 19.5 11l-5.6 2L12 18.5 10.1 13 4.5 11l5.6-2zM19 3v4m-2-2h4",
            ),
            (
                "date",
                "Date",
                "M6 4v16M10 7h9M10 12h6M10 17h8M4.5 7h3M4.5 12h3M4.5 17h3",
            ),
        ] {
            let selected = if sort == value {
                r#" aria-current="page""#
            } else {
                ""
            };
            let _ = write!(
                toggle,
                r#"<a href="/search?{scope}&amp;sort={value}"{selected}>{name}<svg viewBox="0 0 24 24" aria-hidden="true" class="nav-icon"><path d="{path}"/></svg></a>"#
            );
        }
        toggle.push_str("</nav>");
    }
    let span = p.get("created_within").map(String::as_str).unwrap_or("");
    let watched_field = if watch {
        r#"<input type="hidden" name="f" value="watch">"#
    } else {
        ""
    };
    let hide_predicted = p
        .get("predicted")
        .is_some_and(|v| matches!(v.as_str(), "0" | "false"));
    let disabled = if hide_predicted { "" } else { " disabled" };
    let status = if span.is_empty() {
        locale::label(locale::current().unwrap_or("en"), "All")
    } else {
        span
    };
    let windows = event_controls(p, ranked);
    let by_date =
        ranked && (!event_span(p, "past").is_empty() || !event_span(p, "future").is_empty());
    let form = format!(
        r#"<form action="/search" data-search-filters>
<input type="hidden" name="q" value="{}">
<input type="hidden" name="sort" value="{sort}">
<label class="panel-range">Refreshed within <select name="created_within">{}</select></label>
{windows}{watched_field}<input type="hidden" name="predicted" value="0"{disabled}>
<noscript><button>Apply</button></noscript></form>"#,
        esc(q(p)),
        refresh_options(span)
    );
    let filters = browse::timeline_panels(
        &esc(status),
        &form,
        watch || !span.is_empty() || hide_predicted || by_date,
    );
    format!(r#"<aside class="timeline-side search-side">{toggle}{filters}{context}</aside>"#)
}

fn search_body(p: &Params, tz: Tz, title: &str, page: SearchPage, context: &str) -> String {
    let mut body = format!(
        r#"<div class="layout search-layout"><h1 class="sr">{}</h1>{}"#,
        esc(title),
        search_controls(p, page.ranked, context)
    );
    if q(p).starts_with("date:") {
        body.push_str(r#"<a href="/" data-back-to-timeline hidden>Back to the timeline</a>"#);
    }
    body.push_str(&search_results(p, tz, page));
    body.push_str("</div>");
    body
}

// Return only the grid or timeline and its two ordinary navigation links
// on incremental requests. Their hrefs always open a complete document.
fn search_results(p: &Params, tz: Tz, page: SearchPage) -> String {
    let SearchPage {
        mut pins,
        links,
        ranked,
    } = page;
    let mut body = String::new();
    let pager = |body: &mut String, rel: &str| {
        if let Some((_, s)) = links.iter().find(|(edge, _)| *edge == rel) {
            let label = match (ranked, rel) {
                (false, "next") => "Later pins →",
                (false, _) => "← Earlier pins",
                (true, "next") => "Next →",
                (true, _) => "← Previous",
            };
            body.push_str(r#"<nav class="search-paging">"#);
            body.push_str(&paging(rel, &format!("/search?{s}"), label));
            body.push_str("</nav>");
        }
    };
    pager(&mut body, "previous");
    if pins.is_empty() {
        body.push_str(
            r#"<div class="search-empty"><strong role="status">No matching pins.</strong>"#,
        );
        let filtered = [
            "created_within",
            "created_since",
            "past",
            "future",
            "start_past",
            "start_future",
            "predicted",
            "f",
        ]
        .iter()
        .any(|key| p.get(*key).is_some_and(|v| !v.is_empty()));
        if filtered && !q(p).is_empty() {
            let _ = write!(
                body,
                r#"<p>Try the same search without filters.</p><a href="/search?q={}">Clear filters</a>"#,
                component(q(p))
            );
        } else if q(p).is_empty() {
            body.push_str(r#"<a href="/">Back to the timeline</a>"#);
        } else {
            body.push_str(r#"<p>Check the spelling or try fewer keywords.</p><a href="/search-guide">Search guide</a>"#);
        }
        body.push_str("</div>");
    } else if ranked {
        body.push_str(r#"<div class="results-grid" data-search-results="relevance">"#);
        for pin in &pins {
            body.push_str(&card(pin, tz, false));
        }
        body.push_str("</div>");
    } else {
        for pin in &mut pins {
            if let Some(fields) = pin.as_object_mut() {
                fields.remove("searchScore");
            }
        }
        let today = Utc::now().with_timezone(&tz).date_naive();
        let crosses_today = !q(p).contains("date:")
            && pins
                .iter()
                .any(|pin| day(pin, tz).is_some_and(|d| d < today))
            && pins
                .iter()
                .any(|pin| day(pin, tz).is_some_and(|d| d > today));
        let _ = write!(
            body,
            r#"<div id="timeline" data-whole data-search-results="date">{}</div>"#,
            groups(&pins, &[], tz, crosses_today)
        );
    }
    pager(&mut body, "next");
    body
}

fn search_scope(p: &Params, tz: Tz, now: DateTime<Utc>) -> Result<Params> {
    let mut scope = p.clone();
    scope.remove("fragment");
    if !event_span(p, "past").is_empty() || !event_span(p, "future").is_empty() {
        scope
            .entry("span_at".into())
            .or_insert_with(|| now.to_rfc3339());
    }
    scope.insert("tz".into(), tz.name().into());
    // Retain the relative label on the form, and use a fixed cutoff for
    // every subsequent fetch so results do not drift between pages.
    if let Some(since) = timeline::cutoff(&scope, now)? {
        scope.insert("created_since".into(), since.to_rfc3339());
    }
    Ok(scope)
}

pub(super) async fn listing(
    app: &App,
    p: &Params,
    tz: Tz,
    viewer: i32,
    title: &str,
    path: &str,
    extra: &str,
) -> Result<Html<String>> {
    if path == "/search" {
        let tz = p.get("tz").and_then(|s| s.parse().ok()).unwrap_or(tz);
        let scope = search_scope(p, tz, Utc::now())?;
        let pending = results(app, &scope, tz, viewer, extra, 25, true);
        if p.get("fragment").is_some_and(|s| s == "results") {
            return Ok(locale::render(search_results(&scope, tz, pending.await?)));
        }
        let (page, context) = tokio::join!(pending, search_context(app, q(p), viewer));
        return Ok(doc(
            title,
            q(p),
            &search_body(p, tz, title, page?, &context),
        ));
    }
    let page = results(app, p, tz, viewer, extra, 25, false).await?;
    let SearchPage { pins, links, .. } = page;
    let mut body = format!(
        r#"<div class="results"><div class="topic-heading"><h1>{}</h1>{}</div>"#,
        esc(title),
        calendar::menu(&app.origin, path)
    );
    if pins.is_empty() {
        body.push_str("<p>No matching pins.</p>");
    }
    body.push_str(r#"<div class="results-grid">"#);
    for p in &pins {
        body.push_str(&card(p, tz, false));
    }
    body.push_str("</div><nav>");
    for (rel, s) in links {
        body.push_str(&paging(
            rel,
            &format!("{path}?{s}"),
            if rel == "next" {
                "Next →"
            } else {
                "← Previous"
            },
        ));
    }
    body.push_str("</nav></div>");
    Ok(doc(title, q(p), &body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use context::{Subject, subject_card, subjects};
    #[test]
    fn profiles_require_one_unambiguous_search_subject() {
        assert_eq!(
            subjects(r#"user:@Ada company:"New Company" tag:Cars"#),
            vec![
                (Subject::User, "Ada".into()),
                (Subject::Company, "New Company".into())
            ]
        );
        assert_eq!(
            subjects("@Sam $ABC"),
            vec![
                (Subject::User, "Sam".into()),
                (Subject::Ticker, "ABC".into())
            ]
        );
        assert_eq!(
            subjects("ticker:abc"),
            vec![(Subject::Ticker, "abc".into())]
        );
        for mixed in [
            "@one OR @two",
            "company:A company:B",
            "company:A $A",
            "plain text",
            "$500",
        ] {
            assert!(subjects(mixed).is_empty(), "{mixed}");
        }
    }

    #[test]
    fn search_account_profile_limits_public_data_and_self_actions() {
        let user = json!({"id":42,"name":"@Sam","description":"<script>example</script>","email":"private@example.com","followers":1,"following":5});
        let guest = subject_card(&user, Subject::User, 0);
        assert!(guest.contains("1 follower · 5 following") && guest.contains("data-login"));
        assert!(
            !guest.contains("private@example.com")
                && !guest.contains("<script>")
                && !guest.contains("data-relation")
        );
        let other = subject_card(&user, Subject::User, 55);
        assert!(
            other.contains("/messages?with=42")
                && other.contains("/api/users/42/follow")
                && other.contains("/api/users/42/block")
        );
        let own = subject_card(&user, Subject::User, 42);
        assert!(!own.contains("data-relation") && !own.contains("/messages"));
    }

    #[test]
    fn company_context_is_usable_even_without_matching_pins() {
        let company = json!({"id":9,"name":"Example Works","ticker":"EXW","parent":"Example & Co","logo":"javascript:bad","wiki":"https://wikipedia.org.example.invalid/","followers":3,"followed":true});
        let html = subject_card(&company, Subject::Company, 42);
        assert!(html.contains("/company/example-works") && html.contains("ticker%3AEXW"));
        assert!(
            html.contains("/api/companies/9/follow") && html.contains(r#"data-method="DELETE""#)
        );
        assert!(!html.contains("javascript:") && !html.contains("example.invalid"));
        let p = Params::from([("q".into(), "company:\"Example Works\"".into())]);
        let page = SearchPage {
            pins: vec![],
            links: vec![],
            ranked: false,
        };
        let empty = search_body(&p, chrono_tz::UTC, "Matches", page, &html);
        assert!(empty.contains(&html) && empty.contains("No matching pins."));
    }

    #[test]
    fn search_chooses_the_grid_for_text_and_the_rail_for_filters() {
        for (query, sort, ranked) in [
            ("", "relevance", false),
            ("company:\"Electronic Arts\"", "", false),
            ("date:2027-01-03", "", false),
            ("tag:Space", "relevance", true),
            ("tag:Space launch", "", true),
            ("launch", "date", false),
        ] {
            let p = Params::from([("q".into(), query.into()), ("sort".into(), sort.into())]);
            let mut filter = Filter::default();
            filter.predicate(query, chrono_tz::UTC).unwrap();
            assert_eq!(ranked_view(&p, &filter), ranked, "{query} {sort}");
        }
    }

    #[test]
    fn ranked_event_filters_keep_the_reference_time_and_sort_scope() {
        let now = "2028-01-31T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let p = Params::from([
            ("q".into(), "solar".into()),
            ("past".into(), "1d".into()),
            ("future".into(), "1mo".into()),
        ]);
        let scope = search_scope(&p, chrono_tz::UTC, now).unwrap();
        let later = search_scope(&scope, chrono_tz::UTC, now + Duration::hours(2)).unwrap();
        assert_eq!(scope["span_at"], later["span_at"]);
        assert_eq!(
            event_bound(event_span(&p, "past"), now, false).unwrap(),
            Some(now - Duration::days(1))
        );
        assert_eq!(
            event_bound("1mo", now, true)
                .unwrap()
                .unwrap()
                .date_naive()
                .to_string(),
            "2028-02-29"
        );
        assert_eq!(event_bound("0d", now, false).unwrap(), Some(now));
        assert!(event_bound("9cats", now, true).is_err());
        let page = search_controls(&p, true, "");
        assert!(page.contains("data-event-span"));
        assert!(page.contains("past=1d&amp;future=1mo&amp;sort=date"));
        let date = search_controls(&p, false, "");
        assert!(!date.contains("data-event-span"));
        assert!(date.contains(r#"name="past" value="1d""#));
    }

    #[test]
    fn search_filters_preserve_scope_without_reusing_the_page_offset() {
        let p = Params::from([
            ("q".into(), "pin:994001".into()),
            ("offset".into(), "25".into()),
            ("created_within".into(), "1mo".into()),
            ("f".into(), "watch".into()),
        ]);
        let html = search_controls(&p, false, "");
        assert!(html.contains(r#"type="hidden" name="f" value="watch""#));
        assert!(!html.contains("panel-options") && !html.contains("Hide predictions"));
        assert!(html.contains(r#"value="1mo" selected"#));
        assert!(html.contains(r#"created_within=1mo&amp;sort=date" aria-current="page""#));
        assert!(!html.contains("offset="));
        let evil = Params::from([("q".into(), "\"><script>alert(1)</script>".into())]);
        assert!(!search_controls(&evil, true, "").contains("<script>"));
    }

    #[test]
    fn date_cursor_keeps_shared_instants_ordered_and_trims_only_probes() {
        let start = "2040-06-01T00:00:00.123456Z"
            .parse::<DateTime<Utc>>()
            .unwrap();
        let cursor = DateCursor {
            start,
            id: 0,
            earlier: None,
        };
        let past = start - Duration::days(1);
        let keys = [
            (past, 1),
            (past, 2),
            (past, 3),
            (start, 4),
            (start, 5),
            (start, 6),
        ];
        let query = Params::from([
            ("q".into(), "company:\"A & B\"".into()),
            ("f".into(), "watch".into()),
        ]);
        let (range, links) = cursor.slice(&query, &keys, 2);
        assert_eq!(range, 1..5);
        assert_eq!(links.len(), 2);
        for (i, (rel, edge)) in links.iter().enumerate() {
            let p: Params = form_urlencoded::parse(edge.as_bytes())
                .into_owned()
                .collect();
            let next = DateCursor::read(&p).unwrap();
            assert_eq!(q(&p), q(&query));
            assert_eq!(p["f"], "watch");
            assert_eq!(*rel, if i == 0 { "previous" } else { "next" });
            assert_eq!(next.earlier, Some(i == 0));
            assert_eq!((next.start, next.id), keys[if i == 0 { 1 } else { 4 }]);
            let remaining = if i == 0 { &keys[..1] } else { &keys[5..] };
            let (end, back) = next.slice(&p, remaining, 2);
            assert_eq!(end, 0..1);
            assert_eq!(back.len(), 1);
            assert_ne!(*rel, back[0].0);
        }
        assert!(cursor.slice(&query, &keys[1..5], 2).1.is_empty());
        assert!(cursor.slice(&query, &[], 2).1.is_empty());
    }

    #[test]
    fn search_pages_lock_filter_time_and_keep_fragment_flag_out_of_links() {
        let now = "2027-01-03T07:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let mut p = Params::from([
            ("q".into(), "tag:Space".into()),
            ("created_within".into(), "1d".into()),
            ("predicted".into(), "0".into()),
            ("lang".into(), "fr".into()),
            ("fragment".into(), "results".into()),
        ]);
        let tz = chrono_tz::Europe::Paris;
        let scope = search_scope(&p, tz, now).unwrap();
        assert_eq!(scope["tz"], "Europe/Paris");
        assert_eq!(scope["created_since"], "2027-01-02T07:00:00+00:00");
        assert_eq!(scope["created_within"], "1d");
        assert_eq!(scope["lang"], "fr");
        assert_eq!(scope["predicted"], "0");
        assert!(!scope.contains_key("fragment"));
        assert_eq!(
            search_scope(&scope, tz, now + Duration::days(1)).unwrap(),
            scope
        );
        p.insert("from_date_time".into(), now.to_rfc3339());
        assert!(DateCursor::read(&p).is_err());
        p.insert("last_pin_id".into(), "0".into());
        assert!(DateCursor::read(&p).is_err());
        p.insert("last_pin_id".into(), "12".into());
        p.insert("from_date_time".into(), "invalid".into());
        assert!(DateCursor::read(&p).is_err());
    }

    #[test]
    fn empty_search_offers_recovery_without_losing_the_query() {
        let empty = |p: &Params| {
            search_results(
                p,
                chrono_tz::UTC,
                SearchPage {
                    pins: vec![],
                    links: vec![],
                    ranked: true,
                },
            )
        };
        let mut p = Params::new();
        assert!(empty(&p).contains(r#"href="/""#));
        p.insert("q".into(), "New & notables".into());
        assert!(empty(&p).contains(r#"href="/search-guide""#));
        p.insert("f".into(), "watch".into());
        assert!(empty(&p).contains(r#"href="/search?q=New%20%26%20notables""#));
    }

    #[test]
    fn search_fragments_keep_real_pagers_at_the_matching_edges() {
        for ranked in [false, true] {
            let page = SearchPage {
                pins: vec![
                    json!({"id":12,"title":"First","utcStartDateTime":"2027-01-03T14:00:00Z","searchScore":0.82}),
                    json!({"id":13,"title":"Second","utcStartDateTime":"2027-01-03T14:00:00Z","searchScore":0.63}),
                ],
                links: vec![
                    ("previous", "q=space&offset=0".into()),
                    ("next", "q=space&offset=50".into()),
                ],
                ranked,
            };
            let html = search_results(&Params::new(), chrono_tz::UTC, page);
            assert!(!html.contains("timeline-controls"));
            assert!(!html.contains("fragment="));
            assert_eq!(html.contains("card-score"), ranked);
            let dom = scraper::Html::parse_fragment(&html);
            let first = html.find(r#"data-pin-id="12""#).unwrap();
            let second = html.find(r#"data-pin-id="13""#).unwrap();
            assert!(html.find("q=space&amp;offset=0").unwrap() < first);
            assert!(first < second);
            assert!(second < html.find("q=space&amp;offset=50").unwrap());
            let selector = scraper::Selector::parse(
                ".search-paging + [data-search-results] + .search-paging a[rel=next]",
            )
            .unwrap();
            assert!(dom.select(&selector).next().is_some());
        }
    }

    #[test]
    fn date_search_paging_stays_outside_the_home_loader() {
        let p = Params::from([("q".into(), "date:2027-01-03".into())]);
        for ranked in [false, true] {
            let page = SearchPage {
                pins: vec![
                    json!({"id":12,"title":"Example","utcStartDateTime":"2027-01-03T14:00:00Z"}),
                ],
                links: vec![("next", "q=date%3A2027-01-03&offset=25".into())],
                ranked,
            };
            let html = search_body(&p, chrono_tz::UTC, "Matches", page, "");
            let dom = scraper::Html::parse_fragment(&html);
            let present = |selector: &str| {
                dom.select(&scraper::Selector::parse(selector).unwrap())
                    .next()
                    .is_some()
            };
            assert!(present("h1.sr"));
            assert_eq!(
                present("#timeline[data-whole] [data-day] .pin-card"),
                !ranked
            );
            assert_eq!(present(".results-grid > .pin-card"), ranked);
            assert!(present(".search-paging a[rel=next]"));
            assert!(!present("#timeline .pager"));
        }
    }

    #[test]
    fn semantic_results_are_valid_and_unique() {
        let body = json!({"res":[{"index":5,"match":0.89},{"index":5,"match":0.4},{"index":-1,"match":0.1},{"index":7,"match":"bad"}]});
        assert_eq!(parse_hits(&body), vec![(5, 0.89)]);
    }
    #[test]
    fn phrases() {
        assert_eq!(
            terms("company:\"Electronic Arts\" tag:Games OR @A"),
            ["company:Electronic Arts", "tag:Games", "OR", "@A"]
        );
    }
    #[test]
    fn rubric_links_target_only_supported_score_fields() {
        let mut filter = Filter::default();
        let sql = filter
            .predicate(
                "taste:any hotel:rooms carperf:kidsfriendly rubric:2026",
                chrono_tz::UTC,
            )
            .unwrap();
        assert!(sql.contains(r#"f."kidsFriendly" >= 3"#));
        assert!(
            sql.contains("PinTaste") && sql.contains("PinHotel") && sql.contains("PinVideoPerf")
        );
        assert!(filter.text.is_empty() && filter.params.len() == 1);
        assert!(filter.predicate("carperf:fake", chrono_tz::UTC).is_err());
    }
    #[test]
    fn bound_input() {
        let mut f = Filter::default();
        let sql = f
            .predicate(
                "tag:space -tag:Predicted OR person:\"O'Brien\" date:2026-12",
                chrono_tz::UTC,
            )
            .unwrap();
        assert!(!sql.contains("O'Brien"));
        assert!(sql.contains(" OR "));
        assert!(sql.contains("NOT EXISTS"));
        assert!(f.predicate("date:2026-02-30", chrono_tz::UTC).is_err());
    }
}

#[tokio::test]
#[ignore = "requires a populated local FAISS test service"]
async fn provider_check_faiss() {
    let base = std::env::var("FAISS_URL").unwrap();
    assert!(matches!(
        base.trim_end_matches('/'),
        "http://127.0.0.1:5050" | "http://localhost:5050"
    ));
    let hits = semantic("timeline").await;
    assert!(!hits.is_empty(), "no valid results from the FAISS service");
}
