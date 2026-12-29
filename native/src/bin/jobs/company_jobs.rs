use super::*;
use crate::remote_admin::Admin;
use scraper::{Html, Selector};
use std::collections::BTreeSet;
#[path = "../../admin/company_values.rs"]
mod values;
fn db_error(e: tokio_postgres::Error) -> axum::http::StatusCode {
    eprintln!("{e}");
    axum::http::StatusCode::SERVICE_UNAVAILABLE
}
async fn parent(client: &reqwest::Client, row: &Row) -> Result<Option<Value>> {
    let Some(url) = row.get::<_, Option<&str>>(2) else {
        return Ok(None);
    };
    if !url.contains("/wiki/") {
        return Ok(None);
    }
    let source = fetch(client, "companies:parents", row).await?;
    if !source["entity"].is_object() {
        return Ok(None);
    }
    let Some(id) = claim_value(&source["entity"], "P749").and_then(|v| v["id"].as_str()) else {
        return Ok(Some(json!({"parent":null})));
    };
    let reply=get(client,"https://www.wikidata.org/w/api.php?action=wbgetentities&format=json&props=labels|sitelinks&languages=en&sitefilter=enwiki",&[("ids",id)]).await?;
    let entity = &reply["entities"][id];
    let Some(name) = entity["labels"]["en"]["value"].as_str() else {
        return Ok(None);
    };
    let wiki = entity["sitelinks"]["enwiki"]["title"]
        .as_str()
        .map(|s| format!("https://en.wikipedia.org/wiki/{}", s.replace(' ', "_")));
    Ok(Some(json!({"parent":name,"wikiUrl":wiki})))
}
fn same_company(brand: &str, registry: &str) -> bool {
    if matches!(brand, "SpaceX" | "Google") {
        return true;
    }
    let words = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| {
                !matches!(
                    *w,
                    "" | "inc"
                        | "incorporated"
                        | "corp"
                        | "corporation"
                        | "co"
                        | "company"
                        | "ltd"
                        | "limited"
                        | "plc"
                        | "llc"
                        | "holdings"
                        | "brands"
                        | "sa"
                        | "nv"
                        | "ag"
                        | "se"
                        | "the"
                )
            })
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let (mut a, mut b) = (words(brand), words(registry));
    let ours = a.join("");
    if ours.is_empty() || b.is_empty() {
        return false;
    }
    let initials = b
        .iter()
        .filter_map(|s| s.chars().next())
        .collect::<String>();
    let full = b.join("");
    if ours == full || ours == initials || full.starts_with(&ours) && b.len() <= a.len() + 1 {
        return true;
    }
    a.sort();
    b.sort();
    a == b
}
fn dollars(s: &str) -> Option<u64> {
    let clean = s.replace(['$', ',', ' '], "");
    let amount = clean.parse::<u64>().ok()?;
    (amount < 1_000_000_000_000).then_some(amount)
}
fn parse_proxy(html: &str, url: &str) -> Vec<Value> {
    let doc = Html::parse_document(html);
    let table = Selector::parse("table").unwrap();
    let tr = Selector::parse("tr").unwrap();
    let cell = Selector::parse("td, th").unwrap();
    let mut found = vec![];
    let mut seen = BTreeSet::new();
    for t in doc.select(&table) {
        let rows = t
            .select(&tr)
            .take(500)
            .map(|r| {
                r.select(&cell)
                    .map(|c| {
                        c.text()
                            .flat_map(str::split_whitespace)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .filter(|s| !matches!(s.as_str(), "" | "$"))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let Some((i, header)) = rows.iter().take(12).enumerate().find(|(_, row)| {
            let text = row.join(" ").to_lowercase();
            ["name", "year", "salary", "total"]
                .iter()
                .all(|w| text.contains(w))
        }) else {
            continue;
        };
        let col = |s: &str| header.iter().position(|v| v.to_lowercase().contains(s));
        let (Some(y), Some(s), Some(total)) = (col("year"), col("salary"), col("total")) else {
            continue;
        };
        if y == 0 || s <= y || total <= s {
            continue;
        }
        for row in &rows[i + 1..] {
            if row.len() != header.len() {
                continue;
            }
            let Ok(year) = row[y].parse::<i32>() else {
                continue;
            };
            if !(1991..2100).contains(&year) {
                continue;
            }
            let (name, title) = if y >= 2 {
                (&*row[0], &*row[1])
            } else {
                let Some(pair) = row[0].split_once(", ").or_else(|| row[0].split_once(" — "))
                else {
                    continue;
                };
                pair
            };
            let Some(pay) = dollars(&row[total]) else {
                continue;
            };
            let salary = dollars(&row[s]);
            if name.split_whitespace().count() < 2
                || title.len() < 3
                || pay == 0
                || salary.is_some_and(|n| n > pay)
                || !seen.insert(name.to_lowercase())
            {
                continue;
            }
            found.push(json!({"name":name,"title":title,"salary":salary,"totalCompensation":pay,"currency":"USD","origin":"sec","fiscalYear":year,"sourceUrl":url}));
        }
        if !found.is_empty() {
            break;
        }
    }
    found
}
async fn inspect(
    client: &reqwest::Client,
    listing: &Value,
    name: &str,
    ticker: &str,
) -> Result<Option<Value>> {
    let Some(entry) = listing.as_object().and_then(|map| {
        map.values().find(|e| {
            e["ticker"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case(ticker))
        })
    }) else {
        return Ok(None);
    };
    if !same_company(name, entry["title"].as_str().unwrap_or("")) {
        return Ok(None);
    }
    let cik = entry["cik_str"].as_u64().ok_or("No SEC identifier")?;
    let sub = get(
        client,
        &format!("https://data.sec.gov/submissions/CIK{cik:010}.json"),
        &[],
    )
    .await?;
    let recent = &sub["filings"]["recent"];
    let Some(i) = recent["form"]
        .as_array()
        .and_then(|a| a.iter().position(|s| s == "DEF 14A"))
    else {
        return Ok(None);
    };
    let acc = recent["accessionNumber"][i]
        .as_str()
        .ok_or("No accession")?
        .replace('-', "");
    let file = recent["primaryDocument"][i]
        .as_str()
        .ok_or("No proxy document")?;
    if !acc.bytes().all(|b| b.is_ascii_digit())
        || file.contains(['/', ':', '?', '#'])
        || !file.to_lowercase().ends_with(".htm") && !file.to_lowercase().ends_with(".html")
    {
        return Err("Unexpected proxy document".into());
    }
    let url = format!("https://www.sec.gov/Archives/edgar/data/{cik}/{acc}/{file}");
    let mut res = client.get(&url).send().await?.error_for_status()?;
    let mut html = vec![];
    while let Some(block) = res.chunk().await? {
        if html.len() + block.len() > 32 * 1024 * 1024 {
            return Err("SEC proxy document too large".into());
        }
        html.extend_from_slice(&block);
    }
    let leaders = parse_proxy(&String::from_utf8_lossy(&html), &url);
    Ok((!leaders.is_empty()).then(|| json!(leaders)))
}
fn options(args: &[String]) -> Result<(Flags, Vec<Value>)> {
    let mut inputs = vec![];
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--set" || flag.starts_with("--set=") {
            let pair = if let Some(pair) = flag.strip_prefix("--set=") {
                pair
            } else {
                it.next().ok_or("Missing company pair")?
            };
            let (name, parent) = pair.split_once('=').ok_or("Use child=parent")?;
            inputs.push(json!({"company":name.trim(),"parent":Some(parent.trim()).filter(|v|!v.is_empty())}));
        } else {
            rest.push(flag.clone())
        }
    }
    let flags = parse(
        &rest,
        &["all", "dry-run", "prod"],
        &["company", "apply", "delay", "base", "token-file", "out"],
    )?;
    if let Some(file) = flags.get("apply") {
        inputs.extend(serde_json::from_reader::<_, Vec<Value>>(fs::File::open(
            file,
        )?)?);
    }
    Ok((flags, inputs))
}
pub(crate) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let parent_mode = cmd == "companies:parents";
    let (f, mut pending) = options(args)?;
    let prod = f.contains_key("prod");
    let dry = f.contains_key("dry-run");
    let mut generated = false;
    if pending.is_empty() && !f.contains_key("apply") {
        if parent_mode && prod {
            for row in db.query(r#"SELECT c.name::text,p.name::text,p."wikiUrl" FROM "Company" c JOIN "Company" p ON p.id=c."parentCompanyId" ORDER BY c.id"#,&[]).await?{
pending.push(json!({"company":row.get::<_,&str>(0),"parent":row.get::<_,&str>(1),"wikiUrl":row.get::<_,Option<&str>>(2)}))
}
        } else {
            let target = f.get("company");
            let all = f.contains_key("all") || target.is_some();
            let where_clause = if parent_mode {
                r#"($1 OR "utcParentCheckedDateTime" IS NULL)"#
            } else {
                r#""tickerSymbol" IS NOT NULL AND ($1 OR NOT EXISTS(SELECT FROM "CompanyExecutive" e WHERE e."companyId"=c.id))"#
            };
            let rows=db.query(&format!(r#"SELECT c.id,c.name::text,c."wikiUrl",c."websiteUrl",c."tickerSymbol" FROM "Company" c WHERE {where_clause} AND ($2::text IS NULL OR c.id::text=$2 OR lower(c.name::text)=lower($2)) ORDER BY c.id"#),&[&all,&target]).await?;
            if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
                return Err("Use --apply FILE or --set to supply local company data".into());
            }
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .user_agent(
                    env::var("SEC_USER_AGENT")
                        .unwrap_or_else(|_| "Chronopin/1.0 (https://www.chronopin.com)".into()),
                )
                .build()?;
            let listing = if !parent_mode {
                get(
                    &client,
                    "https://www.sec.gov/files/company_tickers.json",
                    &[],
                )
                .await?
            } else {
                Value::Null
            };
            let delay = f
                .get("delay")
                .map(|s| s.parse::<u64>())
                .transpose()?
                .unwrap_or(1)
                .min(60);
            for row in &rows {
                let name: &str = row.get(1);
                if parent_mode {
                    if let Some(mut v) = parent(&client, row).await? {
                        if v["parent"]
                            .as_str()
                            .is_some_and(|v| v.eq_ignore_ascii_case(name))
                        {
                            continue;
                        }
                        v["company"] = json!(name);
                        pending.push(v);
                    }
                } else if let Some(list) = inspect(&client, &listing, name, row.get(4)).await? {
                    pending.push(json!({"company":name,"executives":list}));
                }
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
            generated = !parent_mode;
        }
    }
    if let Some(file) = f.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(file)?, &pending)?
    }
    if generated && !dry && !pending.is_empty() {
        println!("{}", serde_json::to_string_pretty(&pending)?);
        println!("Review proxy results before saving via --apply FILE");
        return Ok(());
    }
    let mut remote = None;
    let mut ids = BTreeMap::new();
    if prod && !dry {
        let api = Admin::new(
            f.get("base").ok_or("Specify --base")?,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?;
        let companies = api.call("GET", "/api/companies", None).await?;
        for item in companies.as_array().ok_or("No company list")? {
            if let (Some(id), Some(name)) = (item["id"].as_i64(), item["name"].as_str()) {
                ids.insert(name.to_lowercase(), id);
            }
        }
        remote = Some(api);
    }
    let tx = db.transaction().await?;
    let mut count = 0;
    for item in &pending {
        let name = item["company"].as_str().ok_or("Missing company")?;
        let body = if parent_mode {
            if item.get("parent").is_none() {
                return Err("Missing parent field".into());
            }
            item
        } else {
            if item["executives"]
                .as_array()
                .is_none_or(|a| a.is_empty() || a.len() > 30)
            {
                return Err("Expected 1 to 30 executives".into());
            }
            &item["executives"]
        };
        if dry {
            println!("{item}");
            count += 1;
            continue;
        }
        if let Some(api) = &remote {
            let id = ids
                .get(&name.to_lowercase())
                .ok_or_else(|| format!("Unknown company {name}"))?;
            let route = if parent_mode { "parent" } else { "executives" };
            api.call("PUT", &format!("/api/companies/{id}/{route}"), Some(body))
                .await?;
        } else {
            let id = tx
                .query_one(
                    r#"SELECT id FROM "Company" WHERE name=$1::text::citext"#,
                    &[&name],
                )
                .await?
                .get(0);
            values::save(&tx, id, parent_mode, body)
                .await
                .map_err(|e| format!("Company update rejected for {name} ({e})"))?;
        }
        count += 1;
    }
    tx.commit().await?;
    println!(
        "{count} companies {}",
        if dry { "checked" } else { "updated" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn companies() {
        assert!(same_company("AMD", "Advanced Micro Devices, Inc."));
        assert!(same_company("Eli Lilly", "LILLY ELI CO"));
        assert!(!same_company("Boeing Commercial Airplanes", "Boeing"));
    }
    #[test]
    fn compensation() {
        let html = "<table><tr><th>Name</th><th>Title</th><th>Year</th><th>Salary</th><th>Total</th></tr><tr><td>Demo Person</td><td>CEO</td><td>2025</td><td>$50,000</td><td>$80,000</td></tr></table>";
        let v = parse_proxy(html, "https://example.org");
        assert_eq!(v[0]["salary"], 50000);
        assert_eq!(v[0]["totalCompensation"], 80000);
    }
}
