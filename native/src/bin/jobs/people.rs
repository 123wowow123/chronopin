use super::*;
use chrono::{NaiveDate, Utc};
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};
use tokio_postgres::Transaction;

#[path = "directory.rs"]
mod directory;
#[path = "profiles.rs"]
mod profiles;
#[path = "people_send.rs"]
mod send;
#[path = "profile_shared.rs"]
pub(crate) mod shared;
#[path = "sweep.rs"]
mod sweep;
#[path = "person_wiki.rs"]
mod wiki;
use shared::{https, impact, text};
pub(super) async fn rebuild(tx: &Transaction<'_>, id: i32) -> Result<()> {
    shared::rebuild(tx, id)
        .await
        .map_err(|e| e.to_string().into())
}

static WEAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b403\b|\b404\b|\b429\b|blocked|unreadable|not readable|could not (?:be )?(?:fetch|read|reach|access)|did not (?:web)?fetch|no pages? (?:were )?fetched|not fetched|ran out|budget|paywall|snippet|unfetchable|not verif|single search|one search|only (?:a )?search|no (?:official |primary |government )?pages? (?:were )?(?:web)?fetched|no (?:official |primary )?(?:source|page)s? (?:was|were) (?:fetched|opened|read)").unwrap()
});
fn coverage(topic: &str, note: &str, entry: &Value) -> &'static str {
    if entry["coverage"] == "partial"
        || WEAK.is_match(note)
        || (topic == "legal" && entry["mattersChecked"] == false)
    {
        "partial"
    } else if topic == "legal"
        || entry["axes"].as_object().is_some_and(|x| !x.is_empty())
        || entry["matters"].as_array().is_some_and(|x| !x.is_empty())
    {
        "searched"
    } else {
        "not-found"
    }
}

async fn link(db: &Client, dry: bool) -> Result<()> {
    let insert = if dry {
        r#"SELECT "personId","pinId" FROM matches"#
    } else {
        r#"INSERT INTO "PinPerson" ("personId","pinId") SELECT "personId","pinId" FROM matches ON CONFLICT DO NOTHING RETURNING "personId","pinId""#
    };
    let rows=db.query(&format!(r#"WITH matches AS (
        SELECT DISTINCT p.id AS "personId",t."pinId" FROM "Person" p JOIN "PinTag" t ON lower(t.name)=lower(p.name)
        JOIN "Pin" q ON q.id=t."pinId" AND q."utcDeletedDateTime" IS NULL
    ), inserted AS ({insert})
    SELECT p.name::text,count(*)::integer FROM inserted i JOIN "Person" p ON p.id=i."personId" GROUP BY p.name ORDER BY 2 DESC,1"#),&[]).await?;
    for row in rows.iter().take(25) {
        println!("{}\t{}", row.get::<_, i32>(1), row.get::<_, &str>(0));
    }
    println!(
        "{} people, {} pin links {}",
        rows.len(),
        rows.iter().map(|r| r.get::<_, i32>(1)).sum::<i32>(),
        if dry { "found" } else { "made" }
    );
    Ok(())
}

fn files(args: &[String], keys: &[&str]) -> Result<(Flags, Vec<PathBuf>)> {
    let mut options = vec![];
    let mut paths = vec![];
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(k) = arg.strip_prefix("--") {
            options.push(arg.clone());
            if keys.contains(&k) {
                options.push(iter.next().ok_or("Missing option value")?.clone());
            }
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    if paths.is_empty() {
        return Err("Pass a JSON input file".into());
    }
    Ok((parse(&options, &["dry-run"], keys)?, paths))
}
async fn research(db: &mut Client, command: &str, args: &[String]) -> Result<()> {
    let notes = command == "people:notes";
    let add = command == "people:add-assessed";
    let (flags, paths) = files(
        args,
        if notes {
            &["topic", "coverage", "date"]
        } else {
            &[]
        },
    )?;
    let dry = flags.contains_key("dry-run");
    let topic = flags.get("topic").map_or("legal", String::as_str);
    if !matches!(
        topic,
        "legal" | "standing" | "society" | "education" | "wealth" | "other"
    ) {
        return Err("Invalid research topic".into());
    }
    let date = flags
        .get("date")
        .map(|d| d.parse::<NaiveDate>())
        .transpose()?
        .unwrap_or_else(|| Utc::now().date_naive());
    let tx = db.transaction().await?;
    let mut ids = BTreeSet::new();
    let mut saved = 0;
    let mut skipped = 0;
    let mut problems = Vec::new();
    for file in paths {
        let entries: Vec<Value> = serde_json::from_reader(fs::File::open(file)?)?;
        for entry in entries {
            let result = if notes {
                note(
                    &tx,
                    &entry,
                    topic,
                    date,
                    flags.get("coverage").is_some_and(|s| s == "partial"),
                    dry,
                )
                .await?
            } else {
                match assess(&tx, &entry, add, dry).await? {
                    Assessment::Matched(id) => Some(id),
                    Assessment::Rejected(reason) => {
                        if problems.len() < 40 {
                            let person = text(&entry["name"], 160)
                                .or_else(|| text(&entry["wikiUrl"], 256))
                                .unwrap_or_default();
                            let c = &entry["contribution"];
                            let item = text(&c["reference"], 120)
                                .or_else(|| text(&c["title"], 400))
                                .unwrap_or_default();
                            problems.push(format!("{person:?} / {item:?} — {reason}"));
                        }
                        None
                    }
                }
            };
            if let Some(id) = result {
                ids.insert(id);
                saved += 1;
            } else {
                skipped += 1;
            }
        }
    }
    if !dry {
        for id in ids {
            rebuild(&tx, id).await?;
        }
    }
    tx.commit().await?;
    println!(
        "{saved} entries {}, {skipped} skipped",
        if dry { "validated" } else { "saved" }
    );
    for problem in problems {
        println!("  {problem}");
    }
    Ok(())
}
async fn note(
    tx: &Transaction<'_>,
    entry: &Value,
    topic: &str,
    date: NaiveDate,
    partial: bool,
    dry: bool,
) -> Result<Option<i32>> {
    let note = entry["note"]
        .as_str()
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let Some(id) = entry["id"].as_i64().and_then(|n| i32::try_from(n).ok()) else {
        return Ok(None);
    };
    if note.is_empty()
        || tx
            .query_opt(
                r#"SELECT id FROM "Person" WHERE id=$1 AND name::text=$2"#,
                &[&id, &entry["name"].as_str()],
            )
            .await?
            .is_none()
    {
        return Ok(None);
    }
    let score = if partial {
        "partial"
    } else {
        coverage(topic, &note, entry)
    };
    if !dry {
        tx.execute(r#"INSERT INTO "PersonResearchNote" ("personId",topic,coverage,"checkedDate",note)
            VALUES($1,$2,$3,$4,left($5,4000)) ON CONFLICT("personId",topic) DO UPDATE SET coverage=excluded.coverage,
            "checkedDate"=excluded."checkedDate",note=excluded.note"#,&[&id,&topic,&score,&date,&note]).await?;
    }
    Ok(Some(id))
}

enum Assessment {
    Matched(i32),
    Rejected(&'static str),
}

async fn assess(tx: &Transaction<'_>, entry: &Value, add: bool, dry: bool) -> Result<Assessment> {
    let c = &entry["contribution"];
    let Some(mut assessment) = impact(if add { &c["impact"] } else { &entry["impact"] }) else {
        return Ok(Assessment::Rejected(
            "assessment refused (needs scores, confidence and an HTTPS evidence URL)",
        ));
    };
    let name = entry["name"].as_str();
    let wiki = entry["wikiUrl"].as_str().filter(|_| !add);
    let people=tx.query(r#"SELECT id,"wikiUrl"=$1::text FROM "Person" WHERE "wikiUrl"=$1::text OR lower(name)=lower($2::text) ORDER BY 2 DESC NULLS LAST LIMIT 2"#,&[&wiki,&name]).await?;
    if people.is_empty() {
        return Ok(Assessment::Rejected("no such person"));
    }
    if people.len() > 1
        && (people[0].get::<_, Option<bool>>(1) != Some(true)
            || people[1].get::<_, Option<bool>>(1) == Some(true))
    {
        return Ok(Assessment::Rejected("matches several people"));
    }
    let id: i32 = people[0].get(0);
    if add {
        let (Some(title), Some(source)) = (text(&c["title"], 400), https(&c["sourceUrl"])) else {
            return Ok(Assessment::Rejected("needs a title and HTTPS source URL"));
        };
        let kind = c["kind"]
            .as_str()
            .filter(|kind| {
                matches!(
                    *kind,
                    "law"
                        | "bill"
                        | "executive-order"
                        | "committee"
                        | "office"
                        | "initiative"
                        | "award"
                        | "work"
                        | "company"
                        | "record"
                        | "other"
                )
            })
            .unwrap_or("law");
        assessment["kind"] = json!(kind);
        assessment["title"] = json!(title);
        assessment["sourceUrl"] = json!(source);
        assessment["date"] = json!(c["date"].as_str().and_then(|d| d.parse::<NaiveDate>().ok()));
        assessment["importance"] = json!(
            c["importance"]
                .as_i64()
                .filter(|n| (1..=5).contains(n))
                .unwrap_or(3)
        );
        for (field, max) in [("summary", 2000), ("role", 16), ("reference", 120)] {
            assessment[field] = json!(text(&c[field], max));
        }
        if !dry {
            tx.execute(r#"INSERT INTO "PersonContribution" ("personId",kind,title,summary,role,date,reference,importance,"sourceUrl",origin,
            "impactScores","impactConfidence","impactContested","impactBasis","impactEvidenceUrl","impactAssessedDate")
            SELECT $1,kind,title,summary,role,date,reference,importance,"sourceUrl",'hand',
            "impactScores","impactConfidence","impactContested","impactBasis","impactEvidenceUrl","impactAssessedDate"
            FROM jsonb_populate_record(NULL::"PersonContribution",$2)
            ON CONFLICT("personId",kind,title,reference) DO UPDATE SET summary=coalesce(excluded.summary,"PersonContribution".summary),
            role=excluded.role,date=excluded.date,importance=excluded.importance,"sourceUrl"=excluded."sourceUrl","impactScores"=excluded."impactScores",
            "impactConfidence"=excluded."impactConfidence","impactContested"=excluded."impactContested","impactBasis"=excluded."impactBasis",
            "impactEvidenceUrl"=excluded."impactEvidenceUrl","impactAssessedDate"=excluded."impactAssessedDate""#,&[&id,&assessment]).await?;
        }
    } else {
        let hits=tx.query(r#"SELECT id FROM "PersonContribution" WHERE "personId"=$1 AND (reference=$2 OR lower(title)=lower($3::text)) LIMIT 2"#,&[&id,&c["reference"].as_str(),&c["title"].as_str()]).await?;
        if hits.len() != 1 {
            return Ok(Assessment::Rejected(if hits.is_empty() {
                "no such contribution"
            } else {
                "matches several contributions"
            }));
        }
        if !dry {
            tx.execute(r#"UPDATE "PersonContribution" p SET "impactScores"=r."impactScores","impactConfidence"=r."impactConfidence",
            "impactContested"=r."impactContested","impactBasis"=r."impactBasis","impactEvidenceUrl"=r."impactEvidenceUrl",
            "impactAssessedDate"=r."impactAssessedDate" FROM jsonb_populate_record(NULL::"PersonContribution",$2) r WHERE p.id=$1"#,
            &[&hits[0].get::<_,i32>(0),&assessment]).await?;
        }
    }
    Ok(Assessment::Matched(id))
}

pub(super) async fn run(
    db: &mut Client,
    root: &Path,
    command: &str,
    args: &[String],
) -> Result<()> {
    match command {
        "people:import" => directory::import(db, args).await,
        "people:terms" => directory::terms(db, args).await,
        "people:netizens" => directory::creators(db, args).await,
        "people:sweep" => sweep::run(db, args).await,
        "people:link-pins" => {
            link(db, parse(args, &["dry-run"], &[])?.contains_key("dry-run")).await
        }
        "people:apply" if args.iter().any(|s| s == "--prod") => send::run(db, args).await,
        "people:gap" | "people:apply" | "people:radar" => profiles::run(db, command, args).await,
        "people:wiki" => wiki::run(db, args).await,
        "people:oge-transcribed" => filings(db, root, args).await,
        _ => research(db, command, args).await,
    }
}

fn amount(s: &str) -> (Option<i64>, Option<i64>) {
    static RX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(over\s+)?\$([0-9,]+)(?:\s*-\s*\$?([0-9,]+))?").unwrap());
    let Some(m) = RX.captures(s) else {
        return (None, None);
    };
    let parse = |i: usize| m.get(i)?.as_str().replace(',', "").parse().ok();
    (parse(2), if m.get(1).is_some() { None } else { parse(3) })
}

async fn filings(db: &mut Client, root: &Path, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["dry-run", "prod"],
        &["person", "file", "base", "token-file", "people-file"],
    )?;
    let path = f
        .get("file")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/people/data/oge-278t-trump-transcribed.json"));
    let reports: Vec<Value> = serde_json::from_reader(fs::File::open(path)?)?;
    let dry = f.contains_key("dry-run");
    let name = f.get("person").map_or("Donald J. Trump", String::as_str);
    let remote = send::Directory::load(&f, !dry).await?;
    let mut pending = Vec::new();
    let tx = db.transaction().await?;
    let person = if let Some(directory) = &remote {
        directory.exact(name)?
    } else if dry {
        0
    } else {
        tx.query_one(
            r#"SELECT id FROM "Person" WHERE name::text=$1 FOR UPDATE"#,
            &[&name],
        )
        .await?
        .get::<_, i32>(0)
    };
    let mut checked = 0;
    let mut total = 0;
    for report in &reports {
        let file = report["filingId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 40)
            .ok_or("Missing filing ID")?;
        let url = https(&report["sourceUrl"]).ok_or("Invalid source URL")?;
        let date = report["filedDate"]
            .as_str()
            .ok_or("Missing filing date")?
            .parse::<NaiveDate>()?;
        let mut trades = vec![];
        for row in report["rows"].as_array().ok_or("Expected report rows")? {
            let asset = text(&row["desc"], 300).ok_or("Missing asset")?;
            let kind = row["type"]
                .as_str()
                .filter(|s| matches!(*s, "purchase" | "sale" | "exchange"))
                .ok_or("Invalid trade type")?;
            let txdate = row["date"]
                .as_str()
                .ok_or("Missing transaction date")?
                .parse::<NaiveDate>()?;
            let (low, high) = amount(row["amount"].as_str().unwrap_or(""));
            trades.push(json!({"owner":"self","asset":asset,"txType":kind,"txDate":txdate,"amountLow":low,"amountHigh":high}));
        }
        checked += trades.len();
        if dry || trades.is_empty() {
            continue;
        }
        if remote.is_some() {
            pending.push(json!({"filings":[{"personId":person,"chamber":"executive","replace":true,"filingId":file,"filedDate":date,"sourceUrl":url,"trades":trades}]}));
            continue;
        }
        let batch = Value::Array(trades);
        let replace:bool=tx.query_one(r#"WITH stored AS (
            SELECT asset,"txType","txDate","amountLow","amountHigh",ticker,"assetType",note FROM "PersonTrade"
            WHERE "personId"=$1 AND chamber='executive' AND "filingId"=$2),
            incoming AS (
            SELECT asset,"txType","txDate","amountLow","amountHigh",ticker,"assetType",note FROM jsonb_populate_recordset(NULL::"PersonTrade",$3))
            SELECT (SELECT count(*) FROM stored)<=(SELECT count(*) FROM incoming) AND
            (EXISTS(SELECT * FROM stored EXCEPT SELECT * FROM incoming) OR EXISTS(SELECT * FROM incoming EXCEPT SELECT * FROM stored))"#,&[&person,&file,&batch]).await?.get(0);
        if !replace {
            continue;
        }
        tx.execute(r#"DELETE FROM "PersonTrade" WHERE "personId"=$1 AND chamber='executive' AND "filingId"=$2"#,&[&person,&file]).await?;
        total+=tx.execute(r#"INSERT INTO "PersonTrade" ("personId",chamber,"filingId",owner,asset,"txType","txDate","filedDate","amountLow","amountHigh","sourceUrl")
            SELECT $1,'executive',$2,'self',asset,"txType","txDate",$4,"amountLow","amountHigh",$5
            FROM jsonb_populate_recordset(NULL::"PersonTrade",$3) ON CONFLICT ON CONSTRAINT "UC_PersonTrade_line" DO NOTHING"#,&[&person,&file,&batch,&date,&url]).await?;
    }
    tx.commit().await?;
    if let Some(admin) = remote.and_then(|d| d.admin).filter(|_| !dry) {
        for report in &pending {
            admin
                .call("POST", "/api/admin/person-trades", Some(report))
                .await?;
        }
        println!("{} reports sent, {checked} rows", pending.len());
        return Ok(());
    }
    println!(
        "{} reports, {checked} rows, {total} inserted",
        reports.len()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trade_ranges() {
        assert_eq!(amount("$1,001 - $15,000"), (Some(1001), Some(15000)));
        assert_eq!(amount("Over $50,000"), (Some(50000), None));
        assert_eq!(amount("not disclosed"), (None, None));
    }
    #[test]
    fn refuses_unsourced_impact() {
        let mut v = json!({"scores":{"growth":1.27,"other":2,"fiscal":3},"confidence":"medium"});
        assert!(impact(&v).is_none());
        v["evidenceUrl"] = json!("https://e.test/path");
        assert_eq!(impact(&v).unwrap()["impactScores"], json!({"growth":1.5}));
    }
    #[test]
    fn research_caveats() {
        assert_eq!(
            coverage("standing", "Was blocked", &json!({"axes":{"x":1}})),
            "partial"
        );
        assert_eq!(coverage("standing", "No result", &Value::Null), "not-found");
        assert_eq!(coverage("legal", "No result", &Value::Null), "searched");
        assert_eq!(
            coverage(
                "legal",
                "Reviewed two sources",
                &json!({"coverage":"partial"})
            ),
            "partial"
        );
    }
}
