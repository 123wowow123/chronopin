use super::*;
use regex::Regex;
use std::{sync::LazyLock, time::Duration};
use tokio_postgres::Row;
use url::Url;

const WIKI: &str = "https://en.wikipedia.org/w/api.php?action=query&format=json&formatversion=2";
const LANGUAGES: &str = "zh|zh-hans|zh-hant|zh-cn|zh-tw|zh-hk|ja|ko|hi|ar|th|ru";
fn names(entity: &Value) -> Vec<String> {
    static QUAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s*[(（][^)）]*[)）]\s*$").unwrap());
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\s*(?:股份有限公司|有限公司|公司|集团|集團|株式会社|グループ|그룹)$").unwrap()
    });
    static PREFIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:株式会社|شركة|บริษัท)\s*").unwrap());
    static FOREIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\pL&&\P{Latin}]").unwrap());
    static SHORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{Han}\p{Thai}\p{Hiragana}\p{Katakana}\p{Hangul}]").unwrap()
    });
    let mut out = vec![];
    for lang in LANGUAGES.split('|') {
        for entry in std::iter::once(&entity["labels"][lang])
            .chain(entity["aliases"][lang].as_array().into_iter().flatten())
        {
            let full = QUAL.replace(entry["value"].as_str().unwrap_or_default(), "");
            let short = SUFFIX.replace(full.trim(), "");
            let bare = PREFIX.replace(&short, "");
            for candidate in [full.trim(), bare.trim()] {
                if FOREIGN.is_match(candidate)
                    && candidate.chars().count() >= if SHORT.is_match(candidate) { 2 } else { 3 }
                    && !out.iter().any(|s| s == candidate)
                {
                    out.push(candidate.to_owned())
                }
            }
        }
    }
    out
}
fn description(text: &str) -> Option<String> {
    static PRON: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s*\([^()]*(?:/[^()]*/|ˈ|listen)[^()]*\)").unwrap());
    let text = PRON
        .replace_all(text, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    let mut ends = vec![];
    for (pos, _) in text.match_indices(' ') {
        let word = text[..pos].split(' ').next_back().unwrap();
        if word.ends_with(['.', '?', '!'])
            && !matches!(
                word,
                "Inc."
                    | "Corp."
                    | "Ltd."
                    | "Co."
                    | "St."
                    | "Dr."
                    | "Mr."
                    | "Mrs."
                    | "U.S."
                    | "U.K."
                    | "e.g."
                    | "i.e."
            )
        {
            ends.push(pos);
            if ends.len() == 2 {
                break;
            }
        }
    }
    ends.push(text.len());
    let first = &text[..ends[0]];
    if first.chars().count() > 300 {
        let cut = first.chars().take(299).collect::<String>();
        return Some(format!(
            "{}…",
            cut.rsplit_once(' ')
                .map_or(cut.as_str(), |p| p.0)
                .trim_end_matches([',', ';', ':', '.'])
        ));
    }
    Some(
        ends.get(1)
            .map(|&i| &text[..i])
            .filter(|s| s.chars().count() <= 300)
            .unwrap_or(first)
            .to_owned(),
    )
}
fn market_cap(v: &Value) -> Option<i64> {
    v.pointer("/data/summaryData/MarketCap/value")?
        .as_str()?
        .trim()
        .replace(['$', ','], "")
        .parse()
        .ok()
        .filter(|&n| n > 0)
}
fn claim_value<'a>(entity: &'a Value, key: &str) -> Option<&'a Value> {
    let mut claims = entity["claims"][key]
        .as_array()?
        .iter()
        .filter(|v| v["rank"] != "deprecated" && !v["mainsnak"]["datavalue"]["value"].is_null());
    let hit = claims
        .clone()
        .find(|c| c["rank"] == "preferred")
        .or_else(|| claims.clone().rfind(|c| c["qualifiers"]["P582"].is_null()))
        .or_else(|| claims.next_back())?;
    Some(&hit["mainsnak"]["datavalue"]["value"])
}
fn claim<'a>(entity: &'a Value, key: &str) -> Option<&'a str> {
    claim_value(entity, key)?.as_str()
}
fn icon(site: &str) -> Option<String> {
    let url = Url::parse(site).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some(format!(
        "https://www.google.com/s2/favicons?domain={}&sz=64",
        url.domain()?.trim_start_matches("www.")
    ))
}
fn commons(v: &Value) -> Option<String> {
    let w = v["thumbwidth"].as_f64()?;
    let h = v["thumbheight"].as_f64()?;
    let mut url = Url::parse(v["thumburl"].as_str()?).ok()?;
    if w <= 0.
        || h <= 0.
        || w > h * 2.
        || h > w * 2.
        || url.scheme() != "https"
        || url.host_str() != Some("upload.wikimedia.org")
    {
        return None;
    }
    url.set_query(None);
    Some(url.into())
}
fn title<'a>(name: &str, resp: &'a Value) -> Option<&'a str> {
    static QUAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(company|corporation|studio|studios|developer|publisher|manufacturer|brand|startup|laboratory|firm|conglomerate|network|airline|retailer|inc|ltd)\b").unwrap()
    });
    let plain = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let key = plain(name);
    let hits = resp["query"]["search"]
        .as_array()?
        .iter()
        .filter_map(|h| h["title"].as_str());
    hits.clone().find(|t| plain(t) == key).or_else(|| {
        hits.into_iter().find(|t| {
            t.strip_suffix(')')
                .and_then(|s| s.rsplit_once('('))
                .is_some_and(|(base, q)| plain(base) == key && QUAL.is_match(q))
        })
    })
}
async fn get(client: &reqwest::Client, url: &str, pairs: &[(&str, &str)]) -> Result<Value> {
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut res = client
        .get(url)
        .query(pairs)
        .send()
        .await?
        .error_for_status()?;
    let mut data = vec![];
    while let Some(chunk) = res.chunk().await? {
        if data.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err("Provider response too large".into());
        }
        data.extend_from_slice(&chunk)
    }
    let v: Value = serde_json::from_slice(&data)?;
    if !v.is_object() || !v["error"].is_null() {
        return Err("Provider returned an error".into());
    }
    Ok(v)
}
async fn fetch(client: &reqwest::Client, cmd: &str, row: &Row) -> Result<Value> {
    if cmd == "companies:marketcap" {
        let symbol: &str = row.get(4);
        if symbol.is_empty()
            || !symbol
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c))
            || !symbol.chars().any(|c| c.is_ascii_alphanumeric())
        {
            return Err("Bad ticker".into());
        }
        let data = get(
            client,
            &format!("https://api.nasdaq.com/api/quote/{symbol}/summary?assetclass=stocks"),
            &[],
        )
        .await?;
        if data["data"].is_null() {
            return Err("No Nasdaq quote".into());
        }
        return Ok(json!({"marketCap":data}));
    }
    let mut t = row
        .get::<_, Option<&str>>(2)
        .and_then(|s| Url::parse(s).ok())
        .and_then(|u| {
            u.path().strip_prefix("/wiki/").map(|s| {
                percent_encoding::percent_decode_str(s)
                    .decode_utf8_lossy()
                    .replace('_', " ")
            })
        });
    if t.is_none() && cmd != "companies:local-names" {
        let name: &str = row.get(1);
        let search = get(
            client,
            WIKI,
            &[("list", "search"), ("srlimit", "5"), ("srsearch", name)],
        )
        .await?;
        if !search["query"]["search"].is_array() {
            return Err("No Wikipedia search data".into());
        }
        t = title(name, &search).map(String::from);
    }
    let Some(t) = t else {
        return Ok(json!({"wiki":null,"entity":null}));
    };
    let resp = get(
        client,
        WIKI,
        &[
            ("titles", &t),
            ("prop", "extracts|pageprops"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("redirects", "1"),
        ],
    )
    .await?;
    let page = resp
        .pointer("/query/pages/0")
        .ok_or("No Wikipedia response")?;
    if page.get("missing").is_some() || page["pageprops"].get("disambiguation").is_some() {
        return Ok(json!({"wiki":null,"entity":null}));
    }
    let mut result = json!({"wiki":page,"entity":null});
    if cmd == "companies:describe" {
        return Ok(result);
    }
    if let Some(qid) = page["pageprops"]["wikibase_item"].as_str() {
        let props = if matches!(cmd, "companies:logos" | "companies:parents") {
            "claims"
        } else {
            "labels|aliases"
        };
        let resp = get(
            client,
            "https://www.wikidata.org/w/api.php?action=wbgetentities&format=json",
            &[("props", props), ("languages", LANGUAGES), ("ids", qid)],
        )
        .await?;
        result["entity"] = resp["entities"]
            .get(qid)
            .ok_or("Missing Wikidata entity")?
            .clone();
        if cmd == "companies:logos"
            && let Some(file) = claim(&result["entity"], "P154")
        {
            let resp=get(client,"https://commons.wikimedia.org/w/api.php?action=query&format=json&formatversion=2&prop=imageinfo&iiprop=url&iiurlwidth=64",&[("titles",&format!("File:{file}"))]).await?;
            result["image"] = resp["query"]["pages"][0]["imageinfo"][0].clone();
        }
    }
    Ok(result)
}
async fn apply(db: &Client, row: &Row, cmd: &str, v: &Value) -> Result<()> {
    let id: i32 = row.get(0);
    let wiki = v["wiki"]["title"].as_str().map(|s| {
        let mut url = Url::parse("https://en.wikipedia.org/wiki/").unwrap();
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .push(&s.replace(' ', "_"));
        url.to_string()
    });
    match cmd {
        "companies:marketcap" => {
            let data = v
                .get("marketCap")
                .filter(|d| d["data"].is_object())
                .ok_or("Missing marketCap data")?;
            let cap = market_cap(data);
            db.execute(r#"UPDATE "Company" SET "marketCap"=coalesce($2,"marketCap"),"utcMarketCapCheckedDateTime"=now() WHERE id=$1 AND "tickerSymbol"=$3"#,&[&id,&cap,&row.get::<_,&str>(4)]).await?;
        }
        "companies:local-names" => {
            let local = names(v.get("entity").ok_or("Missing entity")?);
            db.execute(r#"UPDATE "Company" SET "localNames"=$2,"utcLocalNamesCheckedDateTime"=now() WHERE id=$1"#,&[&id,&local]).await?;
        }
        "companies:describe" => {
            let text = v.get("wiki").ok_or("Missing wiki page")?["extract"]
                .as_str()
                .and_then(description);
            db.execute(r#"UPDATE "Company" SET "description"=coalesce($2,"description"),"wikiUrl"=coalesce("wikiUrl",$3),"utcDescriptionCheckedDateTime"=now(),"utcUpdatedDateTime"=now() WHERE id=$1"#,&[&id,&text,&wiki]).await?;
        }
        "companies:logos" => {
            let site = row
                .get::<_, Option<&str>>(3)
                .or_else(|| claim(v.get("entity")?, "P856"))
                .filter(|s| icon(s).is_some());
            let logo = site.and_then(icon).or_else(|| commons(&v["image"]));
            db.execute(r#"UPDATE "Company" SET "websiteUrl"=coalesce("websiteUrl",$2),"logoUrl"=coalesce($3,"logoUrl"),"wikiUrl"=coalesce("wikiUrl",$4),"utcLogoCheckedDateTime"=now(),"utcUpdatedDateTime"=now() WHERE id=$1"#,&[&id,&site,&logo,&wiki]).await?;
        }
        _ => unreachable!(),
    }
    Ok(())
}
pub(super) async fn run(db: &Client, cmd: &str, args: &[String]) -> Result<()> {
    let opts = parse(args, &["all", "dry-run"], &["id", "file"])?;
    let id = opts.get("id").map(|s| s.parse::<i32>()).transpose()?;
    let all = opts.contains_key("all");
    let filter = match cmd {
        "companies:logos" => r#"($2 OR "utcLogoCheckedDateTime" IS NULL)"#,
        "companies:describe" => r#"($2 OR "utcDescriptionCheckedDateTime" IS NULL)"#,
        "companies:local-names" => r#"($2 OR "utcLocalNamesCheckedDateTime" IS NULL)"#,
        "companies:marketcap" => {
            r#""tickerSymbol" IS NOT NULL AND ($2 OR "utcMarketCapCheckedDateTime" IS NULL OR "utcMarketCapCheckedDateTime"<=now()-interval '168 hours')"#
        }
        _ => unreachable!(),
    };
    let rows=db.query(&format!(r#"SELECT id,name::text,"wikiUrl","websiteUrl","tickerSymbol" FROM "Company" WHERE ($1::int IS NULL OR id=$1) AND {filter} ORDER BY id"#),&[&id,&all]).await?;
    if opts.contains_key("dry-run") || rows.is_empty() {
        println!("{} companies selected", rows.len());
        return Ok(());
    }
    let captured = opts
        .get("file")
        .map(|s| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(s)?)?) })
        .transpose()?;
    if captured.is_none() && env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Supply --file in offline mode".into());
    }
    let client = reqwest::Client::builder()
        .user_agent("Chronopin/1.0 (https://www.chronopin.com)")
        .timeout(Duration::from_secs(20))
        .build()?;
    let mut done = 0;
    let mut errors = 0;
    for row in rows {
        let id = row.get::<_, i32>(0);
        let v = if let Some(input) = &captured {
            let Some(v) = input.get(id.to_string()) else {
                continue;
            };
            if !v.is_object() {
                return Err(format!("Invalid input for company {id}").into());
            }
            v.clone()
        } else {
            match fetch(&client, cmd, &row).await {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{id}: {e}");
                    errors += 1;
                    continue;
                }
            }
        };
        apply(db, &row, cmd, &v).await?;
        done += 1;
    }
    println!("{done} companies checked");
    if errors > 0 {
        return Err(format!("{errors} requests failed, rerun to retry").into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps() {
        for (value, expected) in [
            ("$8,001,520", Some(8001520)),
            ("0", None),
            ("N/A", None),
            ("-200", None),
        ] {
            assert_eq!(
                market_cap(&json!({"data":{"summaryData":{"MarketCap":{"value":value}}}})),
                expected
            )
        }
    }
    #[test]
    fn aliases() {
        let e = json!({"labels":{"zh":{"value":"苹果公司（美国）"},"ar":{"value":"شركة أبل"},"ja":{"value":"Apple"}},"aliases":{"zh":[{"value":"苹果"},{"value":"果"}]}});
        assert_eq!(names(&e), ["苹果公司", "苹果", "شركة أبل", "أبل"])
    }
    #[test]
    fn intros() {
        assert_eq!(
            description("A (/a/) Inc. makes pies. It sells them. More.").unwrap(),
            "A Inc. makes pies. It sells them."
        );
        assert_eq!(description(&"界".repeat(306)).unwrap().chars().count(), 300);
        assert_eq!(description("  "), None)
    }
    #[test]
    fn logos() {
        let e = json!({"claims":{"P856":[{"mainsnak":{"datavalue":{"value":"one"}}},{"mainsnak":{"datavalue":{"value":"two"}},"qualifiers":{"P582":[]}}]}});
        assert_eq!(claim(&e, "P856"), Some("one"));
        assert!(icon("javascript:alert(1)").is_none());
        assert!(commons(&json!({"thumbheight":20,"thumbwidth":64,"thumburl":"https://upload.wikimedia.org/x"})).is_none())
    }
    #[test]
    fn exact_search() {
        let v = json!({"query":{"search":[{"title":"Pineapple"},{"title":"Apple (food)"},{"title":"Apple (company)"}]}});
        assert_eq!(title("apple", &v), Some("Apple (company)"));
        assert_eq!(title("Pine", &v), None)
    }
}

#[path = "company_jobs.rs"]
pub(super) mod directory;
#[path = "pictures.rs"]
pub(super) mod pictures;
