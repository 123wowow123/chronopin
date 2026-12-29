use super::*;
use chrono::{TimeZone, Timelike};
use chrono_tz::America::New_York;
include!("odds.rs");
pub(super) fn ref_key(m: &Market) -> (&'static str, String) {
    (m.source, m.key.clone())
}
// Daily highs, lows and volume are consumed by the HTTP charts.
#[allow(dead_code)]
mod quotes {
    use super::*;
    use chrono::Duration;
    include!("quotes.rs");
    pub(super) async fn chart(symbol: &str, class: &str) -> Option<V> {
        request(symbol, class, "chart", "", 60).await
    }
    pub(super) async fn cap(symbol: &str) -> Option<f64> {
        let raw = request(symbol, "stocks", "summary", "", 3600).await?;
        number(&raw["summaryData"]["MarketCap"]["value"]).filter(|n| *n > 0.)
    }
}
fn span(raw: &str) -> Job<chrono::Duration> {
    let (value, unit) = raw
        .split_at_checked(raw.len().saturating_sub(1))
        .ok_or("Invalid stale span")?;
    let n = value.parse::<f64>()?
        * match unit {
            "m" => 60.,
            "h" => 3600.,
            "d" => 86400.,
            _ => return Err("Use --stale 90m, 6h or 2d".into()),
        };
    if !(0.0..=3153600000.).contains(&n) {
        return Err("Invalid stale span".into());
    }
    Ok(chrono::Duration::milliseconds((n * 1000.) as i64))
}
pub(super) async fn volume_job(db: &Client, args: &[String]) -> Job<()> {
    let (rest, ids) = selected(args, "--ids")?;
    let opts = super::parse(&rest, &["apply"], &["pause", "stale"])?;
    let apply = opts.contains_key("apply");
    let pause = number(&opts, "pause", 400)?;
    let stale = opts
        .get("stale")
        .map(|s| span(s))
        .transpose()?
        .map(|d| Utc::now() - d);
    let rows=db.query(r#"SELECT p.id,p.title,p."marketVolume",p."sourceUrl",ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY id) FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL
 AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND ($2::timestamptz IS NULL OR p."marketVolumeAt" IS NULL OR p."marketVolumeAt"<$2)
 AND (p."sourceUrl" ~* $3 OR EXISTS(SELECT FROM "PinReference" r WHERE r."pinId"=p.id AND r.url ~* $3)) ORDER BY p.id"#,&[&ids,&stale,&r"https?://(www\.)?(kalshi\.com|polymarket\.(com|us))/"]).await?;
    let mut changed = 0;
    for row in &rows {
        let id: i32 = row.try_get(0)?;
        let mut seen = HashSet::new();
        let mut values = vec![];
        for m in row
            .try_get::<_, Option<String>>(3)?
            .into_iter()
            .chain(row.try_get::<_, Vec<String>>(4)?)
            .filter_map(|u| parse(&u))
        {
            if seen.insert(ref_key(&m))
                && let Ok(Some(v)) = odds(m).await
            {
                values.push(v["volume"].as_f64().unwrap_or_default().max(0.))
            }
        }
        let before: Option<f64> = row.try_get(2)?;
        if values.is_empty() && (!seen.is_empty() || before.is_none()) {
            continue;
        }
        let dollars = (!values.is_empty()).then(|| values.iter().sum::<f64>());
        if apply {
            db.execute(r#"UPDATE "Pin" SET "marketVolume"=$2,"marketVolumeAt"=now() WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id,&dollars]).await?;
        }
        changed += 1;
        println!(
            "pin {id} {}: {before:?} -> {dollars:?}",
            row.try_get::<_, String>(1)?
        );
        tokio::time::sleep(Duration::from_millis(pause as u64)).await;
    }
    println!(
        "{} {changed} figures across {} cited pins",
        if apply { "Wrote" } else { "Would write" },
        rows.len()
    );
    Ok(())
}
fn listing(name: &str, hit: &V) -> bool {
    let norm = |s: &str| {
        s.to_lowercase()
            .replace('&', " and ")
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let wanted = norm(name);
    let actual = norm(txt(hit, "name"));
    !wanted.is_empty()&&txt(hit,"asset").eq_ignore_ascii_case("stocks")&&actual.starts_with(&wanted)&&actual[wanted.len()..].iter().all(|s|"group holdings holding co company corp corporation inc incorporated ltd limited plc sa ag nv se the class a b c common ordinary stock share shares american depositary depository receipt receipts ads adr each representing one new motor platforms technologies l p lp".split_whitespace().any(|w|w==s))
}
fn relation(raw: &str) -> Job<V> {
    let mut parts = raw.splitn(3, ':');
    let head = parts.next().unwrap_or_default();
    let (symbol, name) = head.split_once('=').unwrap_or((head, ""));
    let symbol = quotes::normalize(symbol).ok_or("Invalid stock symbol")?;
    let rel = parts
        .next()
        .filter(|s| matches!(*s, "related" | "supplier" | "competitor"))
        .ok_or("Expected SYMBOL[=name]:related|supplier|competitor:note")?;
    let note = parts.next().map(str::trim).filter(|s| !s.is_empty());
    Ok(json!({"symbol":symbol,"name":name.trim(),"relation":rel,"note":note}))
}
async fn relations(
    db: &mut Client,
    cid: i32,
    data: &[V],
    about: Option<&str>,
    origin: &str,
) -> Job<()> {
    let mut rows = vec![];
    for item in data {
        let symbol = quotes::normalize(txt(item, "symbol")).ok_or("Invalid stock symbol")?;
        let (class, quote) = quotes::identify(&symbol)
            .await
            .ok_or_else(|| format!("No quote for {symbol}"))?;
        let name = item["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(txt(&quote, "name"))
            .chars()
            .take(255)
            .collect::<String>();
        let rel = txt(item, "relation");
        if !matches!(rel, "related" | "supplier") && !(origin == "manual" && rel == "competitor") {
            return Err("Invalid company relation".into());
        }
        let note = item["note"]
            .as_str()
            .map(|s| s.chars().take(300).collect::<String>());
        rows.push((symbol, class, name, rel, note));
    }
    let tx = db.transaction().await?;
    if let Some(note) = about.map(str::trim).filter(|s| !s.is_empty()) {
        let note = note
            .trim_end_matches('.')
            .chars()
            .take(300)
            .collect::<String>();
        tx.execute(r#"UPDATE "Company" SET "tickerNote"=$2 WHERE id=$1 AND ($3::text='manual' OR "tickerNote" IS NULL)"#,&[&cid,&note,&origin]).await?;
    }
    for (symbol, class, name, rel, note) in rows {
        tx.execute(r#"INSERT INTO "CompanyRelation" ("companyId",symbol,name,"assetClass",relation,note,origin) VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT ("companyId",symbol) DO UPDATE SET name=excluded.name,"assetClass"=excluded."assetClass",relation=excluded.relation,note=excluded.note,origin=excluded.origin WHERE excluded.origin='manual' OR "CompanyRelation".origin<>'manual'"#,&[&cid,&symbol,&name,&class,&rel,&note,&origin]).await?;
    }
    if origin == "claude" || data.iter().any(|r| r["relation"] != "competitor") {
        tx.execute(
            r#"UPDATE "Company" SET "utcRelationsCheckedDateTime"=now() WHERE id=$1"#,
            &[&cid],
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
async fn lookup(db: &mut Client, company: i32, provider: Option<&Provider>) -> Job<()> {
    let row=db.query_one(r#"SELECT name::text,"tickerSymbol","utcTickerCheckedDateTime" IS NULL,"utcRelationsCheckedDateTime" IS NULL,coalesce("utcMarketCapCheckedDateTime"<now()-interval '7 days',true),"wikiUrl" FROM "Company" WHERE id=$1"#,&[&company]).await?;
    let name: &str = row.try_get(0)?;
    let mut own: Option<String> = row.try_get(1)?;
    if row.try_get::<_, bool>(2)? {
        let q = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>();
        if let Some(json) = external::json(
            &format!("https://api.nasdaq.com/api/autocomplete/slookup/10?search={q}"),
            600,
        )
        .await
            && let Some(data) = json["data"].as_array()
        {
            let symbol = data
                .iter()
                .find(|r| listing(name, r))
                .and_then(|r| quotes::normalize(txt(r, "symbol")));
            own=db.query_one(r#"UPDATE "Company" SET "tickerSymbol"=coalesce("tickerSymbol",$2),"utcTickerCheckedDateTime"=now() WHERE id=$1 RETURNING "tickerSymbol""#,&[&company,&symbol]).await?.try_get(0)?;
        }
    }
    if let Some(symbol) = own.as_deref()
        && row.try_get::<_, bool>(4)?
        && let Some(cap) = quotes::cap(symbol).await
    {
        db.execute(r#"UPDATE "Company" SET "marketCap"=$2::float8::bigint,"utcMarketCapCheckedDateTime"=now() WHERE id=$1"#,&[&company,&cap]).await?;
    }
    if row.try_get::<_,bool>(3)?&&let Some(provider)=provider&&let Some(v)=provider.generate("Identify directly related listed companies or suppliers. Return about (brief factual clause) and relations array, each with symbol, name, relation ('related' or 'supplier') and note. Do not guess.",json!({"company":name,"symbol":own,"wikiUrl":row.try_get::<_,Option<String>>(5)?})).await&&let Some(data)=v["relations"].as_array().filter(|a|a.len()<=8){
 relations(db,company,data,v["about"].as_str(),"claude").await?;
 }
    Ok(())
}
fn close(day: NaiveDate) -> Option<DateTime<Utc>> {
    day.and_hms_opt(16, 0, 0)?
        .and_local_timezone(New_York)
        .single()
        .map(|d| d.to_utc())
}
fn point(row: &V) -> Option<(DateTime<Utc>, f64)> {
    let t = Utc.timestamp_millis_opt(row["x"].as_i64()?).single()?;
    let wall = t
        .date_naive()
        .and_hms_opt(t.hour(), t.minute(), 0)?
        .and_local_timezone(New_York)
        .single()?;
    Some((wall.to_utc(), row["y"].as_f64()?))
}
async fn prices(db: &Client, id: i32) -> Job<()> {
    db.execute(r#"WITH candidates AS (
 SELECT p.id,c."tickerSymbol" AS symbol,c.name::text,'stocks' AS class,'company' AS relation,c."tickerNote" AS note FROM "Pin" p JOIN "Company" c ON c.id=p."companyId" WHERE p.id=$1 AND c."tickerSymbol" IS NOT NULL
 UNION ALL SELECT p.id,r.symbol,r.name,r."assetClass",r.relation,r.note FROM "Pin" p JOIN "CompanyRelation" r ON r."companyId"=p."companyId" WHERE p.id=$1 AND r.relation<>'competitor')
 INSERT INTO "PinTicker"("pinId",symbol,name,"assetClass",origin,relation,note) SELECT DISTINCT ON(symbol) id,symbol,name,class,'company',relation,note FROM candidates ORDER BY symbol,relation='company' DESC
 ON CONFLICT("pinId",symbol) DO UPDATE SET name=excluded.name,relation=excluded.relation,note=excluded.note WHERE "PinTicker".origin='company' AND "PinTicker"."utcRemovedDateTime" IS NULL AND ("PinTicker".name,"PinTicker".relation,"PinTicker".note) IS DISTINCT FROM (excluded.name,excluded.relation,excluded.note)"#,&[&id]).await?;
    db.execute(r#"INSERT INTO "PinTickerPrice" ("pinTickerId",kind) SELECT id,'posted' FROM "PinTicker" WHERE "pinId"=$1 AND "utcRemovedDateTime" IS NULL ON CONFLICT DO NOTHING"#,&[&id]).await?;
    db.execute(r#"INSERT INTO "PinTickerPrice" ("pinTickerId",kind,"utcStartDateTime",day) SELECT t.id,'start',p."utcStartDateTime",(p."utcStartDateTime" AT TIME ZONE CASE WHEN p."allDay" THEN 'UTC' ELSE 'America/New_York' END)::date FROM "PinTicker" t JOIN "Pin" p ON p.id=t."pinId" WHERE p.id=$1 AND t."utcRemovedDateTime" IS NULL ON CONFLICT DO NOTHING"#,&[&id]).await?;
    let now = Utc::now();
    for row in db.query(r#"SELECT r.id,t.symbol,t."assetClass",r.day,p."utcCreatedDateTime" FROM "PinTickerPrice" r JOIN "PinTicker" t ON t.id=r."pinTickerId" JOIN "Pin" p ON p.id=t."pinId" WHERE p.id=$1 AND t."utcRemovedDateTime" IS NULL AND r.price IS NULL AND (r."utcCheckedDateTime" IS NULL OR r."utcCheckedDateTime"<now()-interval '1 day')"#,&[&id]).await?{
 let day:Option<NaiveDate>=row.try_get(3)?;
 let instant:DateTime<Utc>=if let Some(day)=day{let Some(at)=close(day)else{continue};if at+chrono::Duration::minutes(30)>now{continue}at}else{row.try_get(4)?};
 let symbol:&str=row.try_get(1)?;let class:&str=row.try_get(2)?;
 let daily=quotes::history(symbol,class,1825).await;
 let mut found=daily.iter().filter_map(|b|Some((close(b.day)?,b.close))).filter(|(t,_)|*t<=instant).max_by_key(|p|p.0);
 if day.is_none()&&(now-instant).num_days()<7{
 if let Some(chart)=quotes::chart(symbol,class).await{
 for (at,price) in array(&chart["chart"]).iter().filter_map(point){if at<=instant&&found.is_none_or(|(t,_)|at>t){found=Some((at,price))}}
 }
 if found.is_none()&&now-instant<chrono::Duration::hours(1)&&let Some(q)=quotes::quote(symbol,class).await&&let Some(price)=q["price"].as_f64(){found=Some((now,price))}
 }
 if found.is_none()&&daily.is_empty(){continue}
 db.execute(r#"UPDATE "PinTickerPrice" SET price=$2::float8::numeric,"utcPriceDateTime"=$3,"utcCheckedDateTime"=now() WHERE id=$1 AND price IS NULL"#,&[&row.try_get::<_,i32>(0)?,&found.map(|p|p.1),&found.map(|p|p.0)]).await?;
 }
    Ok(())
}
pub(super) async fn stocks(db: &mut Client, args: &[String]) -> Job<()> {
    let (rest, ids) = selected(args, "--pin")?;
    let (rest, entries) = repeated(&rest, "--relate")?;
    let opts = super::parse(&rest, &["dry-run"], &["company", "about"])?;
    let manual = entries
        .iter()
        .map(|s| relation(s))
        .collect::<Job<Vec<_>>>()?;
    if opts.contains_key("company") != (opts.contains_key("about") || !manual.is_empty()) {
        return Err("Use --company with --about or --relate".into());
    }
    let company = if let Some(name) = opts.get("company") {
        let row = db
            .query_opt(r#"SELECT id FROM "Company" WHERE name=$1"#, &[name])
            .await?
            .ok_or("No such company")?;
        Some(row.try_get::<_, i32>(0)?)
    } else {
        None
    };
    let pins=db.query(r#"SELECT p.id,p."companyId",c.name::text,c."utcTickerCheckedDateTime" IS NULL FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" WHERE p."utcDeletedDateTime" IS NULL AND ($1::int IS NULL OR p."companyId"=$1) AND (cardinality($2::int[])=0 OR p.id=ANY($2)) AND (p."companyId" IS NOT NULL OR EXISTS(SELECT FROM "PinTicker" t WHERE t."pinId"=p.id AND t."utcRemovedDateTime" IS NULL)) ORDER BY p.id"#,&[&company,&ids]).await?;
    if opts.contains_key("dry-run") {
        let mut counts = BTreeMap::new();
        for p in &pins {
            if p.get::<_, bool>(3)
                && let Some(name) = p.get::<_, Option<&str>>(2)
            {
                *counts.entry(name).or_insert(0) += 1
            }
        }
        for (name, n) in &counts {
            println!("{name} ({n} pins)")
        }
        println!("{} companies to look up", counts.len());
        return Ok(());
    }
    if let Some(id) = company {
        relations(
            db,
            id,
            &manual,
            opts.get("about").map(String::as_str),
            "manual",
        )
        .await?
    }
    let provider = Provider::new();
    let mut seen = HashSet::new();
    for p in &pins {
        if let Some(c) = p.try_get::<_, Option<i32>>(1)?
            && seen.insert(c)
            && let Err(err) = lookup(db, c, provider.as_ref()).await
        {
            eprintln!("company {c} lookup failed: {err}")
        }
        prices(db, p.try_get(0)?).await?;
        if online() {
            tokio::time::sleep(Duration::from_millis(400)).await
        }
    }
    println!("{} pins synced", pins.len());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn market_filters() {
        assert_eq!(span("1.5h").unwrap().num_minutes(), 90);
        assert!(span("-1h").is_err());
        assert!(listing(
            "Sony",
            &json!({"asset":"stocks","name":"Sony Group Corporation American Depositary Shares"})
        ));
        assert!(!listing(
            "Sony",
            &json!({"asset":"stocks","name":"Sony Example Incorporated"})
        ));
        assert_eq!(
            relation("ABC=Acme:supplier:supply:part").unwrap()["note"],
            "supply:part"
        );
        assert!(relation("XYZ:invented:no").is_err());
        assert_eq!(close("2026-01-06".parse().unwrap()).unwrap().hour(), 21);
        assert_eq!(close("2026-07-06".parse().unwrap()).unwrap().hour(), 20);
    }
}
