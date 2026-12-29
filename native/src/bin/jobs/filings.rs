use super::*;
use crate::media::activity_photos::https as address;
use unicode_normalization::UnicodeNormalization;
#[path = "fec.rs"]
mod fec;
#[path = "house.rs"]
mod house;
#[path = "oge.rs"]
mod oge;
#[path = "senate_source.rs"]
mod senate_source;
#[path = "../../admin/filings_values.rs"]
mod values;
fn db_error(e: tokio_postgres::Error) -> axum::http::StatusCode {
    eprintln!("{e}");
    axum::http::StatusCode::SERVICE_UNAVAILABLE
}
fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !matches!(*s, "" | "jr" | "sr" | "ii" | "iii" | "iv" | "dr" | "hon"))
        .collect::<Vec<_>>()
        .join(" ")
}
fn matches_name(name: &str, first: &str, last: &str) -> bool {
    let name = fold(name);
    let Some((pf, rest)) = name.split_once(' ') else {
        return false;
    };
    let first = fold(first);
    let first = first.split(' ').next().unwrap_or("");
    let last = fold(last);
    !first.is_empty()
        && !last.is_empty()
        && format!(" {rest} ").contains(&format!(" {last} "))
        && (pf.starts_with(first) || first.starts_with(pf))
}
fn day(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s.trim(), "%m/%d/%Y").ok()
}
fn senate_trades(html: &str) -> Vec<Value> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(html);
    let cells = Selector::parse("td").unwrap();
    let money = regex::Regex::new(r"\$([\d,]+)(?:\s*-\s*\$?([\d,]+))?").unwrap();
    let ticker = regex::Regex::new(r"^[A-Z][A-Z0-9.\-]{0,15}$").unwrap();
    doc.select(&Selector::parse("tbody tr").unwrap()).filter_map(|row|{
 let c=row.select(&cells).map(|e|e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
 if c.len()<8{return None}
 let date=day(&c[1])?;
 let kind=c[6].to_lowercase();
 let tx=if kind.starts_with("purchase"){"purchase"}else if kind.contains("partial"){"partial"}else if kind.starts_with("sale"){"sale"}else if kind.starts_with("exchange"){"exchange"}else{return None};
 let own=match c[2].to_lowercase().as_str(){"spouse"=>"spouse","joint"=>"joint","child"=>"dependent",_=>"self"};
 let a=c[5].to_lowercase();
 let code=if a.contains("option"){"OP"}else if a.starts_with("stock"){"ST"}else if a.contains("corporate bond"){"CS"}else if ["government","treasury","municipal"].iter().any(|k|a.contains(k)){"GS"}else{"OT"};
 let m=money.captures(&c[7]);let price=|i:usize|m.as_ref()?.get(i)?.as_str().replace(',',"").parse::<i64>().ok();
 Some(json!({"asset":c[4],"owner":own,"txDate":date,"txType":tx,"ticker":ticker.is_match(&c[3]).then_some(&c[3]),"assetType":code,"amountLow":price(1),"amountHigh":price(2)}))
 }).collect()
}
async fn senate(db: &Client, input: Vec<Value>) -> Result<Vec<Value>> {
    let people=db.query(r#"SELECT name,"bioguideId" FROM "Person" WHERE role='senator' AND "bioguideId" IS NOT NULL"#,&[]).await?;
    let mut rows = vec![];
    for entry in input {
        let Some(path) = entry["href"]
            .as_str()
            .filter(|s| s.starts_with("/search/view/ptr/") || s.starts_with("/view/ptr/"))
        else {
            continue;
        };
        let id = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .ok_or("Invalid filing")?;
        let first = entry["first"].as_str().ok_or("Missing first")?;
        let last = entry["last"].as_str().ok_or("Missing last")?;
        let hits = people
            .iter()
            .filter(|p| matches_name(p.get(0), first, last))
            .collect::<Vec<_>>();
        let [person] = hits.as_slice() else {
            eprintln!("Skipping unmatched or ambiguous senator {first} {last}");
            continue;
        };
        let trades = senate_trades(entry["html"].as_str().ok_or("Missing html")?);
        if !trades.is_empty() {
            rows.push(json!({"bioguideId":person.get::<_,&str>(1),"chamber":"senate","filingId":id,"filedDate":day(entry["filed"].as_str().unwrap_or("")).ok_or("Bad filed date")?,"sourceUrl":format!("https://efdsearch.senate.gov{path}"),"trades":trades}))
        }
    }
    Ok(rows)
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let campaign = cmd == "people:campaigns";
    let f = parse(
        args,
        if campaign {
            &["dry-run", "prod"]
        } else {
            &[
                "dry-run",
                "prod",
                "house",
                "senate",
                "executive",
                "agree-efd",
                "replace",
            ]
        },
        if campaign {
            &["file", "dir", "cycles", "base", "token-file"]
        } else {
            &[
                "file",
                "senate-file",
                "base",
                "token-file",
                "fixtures",
                "year",
                "limit",
                "days",
            ]
        },
    )?;
    let (field, path, size) = if campaign {
        ("people", "/api/admin/person-campaigns", 50)
    } else {
        ("filings", "/api/admin/person-trades", 20)
    };
    let mut rows = if let Some(file) = f.get("file") {
        if [
            "dir",
            "cycles",
            "senate-file",
            "house",
            "senate",
            "executive",
            "agree-efd",
            "fixtures",
            "year",
            "limit",
            "days",
        ]
        .iter()
        .any(|k| f.contains_key(*k))
        {
            return Err("Choose one input source".into());
        }
        let v: Value = serde_json::from_reader(fs::File::open(file)?)?;
        v.as_array()
            .or_else(|| v[field].as_array())
            .ok_or("Expected array of records")?
            .clone()
    } else if campaign {
        fec::build(db, &f).await?
    } else {
        let mut entries = vec![];
        if !["house", "executive", "senate", "senate-file"]
            .iter()
            .any(|name| f.contains_key(*name))
        {
            return Err("Select --house, --senate, --executive, --senate-file or --file".into());
        }
        if f.contains_key("house") {
            entries.extend(house::build(db, &f).await?);
        }
        if f.contains_key("executive") {
            entries.extend(oge::build(db, &f).await?);
        }
        if let Some(path) = f.get("senate-file") {
            let source: Vec<Value> = serde_json::from_reader(fs::File::open(path)?)?;
            entries.extend(senate(db, source).await?);
        } else if f.contains_key("senate") {
            entries.extend(senate(db, senate_source::fetch(&f).await?).await?);
        }
        entries
    };
    if f.contains_key("replace") {
        for row in &mut rows {
            row.as_object_mut()
                .ok_or("Expected filing object")?
                .insert("replace".into(), Value::Bool(true));
        }
    }
    let dry = f.contains_key("dry-run");
    let prod = f.contains_key("prod");
    if !prod && (f.contains_key("base") || f.contains_key("token-file")) {
        return Err("--base and --token-file require --prod".into());
    }
    if prod
        && rows
            .iter()
            .any(|r| r["bioguideId"].as_str().is_none_or(str::is_empty) || !r["personId"].is_null())
    {
        return Err("Remote imports require bioguideId only".into());
    }
    let remote = if prod && !dry {
        Some(remote_admin::Admin::new(
            f.get("base")
                .map(String::as_str)
                .unwrap_or("https://www.chronopin.com"),
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    } else {
        None
    };
    let mut tx = if remote.is_none() {
        Some(db.transaction().await?)
    } else {
        None
    };
    for chunk in rows.chunks(size) {
        let body = json!({(field):chunk});
        let result = if let Some(api) = &remote {
            api.call("POST", path, Some(&body)).await?
        } else {
            values::apply(tx.as_ref().unwrap(), campaign, &body, false)
                .await
                .map_err(|e| format!("Import failed {e}"))?
                .0
        };
        println!("{result}");
    }
    if let Some(tx) = tx.take() {
        if dry {
            tx.rollback().await?
        } else {
            tx.commit().await?
        }
    }
    println!("{} {field} processed (dry run {dry})", rows.len());
    Ok(())
}
#[test]
fn senator() {
    assert!(matches_name("Hon. Robert García Jr.", "Rob", "Garcia"));
    assert!(!matches_name("Roberta Garcia", "Rob", "Arc"));
    let v = senate_trades(
        "<table><tr><td>1</td><td>01/24/2024</td><td>Child</td><td>XYZ</td><td>Stock &amp; Co</td><td>Stock</td><td>Sale (partial)</td><td>$1,001 - $15,000</td></tr></table>",
    );
    assert_eq!(v[0]["owner"], "dependent");
    assert_eq!(v[0]["amountHigh"], 15000);
    assert_eq!(v[0]["txType"], "partial");
}

fn quarter(day: chrono::NaiveDate) -> (String, bool, i32) {
    use chrono::{Datelike, NaiveDate};
    let y = day.year();
    let deadline = [
        (y, 10, 15),
        (y, 7, 15),
        (y, 4, 15),
        (y, 1, 31),
        (y - 1, 10, 15),
    ]
    .into_iter()
    .filter_map(|(y, m, d)| NaiveDate::from_ymd_opt(y, m, d))
    .find(|date| *date <= day)
    .unwrap();
    (
        deadline.to_string(),
        (day - deadline).num_days() >= 3,
        y + y % 2,
    )
}
const DEADLINE: &str = r#"SELECT value FROM "AppSetting" WHERE key='personCampaignsRun'"#;
pub(crate) async fn daily(db: &mut Client, run: i32, tool: &str) -> Result<Value> {
    let campaign = tool == "person_campaigns_update";
    let (deadline, ready, cycle) = quarter(chrono::Utc::now().date_naive());
    let done = |row: Option<tokio_postgres::Row>| {
        row.is_some_and(|r| {
            r.get::<_, Value>(0)
                .as_str()
                .is_some_and(|s| s >= deadline.as_str())
        })
    };
    let skipped = json!({"due":false,"deadline":deadline});
    let rows = if campaign {
        if !ready || done(db.query_opt(DEADLINE, &[]).await?) {
            return Ok(skipped);
        }
        let mut flags = Flags::from([("cycles".into(), format!("{cycle},{}", cycle - 2))]);
        if let Ok(dir) = env::var("CHRONOPIN_FEC_DIR") {
            flags.insert("dir".into(), dir);
        }
        let rows = fec::build(db, &flags).await?;
        if rows.is_empty() {
            return Err("No campaign matches. Deadline left open".into());
        }
        rows
    } else {
        let mut flags = Flags::new();
        if let Ok(dir) = env::var("CHRONOPIN_DISCLOSURES_DIR") {
            flags.insert("fixtures".into(), dir);
        }
        if env::var("CHRONOPIN_EFD_AGREED").as_deref() == Ok("1") {
            flags.insert("agree-efd".into(), String::new());
        }
        let mut rows = vec![];
        let sources = env::var("CHRONOPIN_DISCLOSURE_SOURCES").unwrap_or_else(|_| "senate".into());
        let mut seen = std::collections::BTreeSet::new();
        for source in sources.split(',').map(str::trim) {
            if !seen.insert(source) {
                continue;
            }
            rows.extend(match source {
                "house" => house::build(db, &flags).await?,
                "executive" => oge::build(db, &flags).await?,
                "senate" => {
                    let records = if let Ok(file) = env::var("CHRONOPIN_SENATE_FILE") {
                        serde_json::from_reader(fs::File::open(file)?)?
                    } else {
                        senate_source::fetch(&flags).await?
                    };
                    senate(db, records).await?
                }
                _ => return Err("Unknown disclosure source".into()),
            });
        }
        rows
    };
    let tx = db.transaction().await?;
    if campaign {
        tx.query_one(
            "SELECT pg_advisory_xact_lock(hashtext('personCampaignsRun'))",
            &[],
        )
        .await?;
        if done(tx.query_opt(DEADLINE, &[]).await?) {
            return Ok(skipped);
        }
    }
    let mut count = 0;
    let mut filings = 0;
    for chunk in rows.chunks(if campaign { 50 } else { 1 }) {
        let payload = if campaign {
            json!({"people":chunk})
        } else {
            json!({"filings":chunk})
        };
        let result = values::apply(&tx, campaign, &payload, false)
            .await
            .map_err(|e| format!("Disclosure update failed {e}"))?
            .0;
        if result["missing"].as_array().is_some_and(|m| !m.is_empty()) {
            return Err("Profile no longer found".into());
        }
        let n = result[if campaign { "saved" } else { "added" }]
            .as_u64()
            .ok_or("Bad disclosure count")?;
        count += n;
        if n > 0 {
            filings += 1;
        }
    }
    let result = if campaign {
        tx.execute(r#"INSERT INTO "AppSetting" (key,value,"userId","utcUpdatedDateTime") VALUES ('personCampaignsRun',$1,NULL,now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,"userId"=NULL,"utcUpdatedDateTime"=now()"#,&[&json!(deadline)]).await?;
        json!({"due":true,"deadline":deadline,"saved":count,"production":null})
    } else {
        json!({"source":env::var("CHRONOPIN_DISCLOSURE_SOURCES").unwrap_or_else(|_|"senate".into()),"filings":filings,"trades":count,"production":null})
    };
    let action = json!([{"tool":tool,"detail":result.to_string()}]);
    if tx
        .execute(
            r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,
            &[&run, &action],
        )
        .await?
        != 1
    {
        return Err("Job already closed".into());
    }
    tx.commit().await?;
    Ok(result)
}
#[test]
fn quarterly_deadline() {
    let on = |s: &str| quarter(s.parse().unwrap());
    assert_eq!(on("2025-01-29"), ("2024-10-15".into(), true, 2026));
    assert_eq!(on("2026-02-02"), ("2026-01-31".into(), false, 2026));
    assert_eq!(on("2026-02-03"), ("2026-01-31".into(), true, 2026));
    assert_eq!(on("2026-10-15"), ("2026-10-15".into(), false, 2026));
}
