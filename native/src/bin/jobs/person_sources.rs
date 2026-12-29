// Read-only provider requests. Pagination advances by validated offsets, never by
// following provider-supplied URLs. In particular, keep the Congress key on-host.
use super::*;
use url::Url;
const WIKI: &str = "https://en.wikipedia.org/wiki/";
const ROLES: &str = "https://www.govtrack.us/api/v2/role";
const LAW: &str = "https://api.congress.gov";
const WD: &str = "https://query.wikidata.org/sparql";
const MAX_PAGES: usize = 512;
const MAX_BYTES: usize = 16 * 1024 * 1024;
struct Http(reqwest::Client);
impl Http {
    fn new() -> Result<Self> {
        if cfg!(test) || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Provider retrieval disabled. Supply --file JSON".into());
        }
        Ok(Self(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(45))
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("Chronopin/1.0 (https://www.chronopin.com)")
                .build()?,
        ))
    }
    async fn get(&self, url: Url, key: Option<&str>, delay: u64) -> Result<Vec<u8>> {
        for attempt in 0..3u64 {
            tokio::time::sleep(Duration::from_millis(if attempt == 0 {
                delay
            } else {
                1500 * attempt
            }))
            .await;
            let mut req = self.0.get(url.clone());
            if let Some(token) = key {
                if url.domain() != Some("api.congress.gov") {
                    return Err("Unexpected Congress host".into());
                }
                req = req.header("X-Api-Key", token)
            }
            let mut response = match req.send().await {
                Ok(r) => r,
                Err(e) if e.is_timeout() || e.is_connect() => continue,
                Err(_) => return Err("Provider connection failed".into()),
            };
            let status = response.status();
            if status.as_u16() == 429 || status.is_server_error() {
                continue;
            }
            if !status.is_success() {
                return Err(format!("Provider returned HTTP {status}").into());
            }
            let mut bytes = vec![];
            while let Some(chunk) = response.chunk().await.map_err(|_| "Provider body failed")? {
                if bytes.len() + chunk.len() > MAX_BYTES {
                    return Err("Oversized provider response".into());
                }
                bytes.extend_from_slice(&chunk)
            }
            return Ok(bytes);
        }
        Err("Provider unavailable after three attempts".into())
    }
    async fn json(&self, url: Url, key: Option<&str>, delay: u64) -> Result<Value> {
        let v: Value = serde_json::from_slice(&self.get(url, key, delay).await?)?;
        if v.get("error").is_some() {
            return Err("Provider returned error".into());
        }
        Ok(v)
    }
}
fn valid_bio(s: &str) -> bool {
    !s.is_empty() && s.len() <= 12 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}
fn legislation_url(bio: &str, offset: usize) -> Result<Url> {
    if !valid_bio(bio) {
        return Err("Invalid Bioguide ID".into());
    }
    Ok(Url::parse(&format!(
        "{LAW}/v3/member/{bio}/sponsored-legislation?limit=250&format=json&offset={offset}"
    ))?)
}
struct Pages {
    key: &'static str,
    rows: Vec<Value>,
    total: Option<usize>,
    done: bool,
}
impl Pages {
    fn new(law: bool) -> Self {
        Self {
            key: if law {
                "sponsoredLegislation"
            } else {
                "objects"
            },
            rows: vec![],
            total: None,
            done: false,
        }
    }
    fn push(&mut self, mut page: Value, bio: Option<&str>) -> Result<()> {
        if !page.is_object() {
            return Err("Invalid provider page".into());
        }
        if self.done {
            return Err("Unexpected additional page".into());
        }
        let before = self.rows.len();
        let (next, count) = if let Some(id) = bio {
            let next = &page["pagination"]["next"];
            if !next.is_null() {
                let u = Url::parse(next.as_str().ok_or("Bad continuation URL")?)?;
                let expected = legislation_url(id, 0)?;
                if u.origin() != expected.origin()
                    || !u
                        .path()
                        .trim_end_matches('/')
                        .eq_ignore_ascii_case(expected.path())
                {
                    return Err("Unexpected legislation continuation".into());
                }
            }
            (next.as_str(), page["pagination"]["count"].as_u64())
        } else {
            if page["meta"]["offset"]
                .as_u64()
                .is_some_and(|n| n != before as u64)
            {
                return Err("Unexpected GovTrack offset".into());
            }
            (
                page["meta"]["next"].as_str(),
                page["meta"]["total_count"].as_u64(),
            )
        };
        let offset = next
            .map(|raw| -> Result<usize> {
                let u = Url::parse(ROLES)?.join(raw)?;
                let n = u
                    .query_pairs()
                    .find(|(k, _)| k == "offset")
                    .ok_or("Missing page offset")?
                    .1
                    .parse()?;
                Ok(n)
            })
            .transpose()?;
        if let Some(n) = count {
            let n = usize::try_from(n)?;
            if self.total.is_some_and(|v| v != n) {
                return Err("Provider total changed, retry".into());
            }
            self.total = Some(n)
        }
        self.rows.append(
            page[self.key]
                .as_array_mut()
                .ok_or("Missing provider records")?,
        );
        let len = self.rows.len();
        if len > 250000 || self.total.is_some_and(|n| len > n) || offset.is_some_and(|n| n != len) {
            return Err("Provider page gap or excessive record count".into());
        }
        self.done = offset.is_none() && self.total.is_none_or(|n| len == n);
        if !self.done && len == before {
            return Err("Empty intermediate page".into());
        }
        if !self.done && bio.is_some() && offset.is_none() {
            return Err("Truncated legislation response".into());
        }
        Ok(())
    }
    fn finish(self) -> Result<Value> {
        if !self.done {
            return Err("Incomplete provider pages".into());
        }
        Ok(json!({(self.key):self.rows}))
    }
}
fn replay(data: &Value, bio: Option<&str>) -> Result<Value> {
    let mut all = Pages::new(bio.is_some());
    if let Some(pages) = data.get("pages") {
        let pages = pages.as_array().ok_or("Expected pages array")?;
        if pages.len() > MAX_PAGES {
            return Err("Too many provider pages".into());
        }
        for page in pages {
            all.push(page.clone(), bio)?
        }
    } else {
        all.push(data.clone(), bio)?
    }
    all.finish()
}
pub(super) fn archive(mode: &str, data: &Value) -> Result<Value> {
    match mode {
        "congress" | "salary" => replay(data, None),
        "laws" => {
            let mut out = json!({});
            for (bio, item) in data
                .as_object()
                .ok_or("Expected legislation keyed by Bioguide ID")?
            {
                if !valid_bio(bio) {
                    return Err("Invalid Bioguide ID".into());
                }
                out[bio] = replay(item, Some(bio))?
            }
            Ok(out)
        }
        _ => Ok(data.clone()),
    }
}
async fn paged(http: &Http, bio: Option<&str>, current: bool) -> Result<Value> {
    let mut all = Pages::new(bio.is_some());
    let token = env::var("CONGRESS_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DEMO_KEY".into());
    for _ in 0..MAX_PAGES {
        let offset = all.rows.len();
        let page = if let Some(id) = bio {
            http.json(
                legislation_url(id, offset)?,
                Some(token.trim()),
                if token == "DEMO_KEY" { 400 } else { 120 },
            )
            .await?
        } else {
            let filter = if current {
                "current=true"
            } else {
                "enddate__gte=2009-01-01"
            };
            http.json(
                Url::parse(&format!(
                    "{ROLES}?{filter}&limit=500&format=json&offset={offset}"
                ))?,
                None,
                500,
            )
            .await?
        };
        all.push(page, bio)?;
        if all.done {
            break;
        }
    }
    all.finish()
}
fn article(url: &str) -> Result<&str> {
    let title = url
        .strip_prefix(WIKI)
        .filter(|s| !s.is_empty())
        .ok_or("Invalid Wikipedia article")?;
    if title
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || "<>\"{}|^|\\`".contains(c))
        || url.len() > 2048
    {
        return Err("Unsafe Wikipedia title".into());
    }
    Ok(title)
}
fn redirect(raw: &str) -> Option<String> {
    static REDIRECT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*#redirect\s*\[\[([^\]|#]+)").unwrap());
    Some(REDIRECT.captures(raw)?[1].trim().to_owned())
}
async fn lead(http: &Http, wiki: &str) -> Result<String> {
    let mut title = percent_encoding::percent_decode_str(article(wiki)?)
        .decode_utf8()?
        .into_owned();
    for n in 0..2 {
        let url = Url::parse_with_params(
            "https://en.wikipedia.org/w/index.php",
            &[
                ("title", title.as_str()),
                ("action", "raw"),
                ("section", "0"),
            ],
        )?;
        let text = String::from_utf8(http.get(url, None, 700).await?)?;
        if n == 0
            && let Some(next) = redirect(&text)
        {
            title = next;
            continue;
        }
        return Ok(text);
    }
    Err("Wikipedia redirect limit".into())
}
fn query(mode: &str, keys: &[String]) -> Result<String> {
    let terms = keys
        .iter()
        .map(|k| -> Result<String> {
            if mode == "education" {
                article(k)?;
                Ok(format!("<{k}>"))
            } else if valid_bio(k) {
                Ok(format!("\"{k}\""))
            } else {
                Err("Invalid Bioguide ID".into())
            }
        })
        .collect::<Result<Vec<_>>>()?
        .join(" ");
    let template = match mode {
        "education" => {
            r#"SELECT ?article ?p ?degreeLabel WHERE {
 VALUES ?article { @values } ?article schema:about ?p; schema:isPartOf <https://en.wikipedia.org/>.
 ?p wdt:P512 ?degree. SERVICE wikibase:label {bd:serviceParam wikibase:language "en".} }"#
        }
        "tenure" => {
            r#"SELECT ?bio ?pos ?start ?end WHERE {
 VALUES ?bio { @values } ?p wdt:P1157 ?bio. ?p p:P39 ?s. ?s ps:P39 ?pos.
 VALUES ?pos { wd:Q4416090 wd:Q13218630 }
 ?s pq:P580 ?start. OPTIONAL { ?s pq:P582 ?end } }"#
        }
        "enrich" => {
            r#"SELECT ?bio ?p ?article ?religionLabel ?image WHERE {
 VALUES ?bio { @values } ?p wdt:P1157 ?bio.
 OPTIONAL { ?article schema:about ?p; schema:isPartOf <https://en.wikipedia.org/>. }
 OPTIONAL { ?p wdt:P140 ?religion. } OPTIONAL { ?p wdt:P18 ?image. }
 SERVICE wikibase:label { bd:serviceParam wikibase:language "en". } }"#
        }
        _ => return Err("Unsupported Wikidata mode".into()),
    };
    Ok(template.replace("@values", &terms))
}
fn office_query(year: Option<i32>) -> String {
    let (positions, filter) = if let Some(year) = year {
        (
            "wd:Q4416090 wd:Q13218630",
            format!(
                r#"?s pq:P582 ?end. FILTER(?end >= "{year}-01-01T00:00:00Z"^^xsd:dateTime && ?end < "{}-01-01T00:00:00Z"^^xsd:dateTime)"#,
                year + 3
            ),
        )
    } else {
        ("wd:Q11696 wd:Q11699", "OPTIONAL { ?s pq:P582 ?end }".into())
    };
    format!(
        r#"SELECT ?p ?pLabel ?pos ?start ?end ?birth ?death ?partyLabel ?religionLabel ?image ?article ?bio ?seatLabel WHERE {{
 VALUES ?pos {{ {positions} }} ?p wdt:P31 wd:Q5; p:P39 ?s. ?s ps:P39 ?pos. {filter}
 OPTIONAL {{ ?s pq:P580 ?start }} OPTIONAL {{ ?s pq:P768 ?seat }}
 OPTIONAL {{ ?p wdt:P569 ?birth }} OPTIONAL {{ ?p wdt:P570 ?death }} OPTIONAL {{ ?p wdt:P102 ?party }}
 OPTIONAL {{ ?p wdt:P140 ?religion }} OPTIONAL {{ ?p wdt:P18 ?image }} OPTIONAL {{ ?p wdt:P1157 ?bio }}
 OPTIONAL {{ ?article schema:about ?p; schema:isPartOf <https://en.wikipedia.org/>. }}
 SERVICE wikibase:label {{ bd:serviceParam wikibase:language "en". }} }}"#
    )
}
async fn wikidata(http: &Http, query: String, rows: &mut Vec<Value>) -> Result<()> {
    let url = Url::parse_with_params(WD, &[("format", "json"), ("query", query.as_str())])?;
    let mut data = http.json(url, None, 1500).await?;
    let more = data["results"]["bindings"]
        .as_array_mut()
        .ok_or("Wikidata response incomplete")?;
    if more.len() + rows.len() > 150000 {
        return Err("Narrow Wikidata selection".into());
    }
    rows.append(more);
    Ok(())
}
pub(super) async fn retrieve(db: &Client, mode: &str, limit: i64) -> Result<Value> {
    if matches!(mode, "salary-former" | "salary-current") {
        return Ok(Value::Null);
    }
    let http = Http::new()?;
    if matches!(mode, "salary" | "congress") {
        return paged(&http, None, mode == "congress").await;
    }
    let mut rows = vec![];
    if mode == "former" {
        wikidata(&http, office_query(None), &mut rows).await?;
        for year in (2015..=Utc::now().year()).step_by(3) {
            wikidata(&http, office_query(Some(year)), &mut rows).await?
        }
        return Ok(json!({"results":{"bindings":rows}}));
    }
    let key = if mode.starts_with("education") {
        "wikiUrl"
    } else {
        "bioguideId"
    };
    let filter = eligibility(mode)?;
    let keys = db
        .query(
            &format!(
                r#"SELECT p."{key}"::text FROM "Person" p WHERE {filter} ORDER BY p.id LIMIT $1"#
            ),
            &[&limit],
        )
        .await?
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>();
    for batch in keys.chunks(if mode == "education" { 25 } else { 60 }) {
        wikidata(&http, query(mode, batch)?, &mut rows).await?
    }
    Ok(json!({"results":{"bindings":rows}}))
}
// Commit only after every page for this person has been checked. A quota
// failure must leave the current member eligible on the next run.
pub(super) async fn individual(
    db: &mut Client,
    mode: &str,
    limit: i64,
    dry: bool,
) -> Result<usize> {
    let http = Http::new()?;
    let column = if mode == "laws" {
        "bioguideId"
    } else {
        "wikiUrl"
    };
    let filter = eligibility(mode)?;
    let profiles=db.query(&format!(r#"SELECT p.id,p."{column}"::text FROM "Person" p WHERE {filter} ORDER BY p.id LIMIT $1"#),&[&limit]).await?;
    let mut count = 0;
    for profile in profiles {
        let id: i32 = profile.get(0);
        let key: &str = profile.get(1);
        let payload = if mode == "laws" {
            paged(&http, Some(key), false).await?
        } else {
            match lead(&http, key).await {
                Ok(text) => Value::String(text),
                Err(e) => {
                    eprintln!("Skipped Wikipedia infobox for person {id}: {e}");
                    continue;
                }
            }
        };
        let tx = db.transaction().await?;
        let Some(row)=tx.query_opt(&format!(r#"SELECT to_jsonb(p) FROM "Person" p WHERE p.id=$1 AND p."{column}"=$2 AND {filter} FOR UPDATE"#),&[&id,&key]).await? else{continue};
        let person: Value = row.get(0);
        let mut data = json!({});
        data[key] = payload;
        if save_patch(&tx, id, &person, mode, &data, dry).await? {
            count += 1
        }
        if dry {
            tx.rollback().await?
        } else {
            tx.commit().await?
        }
    }
    Ok(count)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paginated_roles() {
        let v = json!({"pages":[{"meta":{"total_count":2,"offset":0,"next":"/api/v2/role?offset=1"},"objects":[1]},{"meta":{"total_count":2,"offset":1},"objects":[2]}]});
        assert_eq!(replay(&v, None).unwrap()["objects"], json!([1, 2]));
        assert!(replay(&v["pages"][0], None).is_err());
        let mut changed = v;
        changed["pages"][1]["meta"]["offset"] = json!(0);
        assert!(replay(&changed, None).is_err());
    }
    #[test]
    fn congress_pages() {
        let mut v = json!({"pages":[{"pagination":{"count":2,"next":"https://api.congress.gov/v3/member/A12/sponsored-legislation?offset=1"},"sponsoredLegislation":[1]},{"pagination":{"count":2},"sponsoredLegislation":[2]}]});
        assert_eq!(
            replay(&v, Some("A12")).unwrap()["sponsoredLegislation"],
            json!([1, 2])
        );
        assert!(replay(&v, Some("A77")).is_err());
        for next in [
            "https://other.example/v3/member/A12/sponsored-legislation?offset=1",
            "https://api.congress.gov/v3/member/A12/sponsored-legislation?offset=0",
            "https://api.congress.gov/v3/member/A12/sponsored-legislation?offset=3",
        ] {
            v["pages"][0]["pagination"]["next"] = json!(next);
            assert!(replay(&v, Some("A12")).is_err())
        }
    }
    #[test]
    fn lookup_boundaries() {
        assert!(
            query("tenure", &["ABC123".into()])
                .unwrap()
                .contains("\"ABC123\"")
        );
        assert!(query("enrich", &["bad id".into()]).is_err());
        assert!(query("education", &[format!("{WIKI}x>")]).is_err());
        assert!(
            query("education", &[format!("{WIKI}Alice")])
                .unwrap()
                .contains("P512")
        );
        assert_eq!(
            redirect("#REDIRECT [[Another title#Later]]").unwrap(),
            "Another title"
        );
        assert!(office_query(None).contains("Q11696"));
        assert!(office_query(Some(2015)).contains("2018-01-01"));
        assert!(Http::new().is_err());
    }
}
