use super::*;
use crate::{db_error, extra::wiki_compiler, social::actor};
use deadpool_postgres::Transaction;
use std::sync::LazyLock;
#[path = "../bin/jobs/committee_shared.rs"]
mod committee;
const STEPS: [&str; 4] = ["seats", "names", "sectors", "wikis"];
const WIKIS: [&str; 3] = ["committees", "filings", "companies"];
const SECTORS: [&str; 13] = [
    "defense",
    "energy",
    "utilities",
    "finance",
    "realestate",
    "healthcare",
    "tech",
    "telecom",
    "transport",
    "agriculture",
    "materials",
    "industrial",
    "consumer",
];
const OFF: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
pub(super) fn routes() -> Router<App> {
    Router::new().route("/api/admin/conflicts", get(status).put(edit).post(refresh))
}
const STATUS: &str = r#"SELECT row_to_json(r) FROM (SELECT
 (SELECT count(*) FROM "PersonCommittee") AS seats,
 (SELECT count(DISTINCT "committeeId") FROM "PersonCommittee") AS committees,
 (SELECT count(*) FROM "TickerSector") AS tickers,
 (SELECT count(*) FROM "TickerSector" WHERE sector IS NULL) AS "tickersUnclassified",
 (SELECT count(*) FROM "GovWiki" WHERE kind='committee') AS "committeeWikis",
 (SELECT count(*) FROM "GovWiki" WHERE kind='filing') AS "filingWikis",
 (SELECT count(*) FROM "CompanyWiki") AS "companyWikis",
 (SELECT max("utcBuiltDateTime")::text FROM "GovWiki") AS "wikisBuilt") r"#;
async fn status(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let id = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    operations::admin(&tx, id).await?;
    let v: Value = tx.query_one(STATUS, &[]).await.map_err(db_error)?.get(0);
    tx.commit().await.map_err(db_error)?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(v)).into_response())
}
fn options(
    v: &Value,
    key: &str,
    allow: &[&'static str],
    defaults: &[&'static str],
) -> Result<Vec<&'static str>> {
    let Some(list) = v.get(key) else {
        return Ok(defaults.to_vec());
    };
    list.as_array()
        .ok_or(BAD)?
        .iter()
        .map(|v| {
            allow
                .iter()
                .copied()
                .find(|s| v.as_str() == Some(*s))
                .ok_or(BAD)
        })
        .collect()
}
async fn rebuild(tx: &Transaction<'_>, kinds: &[&str]) -> Result<Value> {
    let mut output = json!({});
    for (field, kind, sql) in [
        (
            "committees",
            "committee",
            include_str!("../bin/jobs/committee_facts.sql"),
        ),
        (
            "filings",
            "filing",
            include_str!("../bin/jobs/filing_facts.sql"),
        ),
    ] {
        if !kinds.contains(&field) {
            continue;
        }
        let rows = tx.query(sql, &[]).await.map_err(db_error)?;
        output[field] = rows.len().into();
        let about: Value = serde_json::from_str(include_str!("../bin/jobs/committee_about.json"))
            .map_err(db_error)?;
        for row in rows {
            let key: &str = row.get(0);
            let data = if kind == "committee" {
                wiki_compiler::committee(&row.get(1), &about)
            } else {
                wiki_compiler::filing(&row.get(1))
            };
            tx.execute(r#"INSERT INTO "GovWiki"(kind,key,title,page,sources,"wikiVersion","utcBuiltDateTime") VALUES($1,$2,left($3,300),$4,$5,1,now()) ON CONFLICT(kind,key) DO UPDATE SET title=excluded.title,page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&kind,&key,&data["title"].as_str(),&data["page"].as_str(),&data["sources"]]).await.map_err(db_error)?;
        }
    }
    if kinds.contains(&"companies") {
        let rules: Value = serde_json::from_str(include_str!("../bin/jobs/ticker_sectors.json"))
            .map_err(db_error)?;
        let rows = tx
            .query(
                include_str!("../bin/jobs/company_facts.sql"),
                &[&None::<i32>, &rules],
            )
            .await
            .map_err(db_error)?;
        output["companies"] = rows.len().into();
        for row in rows {
            let id: i32 = row.get(0);
            let data = wiki_compiler::company(&row.get(1));
            tx.execute(r#"INSERT INTO "CompanyWiki"("companyId",page,sources,"wikiVersion","utcBuiltDateTime") VALUES($1,$2,$3,1,now()) ON CONFLICT("companyId") DO UPDATE SET page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&id,&data["page"].as_str(),&data["sources"]]).await.map_err(db_error)?;
        }
    }
    Ok(output)
}
fn edits(v: &Value) -> Result<()> {
    static ID: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new("^[A-Z]{2,4}[0-9]{0,3}$").unwrap());
    if v.get("tickers").is_none() && v.get("committees").is_none() {
        return Err(BAD);
    }
    for key in ["tickers", "committees"] {
        if v.get(key)
            .is_some_and(|a| a.as_array().is_none_or(|a| a.len() > 500))
        {
            return Err(BAD);
        }
    }
    for row in items(v, "tickers") {
        let ticker = field(row, "ticker");
        if !(1..=20).contains(&ticker.len())
            || !ticker
                .bytes()
                .all(|n| n.is_ascii_alphanumeric() || matches!(n, b'.' | b'-'))
        {
            return Err(BAD);
        }
        if !row
            .get("sector")
            .is_some_and(|s| s.is_null() || SECTORS.contains(&s.as_str().unwrap_or_default()))
        {
            return Err(BAD);
        }
    }
    for row in items(v, "committees") {
        if !ID.is_match(field(row, "committeeId")) || row.get("sectors").is_none() {
            return Err(BAD);
        }
        if !row["sectors"].is_null() {
            options(row, "sectors", &SECTORS, &[])?;
        }
    }
    Ok(())
}
async fn edit(State(app): State<App>, h: HeaderMap, Json(v): Json<Value>) -> Result<Json<Value>> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    operations::admin(&tx, id).await?;
    edits(&v)?;
    let rules = committee::Rules::new().map_err(db_error)?;
    let tickers = items(&v, "tickers").len();
    for r in items(&v, "tickers") {
        tx.execute(r#"INSERT INTO "TickerSector"(ticker,sector,"sicLabel") VALUES($1,$2,'set by hand') ON CONFLICT(ticker) DO UPDATE SET sector=$2,sic=NULL,"sicLabel"='set by hand',"checkedAt"=now()"#,&[&field(r,"ticker").to_ascii_uppercase(),&r["sector"].as_str()]).await.map_err(db_error)?;
    }
    let mut seats = 0u64;
    for r in items(&v, "committees") {
        let key = field(r, "committeeId");
        let sectors: Vec<String> = if r["sectors"].is_null() {
            tx.execute(
                r#"DELETE FROM "CommitteeSector" WHERE "committeeId"=$1"#,
                &[&key],
            )
            .await
            .map_err(db_error)?;
            let name: String = tx
                .query_opt(
                    r#"SELECT name::text FROM "PersonCommittee" WHERE "committeeId"=$1 LIMIT 1"#,
                    &[&key],
                )
                .await
                .map_err(db_error)?
                .map(|r| r.get(0))
                .unwrap_or_default();
            rules
                .sectors(key, name.split_once(": ").map_or(name.as_str(), |(_, s)| s))
                .to_vec()
        } else {
            let sectors =
                serde_json::from_value::<Vec<String>>(r["sectors"].clone()).map_err(|_| BAD)?;
            tx.execute(r#"INSERT INTO "CommitteeSector"("committeeId",sectors) VALUES($1,$2) ON CONFLICT("committeeId") DO UPDATE SET sectors=$2,"updatedAt"=now()"#,&[&key,&sectors]).await.map_err(db_error)?;
            sectors
        };
        seats += tx
            .execute(
                r#"UPDATE "PersonCommittee" SET sectors=$2 WHERE "committeeId"=$1"#,
                &[&key, &sectors],
            )
            .await
            .map_err(db_error)?;
    }
    let kinds: &[&str] = if seats > 0 {
        &WIKIS
    } else if tickers > 0 {
        &WIKIS[1..]
    } else {
        &[]
    };
    let wikis = rebuild(&tx, kinds).await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    Ok(Json(
        json!({"tickers":tickers,"committees":seats,"wikis":wikis}),
    ))
}
async fn sectors(app: App, kinds: Vec<&'static str>) -> Result<()> {
    let mut db = app.pool.get().await.map_err(db_error)?;
    committee::refresh(&mut db, false, true, false, false, None)
        .await
        .map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    rebuild(&tx, &kinds).await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    Ok(())
}
async fn refresh(State(app): State<App>, h: HeaderMap, Json(v): Json<Value>) -> Result<Response> {
    static RUNNING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    operations::admin(&tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    if !v.is_object() {
        return Err(BAD);
    }
    let steps = options(&v, "steps", &STEPS, &["seats", "names", "wikis"])?;
    let kinds = options(&v, "wikis", &WIKIS, &WIKIS)?;
    let (seats, bg, names) = (
        steps.contains(&"seats"),
        steps.contains(&"sectors"),
        steps.contains(&"names"),
    );
    if (bg || seats) && std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(OFF);
    }
    let lock = RUNNING.try_lock().map_err(|_| StatusCode::CONFLICT)?;
    let mut data = if names || seats {
        committee::refresh(&mut db, seats, false, names, false, None)
            .await
            .map_err(db_error)?
    } else {
        json!({})
    };
    if names {
        let old = data["names"].take();
        data["names"] = json!({"classified":old["classified"],"holdings":old["total"]});
    }
    if steps.contains(&"wikis") {
        let tx = db.transaction().await.map_err(db_error)?;
        data["wikis"] = rebuild(&tx, &kinds).await?;
        tx.commit().await.map_err(db_error)?;
    }
    drop(db);
    timeline::invalidate(&app).await;
    if bg {
        tokio::spawn(async move {
            if let Err(e) = sectors(app, kinds).await {
                eprintln!("Sector update failed ({e})")
            }
            drop(lock);
        });
        data["sectors"] = "started".into();
        return Ok((StatusCode::ACCEPTED, Json(data)).into_response());
    }
    Ok(Json(data).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_entries() {
        assert!(edits(&json!({"tickers":[{"ticker":"ZZ-Z","sector":null}],"committees":[{"committeeId":"HSAS03","sectors":["finance"]}]})).is_ok());
        for bad in [
            json!({}),
            json!({"tickers":[{"ticker":"ZZ"}]}),
            json!({"committees":[{"committeeId":"X2","sectors":[]}]}),
        ] {
            assert!(edits(&bad).is_err());
        }
    }
}
