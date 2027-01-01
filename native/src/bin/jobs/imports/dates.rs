use super::*;
use crate::remote_media as remote;
use chrono::{NaiveDate, Utc};
use scraper::{ElementRef, Html, Selector};
use unicode_normalization::UnicodeNormalization;

fn normalize(text: &str) -> String {
    text.nfkc()
        .collect::<String>()
        .replace(['‘', '’'], "'")
        .replace(['“', '”'], "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn collect(v: &Value, dates: &mut Vec<Value>) {
    if let Some(items) = v.as_array() {
        for item in items {
            collect(item, dates);
        }
        return;
    }
    if let Some(graph) = v.get("@graph") {
        collect(graph, dates);
    }
    let types = &v["@type"];
    if types
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(types))
        .iter()
        .any(|k| {
            matches!(
                k.as_str(),
                Some(
                    "NewsArticle"
                        | "Article"
                        | "BlogPosting"
                        | "Review"
                        | "TechArticle"
                        | "ReportageNewsArticle"
                )
            )
        })
        && v["datePublished"].is_string()
    {
        dates.push(json!({"value":v["datePublished"],"evidence":json!({"@type":types,"headline":v.get("headline").unwrap_or(&v["name"]),"datePublished":v["datePublished"],"url":v.get("url").unwrap_or(&v["mainEntityOfPage"])}).to_string()}));
    }
}
fn day(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    let s = raw.get(..10)?;
    if s < "1800-01-01"
        || raw[10..]
            .chars()
            .next()
            .is_some_and(|c| c != 'T' && !c.is_whitespace())
    {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .filter(|d| *d <= today && d.to_string() == s)
}
fn report(html: &str, targets: &[Value], today: NaiveDate) -> Value {
    let doc = Html::parse_document(html);
    let mut dates = vec![];
    let mut title = String::new();
    for el in doc.select(&Selector::parse("meta,script[type='application/ld+json']").unwrap()) {
        if el.value().name() == "script" {
            if let Ok(v) = serde_json::from_str(&el.inner_html()) {
                collect(&v, &mut dates);
            }
        } else if let Some(content) = el.attr("content") {
            if el.attr("property") == Some("og:title") {
                title = content.to_owned();
            }
            if ["name", "property", "itemprop"]
                .iter()
                .any(|a| matches!(el.attr(a), Some("datePublished" | "article:published_time")))
            {
                dates.push(json!({"value":content,"evidence":el.html()}));
            }
        }
    }
    let body = normalize(
        &doc.root_element()
            .descendants()
            .filter_map(|n| {
                let text = n.value().as_text()?;
                (!n.ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(|el| matches!(el.value().name(), "script" | "style" | "noscript")))
                .then_some(text.text.as_ref())
            })
            .collect::<Vec<&str>>()
            .join(" "),
    );
    let days = dates
        .iter()
        .filter_map(|v| day(v["value"].as_str()?, today))
        .collect::<BTreeSet<_>>();
    let matches=targets.iter().map(|r|{
 let q=normalize(r["review"]["quote"].as_str().unwrap_or(""));
 json!({"table":r["table"],"pinId":r["pinId"],"quoteMatches":!q.is_empty()&&!q.to_lowercase().starts_with("paraphrase:")&&body.contains(&q)})
 }).collect::<Vec<_>>();
    json!({"dates":dates,"title":title,"matches":matches,"publishedDate":if days.len()==1{days.first()}else{None},"reason":match days.len(){1=>None,0=>Some("No valid explicit publication date"),_=>Some("Conflicting publication dates")}})
}
pub(crate) async fn run(args: &[String]) -> Result<()> {
    let f = parse(args, &[], &["audit", "output"])?;
    let audit = read(Path::new(f.get("audit").ok_or("Use --audit")?))?;
    let file = fs::File::create_new(f.get("output").ok_or("Use --output")?)?;
    let mut targets: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for t in audit["tables"].as_array().ok_or("Invalid audit")? {
        for mut r in t["undated"]
            .as_array()
            .ok_or("Missing undated array")?
            .clone()
        {
            let Some(url) = r["review"]["url"].as_str().map(str::to_owned) else {
                continue;
            };
            if remote::address(&url)
                .is_ok_and(|u| u.host_str().is_some_and(|h| h.contains("michelin")))
            {
                continue;
            }
            r["table"] = t["table"].clone();
            targets.entry(url).or_default().push(r);
        }
    }
    let today = Utc::now()
        .with_timezone(&chrono_tz::America::Los_Angeles)
        .date_naive();
    let count: usize = targets.values().map(Vec::len).sum();
    let mut pages = json!({});
    for (url, rows) in targets {
        let mut entry = json!({"reason":"Page could not be opened"});
        if let Ok(u) = remote::address(&url)
            && let Ok((final_url, data)) = remote::bounded(u, 4 * 1024 * 1024).await
        {
            entry = report(&String::from_utf8_lossy(&data), &rows, today);
            entry["finalUrl"] = json!(final_url.as_str());
        }
        pages[&url] = entry;
    }
    serde_json::to_writer_pretty(
        file,
        &json!({"checkedAt":Utc::now(),"targets":count,"pages":pages}),
    )?;
    println!("{count} undated reviews");
    Ok(())
}
#[test]
fn explicit_dates_only() {
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let html = r#"<meta itemprop="dateModified" content="2024-11-11"><script type="application/ld+json">{"@graph":[{"@type":["Article"],"datePublished":"2024-02-29T10:00Z"}]}</script><p>It’s delicious.</p>"#;
    let r = report(
        html,
        &[
            json!({"review":{"quote":"It's delicious."}}),
            json!({"review":{"quote":"Article"}}),
        ],
        today,
    );
    assert_eq!(r["publishedDate"], "2024-02-29");
    assert_eq!(r["matches"][0]["quoteMatches"], true);
    assert_eq!(r["matches"][1]["quoteMatches"], false);
    assert!(
        report(
            &format!("{html}<meta property='article:published_time' content='2024-03-01'>"),
            &[],
            today
        )["publishedDate"]
            .is_null()
    );
    for bad in ["0001-01-01", "2025-02-29", "2024-02-29oops", "2026-01-02"] {
        assert!(day(bad, today).is_none())
    }
}
