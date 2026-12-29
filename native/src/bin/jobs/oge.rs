// OGE 278-T reports, extracted with pdftotext -layout.
use super::*;
use chrono::{Datelike, NaiveDate};
use regex::Regex;
const BASE: &str = "https://extapps2.oge.gov/201/Presiden.nsf/";
fn dollars(s: &str) -> Result<i64> {
    Ok(s.trim_start_matches('$').replace(',', "").parse()?)
}
fn parse_report(text: &str) -> Result<(Option<NaiveDate>, Vec<Value>)> {
    let signed = Regex::new(r"(?i)electronically signed on (\d\d/\d\d/\d{4})")?
        .captures(text)
        .map(|c| day(&c[1]).ok_or("Bad signature date"))
        .transpose()?;
    let row = Regex::new(
        r"(?i)^\s*(\d+)\s{2,}(.+?)\s{2,}(Purchase|Sale \(Partial\)|Sale|Exchange|See Endnote)\s+(\d\d/\d\d/\d{4})\s+(?:Yes|No)(?:\s+(?:Over\s+)?(\$[\d,]+)(?:\s*(-)\s*(\$[\d,]+)?)?)?\s*$",
    )?;
    let numbered = Regex::new(r"^\s*\d+\s{2,}\S")?;
    let looks = Regex::new(r"(?i)\$\s?\d|\b(Purchase|Sale|Exchange|See Endnote)\b")?;
    let skip = Regex::new(
        r"^\s*(#\s+DESCRIPTION|RECEIVED OVER|30 DAYS AGO|.*- Page \d+\s*$|Transactions\s*$)",
    )?;
    let upper = Regex::new(r"(\$[\d,]+)\s*$")?;
    let ticker = Regex::new(r"\(([A-Z][A-Z0-9.\-]{0,9})\)$")?;
    let end = Regex::new(r"(?i)\s*See Endnote$")?;
    let head = Regex::new(r"^\s*Transactions\s+(\d+)\s{2,}(\S.*)$")?;
    let mut trades: Vec<Value> = vec![];
    let (mut open, mut wrap, mut notes) = (false, false, false);
    let mut swaps = BTreeMap::<String, usize>::new();
    let mut note = None::<usize>;
    for l in text.lines() {
        if l.trim() == "Endnotes" {
            notes = true;
            continue;
        }
        if notes {
            if let Some(c) = head.captures(l) {
                note = swaps.get(&c[1]).copied();
                if let Some(i) = note {
                    trades[i]["note"] = json!(c[2].trim());
                }
            } else if skip.is_match(l) || l.trim_start().starts_with("Summary of Contents") {
                note = None;
            } else if !l.trim().is_empty() {
                if l.starts_with("                    ") {
                    if let Some(i) = note {
                        trades[i]["note"] = json!(format!(
                            "{} {}",
                            trades[i]["note"].as_str().unwrap_or(""),
                            l.trim()
                        ));
                    }
                } else {
                    note = None;
                }
            }
            continue;
        }
        if let Some(c) = row.captures(l) {
            if open {
                return Err("Missing upper amount".into());
            }
            let kind = match c[3].to_ascii_lowercase().as_str() {
                "purchase" => "purchase",
                "sale" => "sale",
                "sale (partial)" => "partial",
                "exchange" => "exchange",
                _ => {
                    swaps.insert(c[1].to_string(), trades.len());
                    "other"
                }
            };
            let low = c.get(5).map(|m| dollars(m.as_str())).transpose()?;
            let high = c.get(7).map(|m| dollars(m.as_str())).transpose()?;
            if low.is_none() != (kind == "other") {
                return Err("Unexpected transaction amount".into());
            }
            open = c.get(6).is_some() && high.is_none();
            let mut date = day(&c[4]).ok_or("Bad trade date")?;
            if let Some(file) = signed.filter(|d| date > *d) {
                date = [file.year(), file.year() - 1]
                    .into_iter()
                    .filter_map(|y| date.with_year(y))
                    .find(|d| *d <= file)
                    .ok_or("Invalid corrected trade date")?;
            }
            trades.push(json!({"owner":"self","asset":c[2].trim(),"txType":kind,"txDate":date,"amountLow":low,"amountHigh":high,"assetType":null,"notifiedDate":null,"note":null}));
            wrap = true;
        } else if numbered.is_match(l) {
            if looks.is_match(l) {
                return Err("Incomplete OGE transaction report".into());
            }
            wrap = false;
        } else if let Some(current) = trades.last_mut() {
            if skip.is_match(l) {
                continue;
            }
            if l.trim().is_empty() {
                wrap = false;
                continue;
            }
            let mut extra = l;
            if open && let Some(m) = upper.find(l) {
                current["amountHigh"] = json!(dollars(m.as_str().trim())?);
                open = false;
                extra = &l[..m.start()];
            }
            if wrap && extra.starts_with("    ") && !extra.trim().is_empty() {
                current["asset"] = json!(format!(
                    "{} {}",
                    current["asset"].as_str().unwrap_or(""),
                    extra.trim()
                ));
            }
        }
    }
    if open || trades.is_empty() {
        return Err("Incomplete OGE transaction report".into());
    }
    for t in &mut trades {
        let asset = t["asset"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let asset = end.replace(&asset, "");
        if asset.is_empty() {
            return Err("Empty OGE asset".into());
        }
        t["ticker"] = json!(ticker.captures(&asset).map(|c| c[1].to_owned()));
        t["asset"] = json!(asset);
        if let Some(n) = t["note"].as_str() {
            t["note"] = json!(n.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    Ok((signed, trades))
}

fn report_url(html: &str) -> Option<(String, String)> {
    let doc = scraper::Html::parse_fragment(html);
    let links = scraper::Selector::parse("a[href]").ok()?;
    let base = url::Url::parse(BASE).ok()?;
    let path = Regex::new(
        r"(?i)^/201/Presiden\.nsf/PAS\+Index/([a-f0-9]{32})/\$FILE/[^/]*278[-_ ]?T\.pdf$",
    )
    .ok()?;
    for a in doc.select(&links) {
        let url = base.join(a.value().attr("href")?).ok()?;
        if url.origin() != base.origin() || !url.username().is_empty() || url.password().is_some() {
            continue;
        }
        let decoded = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .ok()?;
        if let Some(m) = path.captures(&decoded) {
            return Some((m[1].to_ascii_uppercase(), url.to_string()));
        }
    }
    None
}
fn fits(name: &str, index: &str) -> bool {
    let Some((last, given)) = index.split_once(',') else {
        return false;
    };
    let last = fold(last);
    !last.is_empty()
        && fold(name).ends_with(&format!(" {last}"))
        && fold(given)
            .split_whitespace()
            .any(|g| matches_name(name, g, &last))
}
pub(super) async fn build(db: &Client, f: &Flags) -> Result<Vec<Value>> {
    let dir = f.get("fixtures").map(String::as_str);
    let limit = f
        .get("limit")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(usize::MAX);
    let people=db.query(r#"SELECT id,name,"bioguideId" FROM "Person" WHERE role IN ('president','vice-president','cabinet','other')"#,&[]).await?;
    let surnames = people
        .iter()
        .filter_map(|p| {
            fold(p.get(1))
                .split_whitespace()
                .next_back()
                .map(str::to_owned)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let mut entries = vec![];
    if let Some(dir) = dir {
        entries.push(serde_json::from_reader::<_, Value>(fs::File::open(
            Path::new(dir).join("pas.json"),
        )?)?);
    } else {
        for last in surnames {
            let data =
                house::download(&format!("{BASE}API.xsp/v3/rest?search%5Bvalue%5D={last}")).await?;
            entries.push(serde_json::from_slice(&data)?);
        }
    }
    let mut out = vec![];
    let mut seen = BTreeMap::new();
    for response in entries {
        for e in response["data"].as_array().ok_or("Invalid PAS index")? {
            let Some((id, url)) = report_url(e["type"].as_str().unwrap_or("")) else {
                continue;
            };
            let name = e["name"].as_str().unwrap_or("");
            let hits = people
                .iter()
                .filter(|p| fits(p.get(1), name))
                .collect::<Vec<_>>();
            let [person] = hits.as_slice() else {
                eprintln!("Unmatched or ambiguous OGE filing {id}");
                continue;
            };
            let key = person.get::<_, i32>(0);
            let bio = person.get::<_, Option<&str>>(2);
            if let Some(previous) = seen.insert(id.clone(), key) {
                if previous != key {
                    return Err("Conflicting OGE report ownership".into());
                }
                continue;
            }
            if out.len() >= limit {
                continue;
            }
            if !f.contains_key("replace")&&!f.contains_key("prod")&&db.query_opt(r#"SELECT 1 FROM "PersonTrade" WHERE chamber='executive' AND "filingId"=$1 AND "personId"=$2 LIMIT 1"#,&[&id,&key]).await?.is_some(){continue}
            let raw = house::report(dir, &id, &url).await?;
            let (signed, trades) = parse_report(&raw).map_err(|err| format!("OGE {id}: {err}"))?;
            let filed = signed
                .or_else(|| e["docDate"].as_str()?.get(..10)?.parse().ok())
                .ok_or("Missing OGE filing date")?;
            out.push(json!({"personId":(!f.contains_key("prod")).then_some(key),"bioguideId":bio,"chamber":"executive","filingId":id,"sourceUrl":url,"filedDate":filed,"trades":trades}));
        }
    }
    Ok(out)
}
#[test]
fn signed_wraps_and_swaps() {
    let report = "electronically signed on 01/03/2026\n 1    School district  Sale (Partial)  12/31/2226  No  $1,001 -\n      GO BDS         $15,000\n2    Alpha (ABC)  Exchange  01/01/2026 Yes Over $50,000\n3   Contract    See Endnote    01/02/2026 No\n       description\nEndnotes\nTransactions   3    return\n                      on index";
    let (date, items) = parse_report(report).unwrap();
    assert_eq!(date, day("01/03/2026"));
    assert_eq!(items[0]["asset"], "School district GO BDS");
    assert_eq!(items[0]["txType"], "partial");
    assert_eq!(items[0]["amountHigh"], 15000);
    assert_eq!(items[0]["txDate"], "2025-12-31");
    assert_eq!(items[1]["ticker"], "ABC");
    assert_eq!(items[1]["amountLow"], 50000);
    assert_eq!(items[2]["note"], "return on index");
    assert_eq!(items[2]["asset"], "Contract description");
}
#[test]
fn refuse_partial() {
    let row = "1   Foo    Purchase  01/02/2026 No $1,000";
    assert!(parse_report(row).is_ok());
    assert!(parse_report(&format!("{row}\n 2   Bad scan Purchase Yos $12")).is_err());
    assert!(parse_report(&format!("{row} -")).is_err());
}
#[test]
fn pas_only() {
    let link = "<a href='https://extapps2.oge.gov/201/Presiden.nsf/PAS+Index/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/$FILE/Test-278%20T.pdf?q=1'>Report</a>";
    assert_eq!(report_url(link).unwrap().0, "A".repeat(32));
    assert!(report_url(&link.replace("oge.gov", "example.com")).is_none());
    assert!(report_url(&link.replace("278%20T", "278ANNU")).is_none());
    assert!(fits("Scott Test", "Test, Eric Scott"));
    assert!(!fits("Scott Contest", "Test, Scott"));
}
