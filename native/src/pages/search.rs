use super::*;
use crate::db_error;
use chrono::{Duration, Months};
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
                    "person" => format!(
                        r#"EXISTS(SELECT 1 FROM "PinPerson" l JOIN "Person" pe ON pe.id=l."personId" WHERE l."pinId"=p.id AND lower(pe.name)=lower({}))"#,
                        self.bind(v.to_owned())
                    ),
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
                                "medium" => "BETWEEN 50 AND 79",
                                _ => ">=80",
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
                    "mw" | "power" | "energy" | "acres" | "sqft" | "rating" | "chips" | "water"
                    | "generators" | "cost" => {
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

async fn matches(
    app: &App,
    params: &Params,
    viewer: i32,
    tz: Tz,
    limit: i64,
    offset: i64,
    extra: &str,
) -> Result<Vec<(i32, f64)>> {
    let mut filter = Filter::default();
    let mut clause = filter.predicate(q(params), tz)?;
    if viewer > 0 {
        let a = filter.bind(viewer);
        clause += &format!(
            r#" AND NOT EXISTS (SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (({a},p."userId"),(p."userId",{a})))
            AND NOT EXISTS(SELECT 1 FROM "CompanyBlock" cb WHERE cb."userId"={a} AND cb."companyId"=p."companyId")"#
        );
    }
    if params.get("f").is_some_and(|s| s == "watch") {
        if viewer == 0 {
            return Ok(vec![]);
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
    let rank = if !text.is_empty() && !params.get("sort").is_some_and(|s| s == "date") {
        "score DESC,"
    } else {
        ""
    };
    let sql = format!(
        r#"SELECT p.id,({score})::float8 AS score FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" {join}
     WHERE p."utcDeletedDateTime" IS NULL AND ({clause}) AND ({extra})
     ORDER BY {rank} p."utcStartDateTime" DESC,p.id DESC LIMIT {} OFFSET {}"#,
        filter.bind(limit),
        filter.bind(offset)
    );
    let args = filter
        .params
        .iter()
        .map(|p| p.as_ref() as &(dyn ToSql + Sync))
        .collect::<Vec<_>>();
    let client = app.pool.get().await.map_err(db_error)?;
    Ok(client
        .query(&sql, &args)
        .await
        .map_err(db_error)?
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect())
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
    Ok(
        matches(app, &params, viewer, chrono_tz::UTC, 100, 0, &extra)
            .await?
            .into_iter()
            .map(|(id, _)| id)
            .collect(),
    )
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
    Ok(matches(app, &params, viewer, tz, 50000, 0, "TRUE")
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect())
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
    let db = app.pool.get().await.map_err(db_error)?;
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

async fn results(
    app: &App,
    p: &Params,
    tz: Tz,
    viewer: i32,
    extra: &str,
    limit: i64,
) -> Result<(Vec<Value>, Vec<(&'static str, String)>)> {
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    if !(0..=1_000_000).contains(&offset) {
        return Err(BAD);
    }
    let mut ids = matches(app, p, viewer, tz, limit + 1, offset, extra).await?;
    let mut links = Vec::new();
    for (rel, next) in [("previous", offset - limit), ("next", offset + limit)] {
        if next < 0 || next > offset && ids.len() <= limit as usize {
            continue;
        }
        let mut params = p.clone();
        params.insert("offset".into(), next.to_string());
        links.push((rel, query(&params)));
    }
    ids.truncate(limit as usize);
    let (selected, scores): (Vec<i32>, Vec<f64>) = ids.into_iter().unzip();
    let mut pins = cards(app, &selected, viewer, p.get("lang").map(String::as_str)).await?;
    let by_id = selected.into_iter().zip(scores).collect::<HashMap<_, _>>();
    for pin in &mut pins {
        if let Some(score) = by_id.get(&(id(pin) as i32)) {
            pin["searchScore"] = json!(score);
        }
    }
    Ok((pins, links))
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
    let (pins, links) = results(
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
pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let title = if q(&p).is_empty() {
        "Search pins".to_owned()
    } else {
        format!("Pins matching “{}”", q(&p))
    };
    listing(&app, &p, zone(&headers), viewer, &title, "/search", "TRUE").await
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
    let (pins, links) = results(app, p, tz, viewer, extra, 25).await?;
    let mut body = format!(r#"<div class="results"><h1>{}</h1>"#, esc(title));
    if path.starts_with("/company/") {
        let links = guides::product_links(app, title).await?;
        let _ = write!(body, "<nav>{links}</nav>");
    }
    if path == "/search" {
        let term = component(q(p));
        let watch = if p.get("f").is_some_and(|v| v == "watch") {
            "&amp;f=watch"
        } else {
            ""
        };
        let _ = write!(
            body,
            r#"<nav><a href="/search?q={term}{watch}&amp;sort=relevance">Relevance</a><a href="/search?q={term}{watch}&amp;sort=date">Date</a><a href="/map?q={term}{watch}&amp;past=all&amp;future=all">Map</a><a href="/search-guide">Search guide</a><a href="/profile/search-alerts?q={term}">Save alert</a></nav>"#,
        );
    }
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
