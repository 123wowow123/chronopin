use super::*;
use flate2::read::GzDecoder;
fn unpack(data: &[u8]) -> Result<Value> {
    Ok(serde_json::from_reader(GzDecoder::new(data))?)
}
const SETS: &[(&str, &str)] = &[
    ("ciders", "addBestAlcoholicCiders/CIDERS"),
    ("awards", "addCiderAndSnackAwards/ITEMS"),
    (
        "innovation",
        "addInnovationAwardProducts/INNOVATION_PRODUCTS",
    ),
    (
        "mainland",
        "addMainlandChinaFavorites/MAINLAND_CHINA_PRODUCTS",
    ),
    ("snacks", "enrichAllSnacksAndBeverages/ITEMS"),
    ("curate-cider", "curateOnlyTheBest/CIDER_UPDATES"),
    ("curate-ice", "curateOnlyTheBest/ICE_CREAM_UPDATES"),
    ("shelves", "distributeExceptionalProducts/SPECIALIZED"),
    (
        "exceptional",
        "distributeExceptionalProducts/EXCEPTIONAL_PINS",
    ),
    ("media", "addMediaToCiderAndSnacks/ITEMS"),
];
fn batch(key: &str) -> Result<Value> {
    let name = SETS
        .iter()
        .find(|(k, _)| *k == key)
        .ok_or("Unknown product batch")?
        .1;
    let mut data = unpack(include_bytes!("products.gz"))?;
    Ok(data.get_mut(name).ok_or("Missing dataset")?.take())
}
fn http(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "https" | "http")
            && u.username().is_empty()
            && u.password().is_none()
            && u.host_str().is_some()
    })
}
pub(super) async fn load(tx: &Transaction<'_>, data: Value) -> Result<u64> {
    let mut rows = vec![];
    for (key, item) in data.as_object().ok_or("Expected competitor catalog")? {
        let mut item = item.clone();
        if key.trim().is_empty()
            || item["name"].as_str().is_none_or(|n| n.trim().is_empty())
            || !item["imageUrl"].as_str().is_some_and(http)
            || !item["sourceUrl"].as_str().is_some_and(http)
            || (!item["pageUrl"].is_null() && !item["pageUrl"].as_str().is_some_and(http))
        {
            return Err(format!("Invalid competitor {key}").into());
        }
        item["key"] = json!(key);
        rows.push(item);
    }
    Ok(tx.execute(r#"INSERT INTO "CompetitorPicture" AS old(key,name,"imageUrl","sourceUrl","pageUrl")
 SELECT key,name,"imageUrl","sourceUrl","pageUrl" FROM jsonb_populate_recordset(NULL::"CompetitorPicture",$1)
 ON CONFLICT (key) DO UPDATE SET name=excluded.name,"imageUrl"=excluded."imageUrl","sourceUrl"=excluded."sourceUrl","pageUrl"=excluded."pageUrl"
 WHERE (old.name,old."imageUrl",old."sourceUrl",old."pageUrl") IS DISTINCT FROM (excluded.name,excluded."imageUrl",excluded."sourceUrl",excluded."pageUrl")"#,&[&json!(rows)]).await?)
}
async fn seed(tx: &Transaction<'_>, v: &Value, user: i32) -> Result<i32> {
    let url = v["sourceUrl"]
        .as_str()
        .filter(|s| http(s))
        .ok_or("Product source URL required")?;
    let title = v["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Missing product title")?;
    tx.execute("SELECT pg_advisory_xact_lock(hashtext($1))", &[&url])
        .await?;
    let existing=tx.query(r#"SELECT id,title FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&url]).await?;
    match existing.as_slice() {
        [pin] if pin.get::<_, &str>(1) == title => return Ok(pin.get(0)),
        [] => {}
        _ => return Err(format!("Conflicting source URL for {title}").into()),
    }
    let row=tx.query_one(r#"INSERT INTO "Pin" ("userId",title,"productName",description,"sourceUrl","utcStartDateTime","allDay","dateConfidence","dateConfidenceReasoning","longFormSummary",price,"priceCurrency","companyId")
 SELECT $1,x.title,x."productName",x.description,x."sourceUrl",x."utcStartDateTime",true,'confirmed',x."dateConfidenceReasoning",x."longFormSummary",x.price,x."priceCurrency",
 (SELECT id FROM "Company" WHERE name=$3::text::citext ORDER BY id LIMIT 1)
 FROM jsonb_populate_record(NULL::"Pin",$2) x RETURNING id"#,&[&user,v,&v["company"]["name"].as_str()]).await?;
    let pin: i32 = row.get(0);
    for (field, kind) in [("categories", "category"), ("tags", "topic")] {
        for name in v[field]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) VALUES ($1,$2::text,$3,'user') ON CONFLICT DO NOTHING"#,&[&pin,&name,&kind]).await?;
        }
    }
    for m in v["merchants"].as_array().into_iter().flatten() {
        let url = m["url"]
            .as_str()
            .filter(|s| http(s))
            .ok_or("Invalid merchant URL")?;
        tx.execute(
            r#"INSERT INTO "Merchant" ("pinId",label,url,price) VALUES($1,$2,$3,$4::float8)"#,
            &[&pin, &m["label"].as_str(), &url, &m["price"].as_f64()],
        )
        .await?;
    }
    for e in v["references"].as_array().into_iter().flatten() {
        if !e["url"].as_str().is_some_and(http) {
            return Err("Invalid reference".into());
        }
        tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning,"publishedDate") SELECT $1,url,title,confidence,reasoning,"publishedDate" FROM jsonb_populate_record(NULL::"PinReference",$2)"#,&[&pin,e]).await?;
    }
    for award in v["awards"].as_array().into_iter().flatten() {
        tx.execute(r#"INSERT INTO "PinAward" ("pinId",body,award,year,work,result,"sourceUrl") SELECT $1,body,award,year,work,result,"sourceUrl" FROM jsonb_populate_record(NULL::"PinAward",$2) ON CONFLICT DO NOTHING"#,&[&pin,award]).await?;
    }
    Ok(pin)
}
async fn reviews(tx: &Transaction<'_>, data: &Value) -> Result<u64> {
    let rows = data["entries"]
        .as_array()
        .or_else(|| data.as_array())
        .ok_or("Expected review entries")?;
    let mut n = 0;
    let mut seen = BTreeSet::new();
    for entry in rows {
        let table = entry["table"].as_str().ok_or("Need a table")?;
        let spec = shared::review_table(table)?;
        let url = entry["pinSourceUrl"]
            .as_str()
            .filter(|u| http(u))
            .ok_or("Use a stable pinSourceUrl")?;
        if !seen.insert((table, url)) {
            return Err("Ambiguous review catalog identity".into());
        }
        let matches=tx.query(r#"SELECT id FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&url]).await?;
        let [row] = matches.as_slice() else {
            return Err(format!("Expected one live pin for {url}").into());
        };
        let pin: i32 = row.get(0);
        let sql = format!(
            r#"SELECT reviews FROM "{table}" WHERE source<>'hand' AND "pinId"=$1 FOR UPDATE"#
        );
        let old: Value = tx.query_one(&sql, &[&pin]).await?.get(0);
        if entry.get("expectedReviews").is_some_and(|r| r != &old) {
            return Err(format!("Stale review revision for {pin}").into());
        }
        let updated = shared::reviews(&entry["reviews"], &old, spec.0 == "critic-reviews")?;
        if updated != old {
            let sql =
                format!(r#"UPDATE "{table}" SET reviews=$2,"checkedAt"=now() WHERE "pinId"=$1"#);
            n += tx.execute(&sql, &[&pin, &updated]).await?;
        }
    }
    Ok(n)
}
pub(super) async fn run(tx: &Transaction<'_>, cmd: &str, f: &Flags) -> Result<u64> {
    let file = f.get("file").map(|p| read(Path::new(p))).transpose()?;
    if cmd == "products:pictures-load" {
        return load(
            tx,
            match file {
                Some(data) => data,
                None => unpack(include_bytes!("competitorPictures.gz"))?,
            },
        )
        .await;
    }
    if cmd == "products:review-replay" {
        return reviews(tx, &file.ok_or("Missing --file")?).await;
    }
    let key = f.get("batch").map(String::as_str).unwrap_or("");
    let data = if let Some(v) = file { v } else { batch(key)? };
    if let Some(path) = f.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(path)?, &data)?;
        return Ok(0);
    }
    let mut changed = 0;
    let rows = data.as_array().ok_or("Expected products")?;
    for r in rows.iter().take(
        f.get("limit")
            .map(|s| s.parse())
            .transpose()?
            .unwrap_or(usize::MAX),
    ) {
        let n = if r["utcStartDateTime"].is_string() {
            let user = f
                .get("user-id")
                .ok_or("Specify --user-id for a product seed")?
                .parse::<i32>()?;
            tx.query_one(
                r#"SELECT id FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
                &[&user],
            )
            .await?;
            seed(tx, r, user).await?
        } else {
            let n = id(r
                .get("localId")
                .or_else(|| r.get("localPinId"))
                .unwrap_or(&r["pinId"]))?;
            locked(tx, n).await?;
            if !f.contains_key("local-ids") {
                return Err("ID-based archived updates require --local-ids after matching the local snapshot".into());
            }
            n
        };
        match key {
            "exceptional" => {
                changed+=tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) VALUES ($1,'Exceptional','topic','user') ON CONFLICT DO NOTHING"#,&[&n]).await?;
            }
            "shelves" => {
                changed+=tx.execute(r#"DELETE FROM "PinTag" WHERE "pinId"=$1 AND name='Electronics' AND EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=$1 AND t.name=$2::text::citext)"#,&[&n,&r["shelf"].as_str()]).await?;
            }
            "media" => {
                return Err(
                    "Export with --out for source and credit review before importing images".into(),
                );
            }
            "snacks" => {
                changed+=tx.execute(r#"UPDATE "Pin" p SET price=x.price,"priceCurrency"=x."priceCurrency","longFormSummary"=x."longFormSummary","dateConfidenceReasoning"=x."dateConfidenceReasoning" FROM jsonb_populate_record(NULL::"Pin",$2)x WHERE p.id=$1"#,&[&n,r]).await?;
            }
            _ => {}
        }
        if r["blurb"].is_string() {
            let mut input = r.clone();
            input["pinId"] = json!(n);
            let v = validate_blurb(&input)?;
            changed += save_blurb(tx, &v).await?;
        }
        if r["taste"].is_object() {
            shared::taste(tx, n, &r["taste"]).await?;
        }
    }
    Ok(changed)
}
#[test]
fn archive() {
    let mut count = 0;
    for (k, _) in SETS {
        count += batch(k).unwrap().as_array().unwrap().len();
    }
    assert_eq!(count, 130);
    assert!(
        unpack(include_bytes!("competitorPictures.gz"))
            .unwrap()
            .as_object()
            .unwrap()
            .len()
            > 500
    );
}
