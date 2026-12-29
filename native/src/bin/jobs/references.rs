use super::*;
use chrono::NaiveDate;
use std::collections::HashSet;
use url::Url;

fn read(flags: &Flags, key: &str) -> Result<Vec<Value>> {
    let input = match (flags.get("file"), flags.get(key)) {
        (Some(path), None) => fs::read_to_string(path)?,
        (None, Some(data)) => data.clone(),
        _ => return Err(format!("Provide one of --file or --{key}").into()),
    };
    Ok(serde_json::from_str(&input)?)
}

pub async fn list(db: &Client, args: &[String], reasoning: bool) -> Result<()> {
    let flags = parse(args, &[], &["batch", "of", "below", "out"])?;
    let number = |key: &str, default: &str| {
        flags
            .get(key)
            .map(String::as_str)
            .unwrap_or(default)
            .parse::<usize>()
    };
    let batch = number("batch", "0")?;
    let total = number("of", "1")?;
    if batch >= total {
        return Err("Use zero-based --batch smaller than --of".into());
    }
    let below = i64::try_from(number("below", "2")?)?;
    let sql = r#"SELECT row_to_json(q) FROM (
      SELECT p.id,p.title,p.description,p."sourceUrl",p."dateConfidence",
        to_char(p."utcStartDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS "utcStartDateTime",
        to_char(p."utcEndDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS "utcEndDateTime",
        coalesce(json_agg(json_build_object('url',r.url,'confidence',r.confidence))
          FILTER(WHERE r.id IS NOT NULL),'[]') AS "references"
      FROM "Pin" p LEFT JOIN "User" u ON u.id=p."userId" LEFT JOIN "PinReference" r ON r."pinId"=p.id
      WHERE p."utcDeletedDateTime" IS NULL AND coalesce(u.email,'') !~* '^e2e-[a-z0-9-]+@example\.com$'
      GROUP BY p.id HAVING count(r.id)<$1 ORDER BY p.id) q"#;
    let missing = r#"SELECT row_to_json(q) FROM (
      SELECT p.id,p.title,p.description,p."sourceUrl",p."dateConfidence",p."dateConfidenceReasoning",
        to_char(p."utcStartDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS "utcStartDateTime",
        to_char(p."utcEndDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS "utcEndDateTime",
        json_agg(json_build_object('id',r.id,'url',r.url,'title',r.title,'confidence',r.confidence,
         'publishedDate',r."publishedDate",'startDate',r."startDate",'endDate',r."endDate") ORDER BY r.confidence DESC) AS "references"
      FROM "Pin" p JOIN "User" u ON u.id=p."userId" JOIN "PinReference" r ON r."pinId"=p.id
      WHERE p."utcDeletedDateTime" IS NULL AND r.reasoning IS NULL AND u.email !~* '^e2e-[a-z0-9-]+@example\.com$'
      GROUP BY p.id ORDER BY p.id) q"#;
    let rows = if reasoning {
        db.query(missing, &[]).await?
    } else {
        db.query(sql, &[&below]).await?
    };
    let output = rows
        .into_iter()
        .skip(batch)
        .step_by(total)
        .map(|r| r.get::<_, Value>(0))
        .collect::<Vec<_>>();
    let result = serde_json::to_string_pretty(&output)?;
    if let Some(path) = flags.get("out") {
        fs::write(path, result)?;
    } else {
        println!("{result}");
    }
    Ok(())
}

fn trimmed(v: &Value, max: usize) -> Option<String> {
    let text = v.as_str()?.trim();
    (!text.is_empty()).then(|| text.chars().take(max).collect())
}

pub async fn explain(db: &mut Client, args: &[String]) -> Result<()> {
    let items = read(&parse(args, &[], &["file", "items"])?, "items")?;
    let tx = db.transaction().await?;
    let mut updated = 0;
    for item in &items {
        let Some(id) = item["id"].as_i64().and_then(|x| i32::try_from(x).ok()) else {
            continue;
        };
        let Some(text) = trimmed(&item["reasoning"], 2000) else {
            continue;
        };
        updated += tx
            .execute(
                r#"UPDATE "PinReference" SET reasoning=$1 WHERE id=$2 AND reasoning IS NULL"#,
                &[&text, &id],
            )
            .await?;
    }
    tx.commit().await?;
    println!(
        "Updated {updated} references, skipped {}",
        items.len() as u64 - updated
    );
    Ok(())
}

fn key(address: &str) -> Option<String> {
    let u = Url::parse(address.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host_str()?;
    let mut key = format!(
        "{}{}",
        host.strip_prefix("www.").unwrap_or(host),
        u.path().trim_end_matches('/')
    );
    if let Some(q) = u.query().filter(|s| !s.is_empty()) {
        key.push('?');
        key.push_str(q);
    }
    Some(key)
}
fn day(value: &Value) -> Option<NaiveDate> {
    let s = value.as_str()?;
    (s.len() == 10).then(|| s.parse().ok()).flatten()
}

#[derive(Debug)]
struct Candidate {
    url: String,
    title: Option<String>,
    confidence: i16,
    published: Option<NaiveDate>,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    reason: Option<String>,
}
fn fresh(items: Vec<Value>, source: Option<String>, existing: Vec<String>) -> Vec<Candidate> {
    let room = 5usize.saturating_sub(existing.len());
    let mut seen = existing
        .into_iter()
        .chain(source)
        .filter_map(|s| key(&s))
        .collect::<HashSet<_>>();
    let mut rows = Vec::new();
    for item in items {
        let Some(url) = item["url"].as_str().map(str::trim) else {
            continue;
        };
        let Some(k) = key(url) else {
            continue;
        };
        let Some(conf) = item["confidence"]
            .as_f64()
            .or_else(|| item["confidence"].as_str()?.parse().ok())
            .map(f64::round)
        else {
            continue;
        };
        if !(70.0..=100.0).contains(&conf) || !seen.insert(k) {
            continue;
        }
        let start = day(&item["startDate"]);
        let end = day(&item["endDate"]).filter(|d| start.is_none_or(|s| *d >= s));
        rows.push(Candidate {
            url: url.to_string(),
            title: trimmed(&item["title"], 1024),
            confidence: conf as i16,
            published: day(&item["publishedDate"]),
            start,
            end,
            reason: trimmed(&item["reasoning"], 2000),
        });
    }
    rows.sort_by_key(|r| -r.confidence);
    rows.truncate(room);
    rows
}

pub async fn apply(db: &mut Client, args: &[String]) -> Result<()> {
    let flags = parse(args, &[], &["id", "file", "refs", "time-zone"])?;
    let id = flags.get("id").ok_or("Provide --id")?.parse::<i32>()?;
    let zone = flags
        .get("time-zone")
        .cloned()
        .or_else(|| env::var("TZ").ok())
        .unwrap_or_else(|| "UTC".to_string());
    let items = read(&flags, "refs")?;
    let tx = db.transaction().await?;
    let pin=tx.query_opt(r#"SELECT "sourceUrl" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await?.ok_or("No active pin for --id")?;
    let existing = tx
        .query(r#"SELECT url FROM "PinReference" WHERE "pinId"=$1"#, &[&id])
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    let chosen = fresh(items, pin.get(0), existing);
    for item in &chosen {
        tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,"publishedDate","startDate","endDate",reasoning)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8)"#,&[&id,&item.url,&item.title,&item.confidence,&item.published,&item.start,&item.end,&item.reason]).await?;
    }
    if !chosen.is_empty() {
        tx.execute(include_str!("reference_dates.sql"), &[&id, &zone])
            .await?;
    }
    tx.commit().await?;
    println!("Added {} references to pin {id}", chosen.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deduplication() {
        let refs = fresh(
            vec![
                json!({"url":"https://www.source.org/page/","confidence":99}),
                json!({"url":"https://old.org/a#top","confidence":90}),
                json!({"url":"https://new.org/","confidence":75}),
                json!({"url":"https://new.org","confidence":95}),
            ],
            Some("http://source.org/page".into()),
            vec!["https://old.org/a".into()],
        );
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].confidence, 75);
    }
    #[test]
    fn limit_and_dates() {
        let refs = fresh(
            vec![
                json!({"url":"ftp://ignored.org","confidence":98}),
                json!({"url":"https://low.org","confidence":69}),
                json!({"url":"https://b.org","confidence":75}),
                json!({"url":"https://c.org","confidence":90,"startDate":"2026-07-03","endDate":"2026-07-02"}),
            ],
            None,
            vec!["a".into(), "b".into(), "c".into(), "d".into()],
        );
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].confidence, 90);
        assert!(refs[0].start.is_some());
        assert!(refs[0].end.is_none());
    }
}
