use super::*;
#[path = "sentiment/model.rs"]
mod model;
#[path = "sentiment/production.rs"]
mod production;
use std::os::unix::fs::OpenOptionsExt;
use tokio_postgres::Transaction;

pub(super) const TABLES: [&str; 9] = [
    "PinTaste",
    "PinCarPerf",
    "PinGasCarPerf",
    "PinAircraftPerf",
    "PinLlmPerf",
    "PinVideoPerf",
    "PinHotel",
    "PinDining",
    "PinCriticReview",
];
const HASH: &str =
    r#"encode(sha256(convert_to(p.title||E'\n'||coalesce(p.description,''),'UTF8')),'hex')"#;
fn product(text: &str) -> Option<String> {
    let clean = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect::<String>();
    (!matches!(clean.to_lowercase().as_str(), "" | "none" | "null" | "n/a")).then_some(clean)
}
fn score(v: &Value) -> Option<f64> {
    v.as_f64()
        .map(|n| (n.clamp(-1., 1.) * 100. + 0.5).floor() / 100.)
}
fn id(v: &Value) -> Option<i32> {
    i32::try_from(v.as_i64()?).ok().filter(|&n| n > 0)
}
pub(super) async fn pending(
    db: &Client,
    limit: i64,
    only: Option<&str>,
    products: bool,
) -> Result<Value> {
    let mut out = json!({"remaining":{}});
    if only.is_none_or(|k| k == "pins") {
        let filter = if products {
            r#"s."textHash"=h AND s."productHash" IS DISTINCT FROM h"#
        } else {
            r#"s."textHash" IS DISTINCT FROM h"#
        };
        let q = format!(
            r#"SELECT p.id,p."companyId",c.name::text,p.title::text,coalesce(p.description,'')::text,h,count(*) OVER()
FROM "Pin" p JOIN "Company" c ON c.id=p."companyId" LEFT JOIN "PinSentiment" s ON s."pinId"=p.id CROSS JOIN LATERAL(SELECT {HASH} AS h) hash
WHERE p."utcDeletedDateTime" IS NULL AND {filter} ORDER BY p.id LIMIT $1"#
        );
        let mut known = json!({});
        let mut pins = vec![];
        let mut total = 0_i64;
        for row in db.query(&q, &[&limit]).await? {
            total = row.get(6);
            let company: &str = row.get(2);
            if known.get(company).is_none() {
                let labels=db.query(r#"SELECT s.product::text FROM "PinSentiment" s JOIN "Pin" p ON p.id=s."pinId" WHERE p."companyId"=$1 AND p."utcDeletedDateTime" IS NULL AND s.product IS NOT NULL GROUP BY s.product ORDER BY count(*) DESC,s.product LIMIT 40"#,&[&row.get::<_,i32>(1)]).await?;
                known[company] = json!(
                    labels
                        .iter()
                        .map(|r| r.get::<_, &str>(0))
                        .collect::<Vec<_>>()
                );
            }
            let hash: &str = row.get(5);
            pins.push(json!({"id":row.get::<_,i32>(0),"company":company,"companyId":row.get::<_,i32>(1),"title":row.get::<_,&str>(3),"summary":row.get::<_,&str>(4),"textHash":if products{hash}else{&hash[..12]}}));
        }
        out["pinRubric"] = json!(include_str!("pin_sentiment.txt").trim());
        out["knownProducts"] = known;
        out["remaining"]["pins"] = json!(total.saturating_sub(limit).max(0));
        out["pins"] = json!(pins);
    }
    if only.is_none_or(|k| k == "comments") {
        let q = r#"SELECT jsonb_strip_nulls(jsonb_build_object('id',c.id,'pin',p.title,'text',c.text,'replyingTo',a.text)),count(*) OVER()
FROM "Comment" c JOIN "Pin" p ON p.id=c."pinId" LEFT JOIN "Comment" a ON a.id=c."parentCommentId" AND a."utcDeletedDateTime" IS NULL
WHERE c.sentiment IS NULL AND c."utcDeletedDateTime" IS NULL ORDER BY c."utcCreatedDateTime",c.id LIMIT $1"#;
        let rows = db.query(q, &[&limit]).await?;
        let total = rows.first().map_or(0, |r| r.get::<_, i64>(1));
        out["commentRubric"] = json!(include_str!("comment_sentiment.txt").trim());
        out["remaining"]["comments"] = json!((total - limit).max(0));
        out["comments"] = json!(
            rows.iter()
                .map(|r| r.get::<_, Value>(0))
                .collect::<Vec<_>>()
        );
    }
    if only.is_none_or(|k| k == "reviews") {
        let mut list = vec![];
        let mut total = 0_i64;
        for table in TABLES {
            let q = format!(
                r#"SELECT jsonb_build_object('table','{table}','pinId',t."pinId",'pin',p.title,'url',r->'url','title',r->'title','publishedDate',r->'publishedDate','quote',r->'quote'),count(*) OVER()
FROM "{table}" t JOIN "Pin" p ON p.id=t."pinId" CROSS JOIN LATERAL jsonb_array_elements(t.reviews) r
WHERE p."utcDeletedDateTime" IS NULL AND r->>'sentiment' IS NULL AND r->>'quote'<>'' AND r->>'publishedDate'<>'' ORDER BY t."checkedAt" DESC,t."pinId" LIMIT $1"#
            );
            let n = (limit - list.len() as i64).max(1);
            let rows = db.query(&q, &[&n]).await?;
            total += rows.first().map_or(0, |r| r.get::<_, i64>(1));
            if list.len() < (limit as usize) {
                list.extend(rows.iter().map(|r| r.get::<_, Value>(0)))
            }
        }
        out["reviewRubric"] = json!(include_str!("review_sentiment.txt").trim());
        out["remaining"]["reviews"] = json!((total - limit).max(0));
        out["reviews"] = Value::Array(list);
    }
    Ok(out)
}
async fn pin(tx: &Transaction<'_>, v: &Value, products: bool) -> Result<bool> {
    let (Some(pin), Some(hash)) = (
        id(&v["id"]),
        v["textHash"]
            .as_str()
            .filter(|h| (12..=64).contains(&h.len())),
    ) else {
        return Ok(false);
    };
    let sql = format!(
        r#"SELECT {HASH} FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL AND p."companyId" IS NOT NULL FOR UPDATE"#
    );
    let Some(row) = tx.query_opt(&sql, &[&pin]).await? else {
        return Ok(false);
    };
    let current: &str = row.get(0);
    if !current.starts_with(hash) {
        return Ok(false);
    }
    let name = v["product"].as_str().and_then(product);
    if products {
        if !v["product"].is_string() && !matches!(v.get("product"), Some(Value::Null)) {
            return Ok(false);
        }
        return Ok(tx.execute(r#"UPDATE "PinSentiment" SET product=$2,"productHash"=$3 WHERE "pinId"=$1 AND "textHash"=$3"#,&[&pin,&name,&current]).await?==1);
    }
    let Some(value) = score(&v["sentiment"]) else {
        return Ok(false);
    };
    let product_hash = v["product"].is_string().then_some(current);
    tx.execute(r#"INSERT INTO "PinSentiment" ("pinId",sentiment,"textHash","utcScoredDateTime",product,"productHash") VALUES($1,$2,$3,now(),$4,$5)
ON CONFLICT ("pinId") DO UPDATE SET sentiment=excluded.sentiment,"textHash"=excluded."textHash","utcScoredDateTime"=now(),product=excluded.product,"productHash"=excluded."productHash""#,&[&pin,&(value as f32),&current,&name,&product_hash]).await?;
    Ok(true)
}
async fn review(tx: &Transaction<'_>, v: &Value) -> Result<bool> {
    let (Some(table), Some(pin), Some(url), Some(value)) = (
        v["table"].as_str().filter(|s| TABLES.contains(s)),
        id(&v["pinId"]),
        v["url"].as_str(),
        score(&v["sentiment"]),
    ) else {
        return Ok(false);
    };
    let sql = format!(r#"SELECT reviews FROM "{table}" WHERE "pinId"=$1 FOR UPDATE"#);
    let Some(row) = tx.query_opt(&sql, &[&pin]).await? else {
        return Ok(false);
    };
    let mut reviews: Value = row.get(0);
    let mut changed = false;
    for item in reviews.as_array_mut().into_iter().flatten() {
        if item["url"] == url
            && item["sentiment"].is_null()
            && v.get("quote").is_none_or(|q| q == &item["quote"])
            && v.get("title").is_none_or(|q| q == &item["title"])
        {
            item["sentiment"] = json!(value);
            changed = true;
        }
    }
    if changed {
        tx.execute(
            &format!(r#"UPDATE "{table}" SET reviews=$2 WHERE "pinId"=$1"#),
            &[&pin, &reviews],
        )
        .await?;
    }
    Ok(changed)
}
pub(super) async fn record(
    db: &mut Client,
    v: &Value,
    job: Option<i32>,
    products: bool,
    dry: bool,
) -> Result<Value> {
    let tx = db.transaction().await?;
    let mut skipped = 0;
    let mut counts = json!({});
    let mut saved = 0;
    for kind in ["pins", "comments", "reviews"] {
        let mut n = 0;
        for item in v[kind].as_array().into_iter().flatten() {
            let ok = match kind {
                "pins" => pin(&tx, item, products).await?,
                "reviews" => review(&tx, item).await?,
                _ => {
                    if let (Some(id), Some(text), Some(value)) = (
                        id(&item["id"]),
                        item["text"].as_str(),
                        score(&item["sentiment"]),
                    ) {
                        tx.execute(r#"UPDATE "Comment" SET sentiment=$2 WHERE id=$1 AND text=$3 AND "utcDeletedDateTime" IS NULL"#,&[&id,&(value as f32),&text]).await?==1
                    } else {
                        false
                    }
                }
            };
            if ok { n += 1 } else { skipped += 1 }
        }
        counts[kind] = json!(n);
        saved += n;
    }
    counts["skipped"] = json!(skipped);
    if saved > 0
        && let Some(job) = job
    {
        let action = json!([{"tool":"record_sentiment","at":chrono::Utc::now(),"detail":format!("Scored {saved} records, skipped {skipped}")}]);
        if tx.execute(r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,&[&job,&action]).await?!=1{return Err("Run closed".into())}
    }
    if dry {
        tx.rollback().await?
    } else {
        tx.commit().await?
    }
    Ok(counts)
}
fn export(path: &str, data: &Value) -> Result<()> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    serde_json::to_writer_pretty(file, data)?;
    Ok(())
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let (f, files) = production::flags(args)?;
    if f.contains_key("prod") {
        if cmd != "companies:sentiment" {
            return Err("Use --prod with companies:sentiment".into());
        }
        return production::sync(db, &f, files).await;
    }
    let kind = match cmd {
        "companies:sentiment" => "pins",
        "comments:sentiment" => "comments",
        _ => "reviews",
    };
    let products = f.contains_key("products");
    if products && kind != "pins" {
        return Err("--products requires companies:sentiment".into());
    }
    if let Some(file) = f.get("apply") {
        if f.contains_key("export") || f.contains_key("limit") {
            return Err("Use --apply separately".into());
        }
        let items: Vec<Value> = serde_json::from_reader(fs::File::open(file)?)?;
        println!(
            "{}",
            record(
                db,
                &json!({(kind):items}),
                None,
                products,
                f.contains_key("dry-run")
            )
            .await?
        );
        return Ok(());
    }
    let limit = f
        .get("limit")
        .map(|s| s.parse::<i64>())
        .transpose()?
        .unwrap_or(100000)
        .clamp(1, 100000);
    let data = pending(db, limit, Some(kind), products).await?;
    println!(
        "{} {kind} pending, {} remaining",
        data[kind].as_array().unwrap().len(),
        data["remaining"][kind]
    );
    if f.contains_key("dry-run") {
        return Ok(());
    }
    if let Some(path) = f.get("export") {
        let mut report = data;
        if kind == "pins" {
            report["rubric"] = report["pinRubric"].clone();
            report["answer"] = json!(if products {
                "Return [{id,product,textHash}] using the full exported hash, product empty for none."
            } else {
                "Return [{id,sentiment,product,textHash}] using each exported hash."
            });
            let known = report["knownProducts"].clone();
            for row in report["pins"].as_array_mut().unwrap() {
                row["knownProducts"] = known[row["company"].as_str().unwrap()].clone();
            }
        }
        return export(path, &report);
    }
    model::score_all(db, &f, &data, kind, products).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized() {
        assert_eq!(product("  Widget   5 "), Some("Widget 5".into()));
        assert_eq!(product("N/A"), None);
        assert_eq!(product(&"x".repeat(90)).unwrap().len(), 80);
    }
    #[test]
    fn scores() {
        assert_eq!(score(&json!(-8)), Some(-1.));
        assert_eq!(score(&json!(0.556)), Some(0.56));
        assert_eq!(score(&json!("1")), None);
    }
}
