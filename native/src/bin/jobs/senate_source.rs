//! Senate eFD search and electronic PTR reports. Never persist session data,
//! follow redirects, or fall back to a live request on a missing fixture.
use super::*;
use reqwest::header::{COOKIE, REFERER, SET_COOKIE};
use scraper::{Html, Selector};
use std::{collections::BTreeSet, sync::LazyLock};
static INITIAL: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\s+[A-Z]\.?$").unwrap());
static SUFFIX: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i),?\s+(Jr|Sr|II|III|IV)\.?$").unwrap());

const ORIGIN: &str = "https://efdsearch.senate.gov";
const HOME: &str = "/search/home/";
const DATA: &str = "/search/report/data/";
const PAGE: usize = 100;
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const MAX_BYTES: usize = 128 * 1024 * 1024;

fn token(html: &str) -> Result<String> {
    let selector = Selector::parse("input[name=csrfmiddlewaretoken]").unwrap();
    Ok(Html::parse_document(html)
        .select(&selector)
        .next()
        .and_then(|e| e.attr("value"))
        .filter(|s| !s.is_empty())
        .ok_or("Senate eFD did not supply an agreement form")?
        .to_owned())
}

fn cookies(jar: &mut BTreeMap<String, String>, headers: &reqwest::header::HeaderMap) -> Result<()> {
    for value in headers.get_all(SET_COOKIE).iter() {
        let Some((key, value)) = value
            .to_str()?
            .split(';')
            .next()
            .and_then(|s| s.split_once('='))
        else {
            continue;
        };
        if value.is_empty() {
            jar.remove(key);
        } else {
            jar.insert(key.to_owned(), value.to_owned());
        }
    }
    Ok(())
}

struct Source {
    fixtures: Option<PathBuf>,
    client: reqwest::Client,
    jar: BTreeMap<String, String>,
    remaining: usize,
}
impl Source {
    async fn get(
        &mut self,
        fixture: &str,
        path: &str,
        form: Option<&[(&str, &str)]>,
    ) -> Result<String> {
        let bound = self.remaining.min(MAX_RESPONSE);
        let bytes = if let Some(dir) = &self.fixtures {
            use std::io::Read;
            let mut data = vec![];
            fs::File::open(dir.join(fixture))?
                .take(bound as u64 + 1)
                .read_to_end(&mut data)?;
            if data.len() > bound {
                return Err("Senate fixture exceeds size limit".into());
            }
            data
        } else {
            let url = format!("{ORIGIN}{path}");
            let mut request = if let Some(values) = form {
                let encoded = url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(values.iter().copied())
                    .finish();
                let post = self
                    .client
                    .post(url)
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(encoded);
                if path == HOME {
                    post.header(REFERER, format!("{ORIGIN}{HOME}"))
                } else {
                    post.header(REFERER, format!("{ORIGIN}/search/"))
                        .header("X-CSRFToken", self.csrf()?)
                }
            } else {
                self.client.get(url)
            };
            if !self.jar.is_empty() {
                request = request.header(
                    COOKIE,
                    self.jar
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                        .join("; "),
                );
            }
            let mut res = request.send().await?;
            cookies(&mut self.jar, res.headers())?;
            // eFD normally redirects after agreement. No redirect is requested.
            if path == HOME && form.is_some() && matches!(res.status().as_u16(), 302 | 303) {
                return Ok(String::new());
            }
            if !res.status().is_success() {
                return Err(format!(
                    "Senate eFD returned {}. Stopping without retry.",
                    res.status()
                )
                .into());
            }
            let mut data = vec![];
            while let Some(chunk) = res.chunk().await? {
                if chunk.len() > bound - data.len() {
                    return Err("Senate response exceeds size limit".into());
                }
                data.extend_from_slice(&chunk);
            }
            data
        };
        self.remaining -= bytes.len();
        let text = String::from_utf8(bytes)?;
        if text.to_ascii_lowercase().contains("access denied") {
            return Err("Senate eFD denied access. Stopping without retry.".into());
        }
        Ok(text)
    }
    fn csrf(&self) -> Result<&str> {
        Ok(self
            .jar
            .get("csrftoken")
            .ok_or("Missing Senate eFD CSRF cookie")?
            .as_str())
    }
    async fn open(f: &Flags) -> Result<Self> {
        let fixtures = f.get("fixtures").map(PathBuf::from);
        if fixtures.is_none() {
            if !f.contains_key("agree-efd") {
                return Err(
                    "Review the Senate eFD agreement and pass --agree-efd only if you agree".into(),
                );
            }
            if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
                return Err("Offline Senate search requires --fixtures DIR".into());
            }
        }
        let mut source = Self {
            fixtures,
            client: reqwest::Client::builder()
                .user_agent("Chronopin/1.0 (Senate public disclosures)")
                .timeout(std::time::Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .https_only(true)
                .build()?,
            jar: BTreeMap::new(),
            remaining: MAX_BYTES,
        };
        if source.fixtures.is_none() {
            source.get("", HOME, None).await?;
            let csrf = token(&source.get("", HOME, None).await?)?;
            source
                .get(
                    "",
                    HOME,
                    Some(&[
                        ("prohibition_agreement", "1"),
                        ("csrfmiddlewaretoken", &csrf),
                    ]),
                )
                .await?;
            source.csrf()?;
        }
        Ok(source)
    }
}

fn report_path(link: &str) -> Result<Option<(String, String)>> {
    let doc = Html::parse_fragment(link);
    let selector = Selector::parse("a[href]").unwrap();
    for a in doc.select(&selector) {
        let href = a.attr("href").unwrap();
        if !href.contains("/view/ptr/") {
            continue;
        }
        let tail = href
            .strip_prefix("/search/view/ptr/")
            .or_else(|| href.strip_prefix("/view/ptr/"))
            .ok_or("Unexpected Senate report origin")?;
        let id = tail.strip_suffix('/').unwrap_or(tail);
        if id.is_empty()
            || id.len() > 40
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("Invalid Senate report ID".into());
        }
        return Ok(Some((id.to_owned(), href.to_owned())));
    }
    Ok(None)
}

fn page(raw: &str, offset: usize, total: Option<usize>) -> Result<(usize, Vec<Value>)> {
    let body: Value =
        serde_json::from_str(raw).map_err(|_| "Senate eFD returned a non-JSON search response")?;
    let count = body["recordsFiltered"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .ok_or("Missing Senate result count")?;
    let rows = body["data"]
        .as_array()
        .ok_or("Missing Senate search rows")?;
    if total.is_some_and(|n| n != count)
        || count < offset
        || rows.len() != (count - offset).min(PAGE)
    {
        return Err("Incomplete or changing Senate search results".into());
    }
    Ok((count, rows.clone()))
}

pub(super) async fn fetch(f: &Flags) -> Result<Vec<Value>> {
    let days = f
        .get("days")
        .map(|d| d.parse::<i64>())
        .transpose()?
        .unwrap_or(365);
    let limit = f
        .get("limit")
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or(50_000);
    if !(1..=36500).contains(&days) || !(1..=50_000).contains(&limit) {
        return Err("Invalid Senate days or report limit".into());
    }
    let start = (chrono::Utc::now().date_naive() - chrono::Duration::days(days))
        .format("%m/%d/%Y 00:00:00")
        .to_string();
    let mut source = Source::open(f).await?;
    let mut total = None;
    let mut seen = BTreeSet::new();
    let mut results = vec![];
    for offset in (0..50_000).step_by(PAGE) {
        let csrf = if source.fixtures.is_some() {
            String::new()
        } else {
            source.csrf()?.to_owned()
        };
        let index = offset.to_string();
        let size = PAGE.to_string();
        let data = [
            ("start", index.as_str()),
            ("length", size.as_str()),
            ("report_types", "[11]"),
            ("filer_types", "[]"),
            ("submitted_start_date", start.as_str()),
            ("submitted_end_date", ""),
            ("candidate_state", ""),
            ("senator_state", ""),
            ("office_id", ""),
            ("first_name", ""),
            ("last_name", ""),
            ("csrfmiddlewaretoken", csrf.as_str()),
        ];
        let raw = source
            .get(&format!("senate-{offset}.json"), DATA, Some(&data))
            .await?;
        let (count, rows) = page(&raw, offset, total)?;
        total = Some(count);
        for row in rows {
            let Some((id, href)) = report_path(row[3].as_str().ok_or("Missing Senate link")?)?
            else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let first = row[0]
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or("Missing first name")?;
            let last = row[1]
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .ok_or("Missing last name")?;
            let first = INITIAL.replace(first, "");
            let last = SUFFIX.replace(last, "");
            let filed = row[4]
                .as_str()
                .map(str::trim)
                .ok_or("Missing filing date")?;
            chrono::NaiveDate::parse_from_str(filed, "%m/%d/%Y")?;
            let html = source
                .get(&format!("senate-{id}.html"), &href, None)
                .await?;
            if !html.to_ascii_lowercase().contains("<table") {
                return Err("Expected a Senate report table".into());
            }
            results.push(json!({"first":first,"last":last,"filed":filed,"href":href,"html":html}));
            if results.len() == limit {
                return Ok(results);
            }
        }
        if offset + PAGE >= count {
            return Ok(results);
        }
    }
    Err("Senate search exceeded 500 pages. Reduce --days".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agreement_and_rotation() -> Result<()> {
        assert_eq!(
            token("<input value='hidden' name='csrfmiddlewaretoken'>")?,
            "hidden"
        );
        assert!(token("Access Denied").is_err());
        let mut h = reqwest::header::HeaderMap::new();
        let mut jar = BTreeMap::new();
        h.append(SET_COOKIE, "csrftoken=first; Path=/; Secure".parse()?);
        h.append(SET_COOKIE, "sessionid=abc=; Secure; HttpOnly".parse()?);
        cookies(&mut jar, &h)?;
        h.insert(SET_COOKIE, "csrftoken=next; Path=/".parse()?);
        cookies(&mut jar, &h)?;
        assert_eq!(jar["csrftoken"], "next");
        assert_eq!(jar["sessionid"], "abc=");
        Ok(())
    }
    #[test]
    fn fixed_report_origin_and_paging() -> Result<()> {
        for href in [
            "https://external.invalid/search/view/ptr/one/",
            "/search/view/ptr/../one",
            "/view/ptr/test?x=1",
            "/view/ptr/%2e%2e/",
        ] {
            assert!(report_path(&format!("<a href='{href}'>link</a>")).is_err());
        }
        assert!(report_path("<a href='/search/view/paper/one/'>scan</a>")?.is_none());
        assert_eq!(
            report_path("<a href='/view/ptr/test-11'>PTR</a>")?
                .unwrap()
                .0,
            "test-11"
        );
        assert!(page("Access Denied", 0, None).is_err());
        let last = r#"{"recordsFiltered":101,"data":[[]]}"#;
        assert!(page(last, 0, None).is_err());
        assert!(page(last, 100, Some(103)).is_err());
        assert_eq!(page(last, 100, Some(101))?.1.len(), 1);
        Ok(())
    }
    #[tokio::test]
    async fn replay() -> Result<()> {
        assert!(fetch(&Flags::new()).await.is_err());
        let dir = env::temp_dir().join(format!(
            "senate-fixture-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&dir)?;
        let f = Flags::from([("fixtures".into(), dir.to_string_lossy().to_string())]);
        let data = json!({"recordsFiltered":2,"data":[["","","","<a href='/search/view/paper/scan/'>scan</a>",""],["Jane A.","Example, Jr.","","<a href='/search/view/ptr/synthetic/'>PTR</a>","11/08/2025"]]});
        fs::write(dir.join("senate-0.json"), data.to_string())?;
        assert!(fetch(&f).await.is_err());
        let path = dir.join("senate-synthetic.html");
        fs::write(&path, "<title>Access Denied</title>")?;
        assert!(fetch(&f).await.is_err());
        fs::write(&path, "<table><tbody></tbody></table>")?;
        let rows = fetch(&f).await?;
        fs::remove_dir_all(dir)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["first"], "Jane");
        assert_eq!(rows[0]["last"], "Example");
        assert_eq!(rows[0]["filed"], "11/08/2025");
        Ok(())
    }
}
