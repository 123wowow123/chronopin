#[path = "imports/editorial.rs"]
mod editorial;
#[path = "imports/panels.rs"]
mod panels;
#[path = "imports/photos.rs"]
pub(super) mod photos;
#[path = "imports/products.rs"]
mod products;
use super::*;
use std::collections::BTreeSet;
use tokio_postgres::Transaction;
#[path = "imports/shared.rs"]
pub(crate) mod shared;

const PERF: &str = include_str!("imports/perf.json");
const FACTORY: &str = include_str!("imports/capability.json");
const RESORTS: &str = include_str!("imports/resorts.json");
fn id(v: &Value) -> Result<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or("Invalid pin ID".into())
}
fn read(p: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
pub(crate) fn validate_blurb(v: &Value) -> Result<Value> {
    let blurb = v["blurb"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 400)
        .ok_or("Expected 1–400 characters")?;
    let r = &v["rating"];
    if !r.is_null() {
        let max = r["max"]
            .as_f64()
            .filter(|n| *n > 0.)
            .ok_or("Missing maximum")?;
        if r["score"]
            .as_f64()
            .is_none_or(|x| !(0.0..=max).contains(&x))
            || r["source"].as_str().is_none_or(|s| s.trim().is_empty())
        {
            return Err("Invalid rating".into());
        }
    }
    for link in [&v["sourceUrl"], &r["url"]] {
        if !link.is_null()
            && !matches!(
                url::Url::parse(link.as_str().unwrap_or(""))
                    .map(|u| u.scheme().to_owned())
                    .as_deref(),
                Ok("https" | "http")
            )
        {
            return Err("Invalid source URL".into());
        }
    }
    Ok(
        json!({"pinId":id(&v["pinId"])?,"blurb":blurb,"sourceUrl":v["sourceUrl"],"ratingScore":r["score"],"ratingMax":r["max"],"ratingSource":r["source"].as_str().map(str::trim),"ratingUrl":r["url"]}),
    )
}
pub(crate) async fn save_blurb(tx: &Transaction<'_>, v: &Value) -> Result<u64> {
    Ok(tx.execute(r#"INSERT INTO "ProductBlurb" AS old
    ("pinId",blurb,"sourceUrl","ratingScore","ratingMax","ratingSource","ratingUrl")
    SELECT "pinId",blurb,"sourceUrl","ratingScore","ratingMax","ratingSource","ratingUrl"
    FROM jsonb_populate_record(NULL::"ProductBlurb",$1)
    ON CONFLICT ("pinId") DO UPDATE SET blurb=excluded.blurb,"sourceUrl"=excluded."sourceUrl",
    "ratingScore"=excluded."ratingScore","ratingMax"=excluded."ratingMax",
    "ratingSource"=excluded."ratingSource","ratingUrl"=excluded."ratingUrl","updatedAt"=now()
    WHERE (old.blurb,old."sourceUrl",old."ratingScore",old."ratingMax",old."ratingSource",old."ratingUrl")
    IS DISTINCT FROM (excluded.blurb,excluded."sourceUrl",excluded."ratingScore",excluded."ratingMax",excluded."ratingSource",excluded."ratingUrl")"#,&[v]).await?)
}
fn cars(dir: &Path) -> Result<Value> {
    let checked = read(&dir.join("chk.json"))?;
    let mut ok = BTreeSet::new();
    let evidence = |n: i32, v: &Value| -> Result<(i32, String, String)> {
        Ok((
            n,
            v["sourceUrl"].as_str().ok_or("Missing URL")?.into(),
            v["quote"].as_str().ok_or("Missing quote")?.into(),
        ))
    };
    for row in checked.as_array().ok_or("Expected review list")? {
        if row[2] == "ok" {
            ok.insert(evidence(id(&row[0])?, &row[1])?);
        }
    }
    let mut files = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    files.sort_by_key(|x| x.file_name());
    let mut data = json!({});
    for file in files {
        if !file.file_name().to_string_lossy().ends_with(".out.json") {
            continue;
        }
        for pin in read(&file.path())?["pins"]
            .as_array()
            .ok_or("Missing pins")?
        {
            let n = id(&pin["pinId"])?;
            let figures: Vec<_> = pin["figures"]
                .as_array()
                .ok_or("Missing figures")?
                .iter()
                .filter(|v| evidence(n, v).is_ok_and(|k| ok.contains(&k)))
                .collect();
            if figures.len() >= 2 {
                data[n.to_string()] = json!(figures)
            }
        }
    }
    Ok(data)
}
pub(crate) async fn lifecycle(tx: &Transaction<'_>) -> Result<Value> {
    let row=tx.query_one(r#"WITH goods AS (
 SELECT p.id,p."utcStartDateTime"<=now() AS released FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND nullif(p."productName",'') IS NOT NULL
 AND EXISTS (SELECT FROM "PinTagView" c WHERE c."pinId"=p.id AND c.kind<>'reserved' AND c.name=ANY(ARRAY['Electronics','Audio','Fashion','Watches','Gaming','Tabletop','Collectibles','Ice Cream','Snack','Alcoholic Drinks','Comics','Automotive','Product']::citext[]))
 AND NOT EXISTS(SELECT FROM "PinTagView" x WHERE x."pinId"=p.id AND x.name=ANY(ARRAY['Restaurant','Restaurant Opening','Top Restaurants','Movie','Festival','Conference']::citext[]))
 ), gone AS (DELETE FROM "PinTag" t USING goods g WHERE g.id=t."pinId" AND NOT g.released AND t.name='Released' AND t.source='user' AND t.kind<>'category' RETURNING "pinId"),
 added AS (INSERT INTO "PinTag" ("pinId",name,kind,source) SELECT id,tag,'topic','user' FROM goods CROSS JOIN (VALUES ('Announced'),('Released')) v(tag) WHERE tag='Announced' OR released ON CONFLICT ("pinId",name) DO NOTHING RETURNING "pinId")
 SELECT (SELECT count(*) FROM goods), (SELECT count(*) FROM (SELECT * FROM added EXCEPT SELECT * FROM gone) ids), (SELECT count(DISTINCT "pinId") FROM gone)"#,&[]).await?;
    Ok(
        json!({"goods":row.get::<_,i64>(0),"tagged":row.get::<_,i64>(1),"untagged":row.get::<_,i64>(2)}),
    )
}
async fn locked(tx: &Transaction<'_>, pin: i32) -> Result<()> {
    tx.query_opt(
        r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
        &[&pin],
    )
    .await?
    .ok_or_else(|| format!("Unknown pin {pin}"))?;
    Ok(())
}
async fn import(tx: &Transaction<'_>, cmd: &str, f: &Flags) -> Result<u64> {
    if matches!(
        cmd,
        "products:batch" | "products:pictures-load" | "products:review-replay"
    ) {
        return products::run(tx, cmd, f).await;
    }
    if cmd == "markets:contenders" {
        let data: Value = serde_json::from_str(include_str!("imports/contests.json"))?;
        let batch = &data[f.get("batch").ok_or("Use --batch")?];
        let url = batch["market"].as_str().ok_or("Unknown contest")?;
        let pin = if let Some(x) = f.get("pin") {
            x.parse::<i32>()?
        } else {
            id(&batch["pinId"])?
        };
        if let Some(path) = f.get("out") {
            serde_json::to_writer_pretty(fs::File::create_new(path)?, batch)?;
        }
        locked(tx, pin).await?;
        tx.query_opt(r#"SELECT 1 FROM "Pin" p WHERE id=$1 AND (p."sourceUrl"=$2 OR EXISTS (SELECT 1 FROM "PinReference" r WHERE r."pinId"=p.id AND r.url=$2))"#,&[&pin,&url]).await?.ok_or("Pin does not reference this market")?;
        if tx.query_opt(r#"SELECT 1 FROM "PinCandidate" WHERE "pinId"=$1 AND ("sourceUrl" IS DISTINCT FROM $2 OR "asOf">'2026-11-11' OR "workPinId" IS NOT NULL) LIMIT 1"#,&[&pin,&url]).await?.is_some(){return Err("Preserving revised or linked candidates".into());}
        let n = shared::contenders(tx, pin, &batch["rows"]).await?;
        corporate::contest(tx, pin, f, batch).await?;
        return Ok(n);
    }
    if cmd == "models:perf-tiles" {
        let data = read(Path::new(f.get("file").ok_or("Pass --file FILE")?))?;
        let pin = id(&data["pinId"])?;
        let value = shared::check("performance", &data, &Value::Null)?;
        if !value["tables"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|t| t["display"] == "tiles"))
        {
            return Err("Expected a tile table".into());
        }
        locked(tx, pin).await?;
        return Ok(tx.execute(r#"INSERT INTO "PinPerf" ("pinId",charts,tables,"checkedAt") VALUES($1,'[]'::jsonb,$2,now()) ON CONFLICT ("pinId") DO UPDATE SET tables=excluded.tables,"checkedAt"=now()"#,&[&pin,&value["tables"]]).await?);
    }
    if cmd == "models:personality" {
        return panels::run(tx, f).await;
    }
    if cmd.starts_with("jobs:") {
        return editorial::edit(tx, cmd, f).await;
    }
    if cmd == "tags:product-lifecycle" {
        let counts = lifecycle(tx).await?;
        return Ok(counts["tagged"].as_u64().unwrap() + counts["untagged"].as_u64().unwrap());
    }
    if cmd == "summarize:set" {
        let pin: i32 = f.get("pin").ok_or("Use --pin")?.parse()?;
        let summary = fs::read_to_string(f.get("file").ok_or("Use --file")?)?;
        let summary = summary.trim();
        if summary.is_empty() {
            return Err("Empty summary".into());
        }
        locked(tx, pin).await?;
        return Ok(tx.execute(r#"UPDATE "Pin" SET "longFormSummary"=$2,"utcUpdatedDateTime"=now() WHERE id=$1 AND "longFormSummary" IS DISTINCT FROM $2"#,&[&pin,&summary]).await?);
    }
    let limit = f
        .get("limit")
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    let data = if cmd == "sales:cars" {
        cars(Path::new(f.get("dir").ok_or("Use --dir")?))?
    } else if let Some(path) = f.get("file") {
        read(Path::new(path))?
    } else {
        serde_json::from_str(match cmd {
            "hardware:perf" => PERF,
            "factories:capability" => FACTORY,
            "hotels:prices" => RESORTS,
            _ => return Err("Use --file".into()),
        })?
    };
    let mut count = 0;
    if matches!(cmd, "sales:rows" | "sales:cars") {
        for (key, figures) in data
            .as_object()
            .ok_or("Expected pin ID to sales map")?
            .iter()
            .take(limit)
        {
            if figures.as_array().is_some_and(Vec::is_empty) {
                continue;
            }
            let pin = key.parse()?;
            locked(tx, pin).await?;
            shared::sales(tx, pin, figures).await?;
            count += 1;
        }
        return Ok(count);
    }
    for row in data.as_array().ok_or("Expected array")?.iter().take(limit) {
        match cmd {
            "products:blurbs" => {
                let v = validate_blurb(row)?;
                locked(tx, id(&v["pinId"])?).await?;
                count += save_blurb(tx, &v).await?;
            }
            "hardware:perf" => {
                let value = shared::check("performance", row, &Value::Null)?;
                let source = row["sourceUrl"].as_str().ok_or("Missing source URL")?;
                count+=tx.execute(r#"INSERT INTO "PinPerf" ("pinId",charts,tables,"checkedAt") SELECT id,$2,$3,now() FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL ON CONFLICT ("pinId") DO UPDATE SET charts=excluded.charts,tables=excluded.tables,"checkedAt"=now()"#,&[&source,&value["charts"],&value["tables"]]).await?;
            }
            "hotels:prices" => {
                let n = id(&row["pinId"])?;
                if matches!(n, 3404 | 3234) {
                    continue;
                }
                let low = row["low"]
                    .as_f64()
                    .filter(|n| *n > 0.)
                    .ok_or("Invalid lower bound")?;
                let high = row["high"]
                    .as_f64()
                    .filter(|n| *n >= low)
                    .ok_or("Invalid upper bound")?;
                let currency = row["currency"]
                    .as_str()
                    .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
                    .ok_or("Invalid currency")?;
                count+=tx.execute(r#"UPDATE "Pin" SET price=$2::float8,"priceLowerBound"=$2::float8,"priceUpperBound"=$3::float8,"priceCurrency"=$4 WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&n,&low,&high,&currency]).await?;
            }
            "factories:capability" => {
                if f.get("only").is_some_and(|key| row["key"] != *key) {
                    continue;
                }
                let n = id(&row["pinIds"]["local"])?;
                let Some(r)=tx.query_opt(r#"SELECT p.title,p."sourceUrl",f.profile FROM "Pin" p LEFT JOIN "PinFactory" f ON f."pinId"=p.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL FOR UPDATE OF p"#,&[&n]).await?else{continue};
                if row["title"] != r.get::<_, &str>(0)
                    || row["sourceUrl"] != json!(r.get::<_, Option<&str>>(1))
                {
                    return Err(format!("Factory identity changed for {n}").into());
                }
                let old = r.get::<_, Option<Value>>(2);
                if old.as_ref().is_some_and(|v| v["source"] == "hand") {
                    continue;
                }
                let v = shared::check("factory", &row["profile"], &json!({"profile":old}))?;
                count+=tx.execute(r#"INSERT INTO "PinFactory" ("pinId",profile) VALUES($1,$2) ON CONFLICT ("pinId") DO UPDATE SET profile=excluded.profile,"checkedAt"=now() WHERE "PinFactory".profile->>'source' IS DISTINCT FROM 'hand'"#,&[&n,&v["profile"]]).await?;
            }
            _ => return Err("Invalid import".into()),
        }
    }
    Ok(count)
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply", "dry-run", "local-ids"],
        &[
            "file",
            "pin",
            "dir",
            "limit",
            "only",
            "out",
            "ids",
            "batch",
            "user-id",
            "input",
            "public-url",
        ],
    )?;
    if cmd == "products:review-audit" {
        let data = editorial::audit(db).await?;
        if let Some(out) = f.get("out") {
            serde_json::to_writer_pretty(fs::File::create_new(out)?, &data)?
        } else {
            println!("{data}")
        }
        return Ok(());
    }
    if cmd == "summarize:dump" {
        let rows=db.query(r#"SELECT row_to_json(v) FROM (SELECT id,title,description,"sourceUrl","longFormSummary" FROM "Pin" WHERE "utcDeletedDateTime" IS NULL ORDER BY id) v"#,&[]).await?;
        let out = fs::File::create_new(f.get("out").ok_or("Use --out")?)?;
        serde_json::to_writer(
            out,
            &rows
                .iter()
                .map(|r| r.get::<_, Value>(0))
                .collect::<Vec<_>>(),
        )?;
        return Ok(());
    }
    let apply = f.contains_key("apply") && !f.contains_key("dry-run");
    if apply && env::var("CHRONOPIN_ENV").as_deref() == Ok("production") {
        return Err("These local imports target development databases".into());
    }
    if matches!(cmd, "markets:outcome-photos" | "products:picture-upload") {
        return photos::run(db, cmd, &f, apply).await;
    }
    let tx = db.transaction().await?;
    let count = import(&tx, cmd, &f).await?;
    if apply {
        tx.commit().await?
    } else {
        tx.rollback().await?
    }
    println!("{}", json!({"command":cmd,"rows":count,"applied":apply}));
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn telemetry() -> Result<()> {
        let v: Value = serde_json::from_str(include_str!("imports/telemetry.json"))?;
        let out = shared::check("performance", &v, &Value::Null)?;
        assert_eq!(v["tables"], out["tables"]);
        assert_eq!(out["tables"][0]["display"], "tiles");
        Ok(())
    }
    #[test]
    fn ratings() {
        assert!(
            validate_blurb(
                &json!({"pinId":1,"blurb":"Product","rating":{"score":8,"max":5,"source":"review"}})
            )
            .is_err()
        );
        assert_eq!(
            validate_blurb(&json!({"pinId":1,"blurb":"  Product "})).unwrap()["blurb"],
            "Product"
        );
    }
    #[test]
    fn curated() {
        for row in serde_json::from_str::<Value>(PERF)
            .unwrap()
            .as_array()
            .unwrap()
        {
            shared::check("performance", row, &Value::Null).unwrap();
        }
        for row in serde_json::from_str::<Value>(FACTORY)
            .unwrap()
            .as_array()
            .unwrap()
        {
            shared::check("factory", &row["profile"], &Value::Null)
                .unwrap_or_else(|e| panic!("{}: {e}", row["key"]));
        }
    }
}

#[path = "imports/dates.rs"]
pub(super) mod dates;
