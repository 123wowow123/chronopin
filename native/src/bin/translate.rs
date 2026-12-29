// Workstation translation queue. Gathering, provider requests and writes require
// separate choices. No token is ever sent to the translation provider.
use reqwest::{Client, Url};
use serde_json::{Value as V, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Write,
    path::Path,
    time::Duration,
};
#[path = "translate/content.rs"]
mod content;
#[path = "translate/pin.rs"]
mod pin;
type Error = Box<dyn std::error::Error>;
type Result<T> = std::result::Result<T, Error>;
type Flags = BTreeMap<String, String>;
const USAGE: &str = "translate --kind pin|tip|panel|content --locale fr --out NEW.json
  (--input JSON | --base ORIGIN) [--table NAME] [--pin ID] [--after N --limit N]
  [--cache translations.json] [--google]
translate --publish REVIEWED.json --base ORIGIN --apply
translate --audit --base ORIGIN --out NEW.json";
fn flags() -> Result<Flags> {
    let mut out = Flags::new();
    let mut args = env::args().skip(1);
    while let Some(key) = args.next() {
        let value = match key.as_str() {
            "--google" | "--apply" | "--help" | "--audit" => String::new(),
            "--out" | "--input" | "--kind" | "--locale" | "--table" | "--base" | "--limit"
            | "--after" | "--pin" | "--cache" | "--publish" => args
                .next()
                .filter(|s| !s.is_empty() && !s.starts_with("--"))
                .ok_or("Missing argument")?,
            _ => return Err(USAGE.into()),
        };
        if out.insert(key, value).is_some() {
            return Err("Duplicate option".into());
        }
    }
    Ok(out)
}
fn need<'a>(f: &'a Flags, k: &str) -> Result<&'a str> {
    f.get(k)
        .map(String::as_str)
        .ok_or_else(|| format!("Supply {k}").into())
}
fn locale(s: &str) -> bool {
    matches!(
        s,
        "es" | "fr"
            | "de"
            | "ja"
            | "zh"
            | "ko"
            | "hi"
            | "ar"
            | "th"
            | "it"
            | "ru"
            | "pt"
            | "ms"
            | "vi"
            | "id"
    )
}
fn read(path: &str) -> Result<V> {
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn save(path: &str, data: &V) -> Result<()> {
    let mut op = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        op.mode(0o600);
    }
    let mut file = op.write(true).create_new(true).open(path)?;
    serde_json::to_writer_pretty(&mut file, data)?;
    writeln!(file)?;
    Ok(())
}
fn online() -> Result<()> {
    if cfg!(test) || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline mode requires saved responses".into());
    }
    Ok(())
}
fn base(raw: &str) -> Result<Url> {
    let u = Url::parse(raw)?;
    if !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
        || !(matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            && matches!(u.scheme(), "https" | "http")
            || raw.trim_end_matches('/') == "https://www.chronopin.com")
    {
        return Err("Use a loopback origin or https://www.chronopin.com".into());
    }
    Ok(u)
}
fn path(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "pin" => "/api/admin/translations",
        "tip" => "/api/admin/pro-tip-translations",
        "content" => "/api/admin/content-translations",
        _ => return Err("Unsupported queue".into()),
    })
}
async fn api(client: &Client, u: Url, data: Option<&V>) -> Result<V> {
    online()?;
    let token = env::var("CHRONOPIN_ADMIN_TOKEN").map_err(|_| "Set CHRONOPIN_ADMIN_TOKEN")?;
    let req = if let Some(body) = data {
        client.post(u).json(body)
    } else {
        client.get(u)
    };
    let r = req
        .bearer_auth(token.trim())
        .send()
        .await?
        .error_for_status()?;
    Ok(r.json().await?)
}
async fn queue(client: &Client, f: &Flags, kind: &str, lang: &str, table: &str) -> Result<V> {
    if let Some(input) = f.get("--input") {
        if f.contains_key("--base") {
            return Err("Choose a file or a server".into());
        }
        let data = read(input)?;
        if data.get("cache").is_some() && data.get("source").is_some() {
            if data["kind"] != kind || data["locale"] != lang || data["table"] != table {
                return Err("Review file is for a different translation queue".into());
            }
            return Ok(data["source"].clone());
        }
        return Ok(data);
    }
    let origin = base(need(f, "--base")?)?;
    let mut url = origin.join(path(kind)?)?;
    let after = f
        .get("--after")
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(0);
    let n = f
        .get("--limit")
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(100);
    if !(1..=500).contains(&n) {
        return Err("Limit must be between 1 and 500".into());
    }
    let kinds = if kind == "content" {
        let cov = api(client, url.clone(), None).await?;
        let t = cov["tables"]
            .as_array()
            .and_then(|ts| ts.iter().find(|t| t["name"] == table))
            .ok_or("No such table")?;
        url.query_pairs_mut().append_pair("table", table);
        t["fields"].clone()
    } else {
        V::Null
    };
    url.query_pairs_mut()
        .append_pair("locale", lang)
        .append_pair("limit", &n.to_string())
        .append_pair("after", &after.to_string());
    let mut data = api(client, url, None).await?;
    data["kinds"] = kinds;
    Ok(data)
}
async fn google(client: &Client, s: &str, lang: &str) -> Result<String> {
    online()?;
    if s.chars().count() > 4800 {
        return Err("Review the long fragment separately".into());
    }
    let target = if lang == "zh" { "zh-CN" } else { lang };
    // Explicit provider request, without the administrator credentials.
    let res = client
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[
            ("client", "gtx"),
            ("sl", "en"),
            ("tl", target),
            ("dt", "t"),
            ("q", s),
        ])
        .send()
        .await
        .map_err(|_| "Translation service unavailable")?;
    if !res.status().is_success() {
        return Err(format!("Translation service returned {}", res.status()).into());
    }
    let text: V = res
        .json()
        .await
        .map_err(|_| "Invalid translation response")?;
    let translated: String = text[0]
        .as_array()
        .ok_or("Missing translated segments")?
        .iter()
        .filter_map(|v| v[0].as_str())
        .collect();
    if translated.trim().is_empty() {
        return Err("Empty translation".into());
    }
    Ok(translated)
}
fn records<'a>(input: &'a V, kind: &str, lang: &str, pin_id: Option<i64>) -> Result<Vec<&'a V>> {
    let key = match kind {
        "pin" => "pins",
        "tip" => "tips",
        "panel" => "panels",
        "content" => "rows",
        _ => return Err("Invalid queue".into()),
    };
    let list = input
        .as_array()
        .or_else(|| input[key].as_array())
        .or_else(|| match kind {
            "tip" => input["proTips"].as_array(),
            "panel" => input["panelPins"].as_array(),
            _ => None,
        })
        .ok_or("Queue missing records")?;
    Ok(list
        .iter()
        .filter(|r| {
            r["locales"]
                .as_array()
                .is_none_or(|a| a.iter().any(|l| l == lang))
                && pin_id.is_none_or(|id| r["pinId"] == id || r["id"] == id)
        })
        .collect())
}
async fn publish(client: &Client, origin: Url, payload: &V) -> Result<()> {
    let kind = payload["kind"].as_str().ok_or("Missing queue type")?;
    if kind == "panel" {
        return Err("Panel updates require review against current chart data".into());
    }
    if payload["review"].as_array().is_some_and(|a| !a.is_empty()) {
        return Err("Resolve all review items before publishing".into());
    }
    let target = origin.join(path(kind)?)?;
    let rows = payload["translations"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("No reviewed rows")?;
    for r in rows {
        if r["locale"].as_str().is_none_or(|s| !locale(s))
            || r["sourceHash"].as_str().is_none_or(str::is_empty)
        {
            return Err("Missing source hash or invalid locale".into());
        }
    }
    for batch in rows.chunks(100) {
        let result = api(
            client,
            target.clone(),
            Some(&json!({"table":payload["table"],"translations":batch})),
        )
        .await?;
        if result["saved"] != batch.len()
            || result["skipped"].as_array().is_some_and(|v| !v.is_empty())
        {
            return Err(format!(
                "Review skipped records before retrying. Saved {} of {} rows",
                result["saved"],
                batch.len()
            )
            .into());
        }
        println!("Saved {} rows", batch.len());
    }
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    let f = flags()?;
    if f.is_empty() || f.contains_key("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let http = Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    if f.contains_key("--apply") || f.contains_key("--publish") {
        if !f.contains_key("--apply") || f.len() != 3 {
            return Err("Pass only --publish, --base and --apply together".into());
        }
        return publish(
            &http,
            base(need(&f, "--base")?)?,
            &read(need(&f, "--publish")?)?,
        )
        .await;
    }
    let out = need(&f, "--out")?;
    if Path::new(out).exists() {
        return Err("Choose a new output file".into());
    }
    if f.contains_key("--audit") {
        let origin = base(need(&f, "--base")?)?;
        let audit = api(&http, origin.join("/api/admin/translations/audit")?, None).await?;
        let tables = api(&http, origin.join(path("content")?)?, None).await?;
        return save(out, &json!({"pins":audit,"content":tables}));
    }
    let kind = need(&f, "--kind")?;
    let lang = need(&f, "--locale")?;
    if !locale(lang) {
        return Err("Unknown locale".into());
    }
    let table = if kind == "content" {
        need(&f, "--table")?
    } else {
        ""
    };
    let source = queue(&http, &f, kind, lang, table).await?;
    if kind == "content"
        && (source["kinds"].is_null() || source["table"].as_str().is_some_and(|s| s != table))
    {
        return Err("Missing content field definitions or wrong table".into());
    }
    let requested = f.get("--pin").map(|s| s.parse::<i64>()).transpose()?;
    let rows = records(&source, kind, lang, requested)?;
    let mut cache: BTreeMap<String, String> = if let Some(file) = f.get("--cache") {
        let data = read(file)?;
        if data.get("source").is_some() && data["cache"].is_object() {
            if data["locale"] != lang {
                return Err("Translation cache belongs to another language".into());
            }
            serde_json::from_value(data["cache"].clone())?
        } else {
            serde_json::from_value(data)?
        }
    } else {
        BTreeMap::new()
    };
    let snippets: BTreeSet<_> = rows
        .iter()
        .flat_map(|r| {
            if kind == "content" {
                content::fragments(table, &source["kinds"], &r["fields"])
            } else {
                pin::fragments(kind, r)
            }
        })
        .collect();
    for s in snippets {
        if cache.get(&s).is_none_or(|t| t.trim().is_empty()) {
            let value = if f.contains_key("--google") {
                let tr = google(&http, &s, lang).await?;
                tokio::time::sleep(Duration::from_millis(300)).await;
                tr
            } else {
                String::new()
            };
            cache.insert(s.clone(), value);
        }
        if kind == "content"
            && let Some(text) = cache.get_mut(&s)
            && !text.is_empty()
        {
            *text = pin::checked(lang, &s, text).unwrap_or_default();
        }
    }
    let mut errors = vec![];
    let mut prepared = vec![];
    for r in &rows {
        let tr = if kind == "content" {
            content::translate(table,&source["kinds"],&r["fields"],&cache).map(|fields|json!({"key":r["key"],"sourceHash":r["sourceHash"],"locale":lang,"fields":fields}))
        } else {
            pin::translate(kind, r, lang, &cache)
        };
        match tr {
            Ok(v) => prepared.push(v),
            Err(reason) => errors.push(json!({"id":r["id"],"key":r["key"],"reason":reason})),
        }
    }
    println!(
        "{} records, {} prepared, {} need review",
        rows.len(),
        prepared.len(),
        errors.len()
    );
    save(
        out,
        &json!({"kind":kind,"locale":lang,"table":table,"source":source,"cache":cache,"translations":prepared,"review":errors}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origins() {
        for s in [
            "http://www.chronopin.com",
            "https://www.chronopin.com.evil.org",
            "https://example.org",
            "http://localhost:3000/foo",
            "http://name@localhost:3000",
        ] {
            assert!(base(s).is_err());
        }
        assert!(base("http://127.0.0.1:3080").is_ok());
        assert!(online().is_err());
    }
    #[test]
    fn select_pending() {
        let data = json!({"tips":[{"pinId":12,"locales":["es"]},{"pinId":14,"locales":["fr"]}]});
        assert_eq!(records(&data, "tip", "fr", None).unwrap().len(), 1);
        assert!(records(&data, "tip", "fr", Some(12)).unwrap().is_empty());
        assert!(records(&data, "content", "fr", None).is_err());
    }
}
