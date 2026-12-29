//! Reviewed municipal centres and unverified election boundary research.
use super::*;
use tokio_postgres::Transaction;
const BEFORE: &str = r#"SELECT jsonb_build_object('title',p.title,'address',p.address,'latitude',ST_Y(p.location::geometry),'longitude',ST_X(p.location::geometry),
 'userId',p."userId",'sourceUrl',p."sourceUrl",'description',p.description,'longFormSummary',p."longFormSummary",'dateConfidence',p."dateConfidence",
 'utcStartDateTime',p."utcStartDateTime",'utcEndDateTime',p."utcEndDateTime",'parentId',p."parentId",
 'references',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM "PinReference" r WHERE r."pinId"=p.id),'[]'::jsonb))
 FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL FOR UPDATE"#;
const REASON: &str = "Supports the research findings or stated limitations. Does not establish a complete verified electoral geometry layer.";
fn list<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>> {
    Ok(v[k]
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or_else(|| format!("Expected non-empty {k}"))?)
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn wiki(e: &Value, old: &str) -> Result<String> {
    let day = required(e, "checkedAt")?.parse::<chrono::NaiveDate>()?;
    let start = format!("<h3>Boundary research — {day}</h3>");
    let end = format!("<!-- boundary-research-{day}-end -->");
    let mut section = format!(
        "{start}<p>Research checked {}. Boundary coverage remains unverified.</p>",
        day.format("%-d %B %Y")
    );
    for paragraph in list(e, "paragraphs")? {
        let p = paragraph
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Empty research paragraph")?;
        section.push_str(&format!("<p>{}</p>", escape(p)));
    }
    section.push_str("<p>Research sources:</p><ul>");
    for reference in list(e, "references")? {
        let url = required(reference, "url")?;
        https(url)?;
        let title = required(reference, "title")?;
        if title.chars().count() > 1024 || url.chars().count() > 4000 {
            return Err("Reference exceeds limits".into());
        }
        section.push_str(&format!(
            r#"<li><a href="{}">{}</a></li>"#,
            escape(url),
            escape(title)
        ));
    }
    section.push_str("</ul>");
    section.push_str(&end);
    match (old.find(&start), old.find(&end)) {
        (None, None) => Ok(format!("{old}\n{section}")),
        (Some(a), Some(b))
            if a < b && old.matches(&start).count() == 1 && old.matches(&end).count() == 1 =>
        {
            Ok(format!("{}{}{}", &old[..a], section, &old[b + end.len()..]))
        }
        _ => Err("Malformed boundary research markers".into()),
    }
}
fn point(e: &Value, pin: &Value) -> Result<Option<Point>> {
    https(required(e, "sourceUrl")?)?;
    if e.get("address").is_none() || e["address"] != pin["address"] {
        return Err("Address changed".into());
    }
    let mut coord = [0.; 2];
    for (i, (k, max)) in [("longitude", 180.), ("latitude", 90.)].iter().enumerate() {
        let n = e[*k]
            .as_f64()
            .filter(|n| n.abs() <= *max)
            .ok_or("Invalid centre coordinate")?;
        if !pin[*k].is_null() && !pin[*k].as_f64().is_some_and(|x| (x - n).abs() <= 1e-10) {
            return Err("Refusing to overwrite a location".into());
        }
        coord[i] = n;
    }
    Ok(pin["longitude"].is_null().then_some(coord))
}
async fn load(tx: &Transaction<'_>, id: i32) -> Result<Value> {
    Ok(tx
        .query_opt(BEFORE, &[&id])
        .await?
        .ok_or_else(|| format!("Missing pin {id}"))?
        .get(0))
}
async fn change(
    tx: &Transaction<'_>,
    id: i32,
    e: &Value,
    centres: bool,
    apply: bool,
) -> Result<Option<Value>> {
    let old = load(tx, id).await?;
    if required(e, "pinTitle")? != old["title"] {
        return Err(format!("Title mismatch for {id}").into());
    }
    let mut expected = old.clone();
    if centres {
        let Some([lon, lat]) = point(e, &old)? else {
            return Ok(None);
        };
        if apply {
            if tx.execute(r#"UPDATE "Pin" SET location=ST_SetSRID(ST_MakePoint($2::float8,$3::float8),4326)::geography WHERE id=$1 AND location IS NULL"#,&[&id,&lon,&lat]).await?!=1{return Err("Location changed".into())}
            let saved = load(tx, id).await?;
            if point(e, &saved)?.is_some() {
                return Err("Location readback failed".into());
            }
            for k in ["latitude", "longitude"] {
                expected[k] = saved[k].clone()
            }
            if expected != saved {
                return Err("Other pin fields changed".into());
            }
        }
    } else {
        let summary = wiki(e, old["longFormSummary"].as_str().unwrap_or_default())?;
        let mut seen = old["references"]
            .as_array()
            .ok_or("Invalid reference list")?
            .iter()
            .map(|r| text(r, "url"))
            .collect::<BTreeSet<_>>();
        let added = list(e, "references")?
            .iter()
            .filter(|r| seen.insert(text(r, "url")))
            .collect::<Vec<_>>();
        if added.is_empty() && old["longFormSummary"] == summary {
            return Ok(None);
        }
        if apply {
            tx.execute(
                r#"UPDATE "Pin" SET "longFormSummary"=$2 WHERE id=$1"#,
                &[&id, &summary],
            )
            .await?;
            expected["longFormSummary"] = json!(summary);
            for r in added {
                let row=tx.query_one(r#"INSERT INTO "PinReference" AS r ("pinId",url,title,confidence,reasoning) VALUES ($1,$2,$3,90,$4) RETURNING to_jsonb(r)"#,&[&id,&text(r,"url"),&text(r,"title"),&REASON]).await?;
                expected["references"]
                    .as_array_mut()
                    .unwrap()
                    .push(row.get(0))
            }
            if load(tx, id).await? != expected {
                return Err(format!("Research verification failed for {id}").into());
            }
        }
    }
    Ok(Some(old))
}
pub(super) async fn run(
    db: &mut Client,
    root: &Path,
    centres: bool,
    f: &Flags,
    write: bool,
) -> Result<()> {
    let path = match f.get("manifest").or_else(|| f.get("file")) {
        Some(s) => PathBuf::from(s),
        None if !centres => root.join("scripts/boundaries/research-pin-wikis-2026-10-25.json"),
        None => return Err("Pass --manifest FILE".into()),
    };
    let data = read(path)?;
    let mut entries = BTreeMap::new();
    for e in data
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Expected nonempty manifest")?
    {
        let id = e["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or("Expected positive pin ID")?;
        if entries.insert(id, e).is_some() {
            return Err("Repeated pin ID".into());
        }
    }
    let tx = db.transaction().await?;
    let mut report = vec![];
    let mut backups = BTreeMap::new();
    for (id, e) in entries {
        let before = change(&tx, id, e, centres, write).await?;
        report.push(json!({"pinId":id,"changed":before.is_some(),"verified":write,"checkedAt":chrono::Utc::now().to_rfc3339()}));
        if let Some(original) = before {
            backups.insert(id, original);
        }
    }
    if write && !backups.is_empty() {
        let dest = root.join(".scrape/geodata").join(format!(
            "research-before-{}-{}.json",
            chrono::Utc::now().timestamp_micros(),
            std::process::id()
        ));
        save(dest, &serde_json::to_value(backups)?)?;
        tx.commit().await?;
    } else {
        tx.rollback().await?
    }
    let value = Value::Array(report);
    if let Some(out) = f.get("out") {
        save(out, &value)?
    } else {
        println!("{value}")
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Value {
        json!({"pinTitle":"Fixture","checkedAt":"2026-10-25","paragraphs":["<Unverified>"],"references":[{"title":"Source & map","url":"https://example.org/map"}]})
    }
    #[test]
    fn markers() {
        let e = example();
        let old = "Existing content";
        let result = wiki(&e, old).unwrap();
        assert!(
            result.starts_with(old)
                && result.contains("&lt;Unverified&gt;")
                && result.contains("25 October 2026")
        );
        assert_eq!(wiki(&e, &result).unwrap(), result);
        assert!(wiki(&e, &result[..result.len() - 5]).is_err());
        assert!(wiki(&e, &format!("{result}{result}")).is_err());
    }
    #[test]
    fn coordinates() {
        let mut e = json!({"sourceUrl":"https://example.org","latitude":30.45,"longitude":-78.56,"address":null});
        assert_eq!(
            point(
                &e,
                &json!({"latitude":null,"longitude":null,"address":null})
            )
            .unwrap(),
            Some([-78.56, 30.45])
        );
        assert_eq!(point(&e, &e).unwrap(), None);
        assert!(point(&e, &json!({"latitude":40})).is_err());
        e["latitude"] = json!(100);
        assert!(point(&e, &e).is_err());
    }
    #[test]
    fn reviewed_manifests() -> Result<()> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("scripts/boundaries");
        if folder.exists() {
            for e in read(folder.join("research-pin-wikis-2026-10-25.json"))?
                .as_array()
                .unwrap()
            {
                wiki(e, "")?;
            }
            for name in [
                "backfill-centres-2026-10-25.prod.json",
                "backfill-centres-large2-2026-10-25.prod.json",
            ] {
                for e in read(folder.join(name))?.as_array().unwrap() {
                    assert!(point(e, &json!({"address":e["address"]}))?.is_some())
                }
            }
        }
        Ok(())
    }
    #[tokio::test]
    #[ignore = "isolated PostGIS database only"]
    async fn research_sql_cycle() -> Result<()> {
        let url = env::var("DATABASE_URL")?;
        let parsed = url::Url::parse(&url)?;
        assert_eq!(parsed.host_str(), Some("cp-rust-test-db"));
        assert_eq!(parsed.path(), "/chronopin");
        assert!(parsed.query().is_none());
        let (mut db, c) = tokio_postgres::connect(&url, NoTls).await?;
        tokio::spawn(c);
        let tx = db.transaction().await?;
        tx.batch_execute(r#"CREATE TEMP TABLE "Pin" (LIKE public."Pin" INCLUDING ALL);
 CREATE TEMP TABLE "PinReference" (LIKE public."PinReference" INCLUDING ALL);
 INSERT INTO "Pin"(title,"userId","utcStartDateTime","sourceUrl") VALUES('Fixture',104401,'2027-01-01','https://example.org/pin')"#).await?;
        let e = json!({"pinTitle":"Fixture","sourceUrl":"https://example.org/geo","latitude":30.45,"longitude":-78.56,"address":null});
        for (centres, entry) in [(true, e), (false, example())] {
            assert!(change(&tx, 1, &entry, centres, false).await?.is_some());
            assert!(change(&tx, 1, &entry, centres, true).await?.is_some());
            assert!(change(&tx, 1, &entry, centres, true).await?.is_none());
        }
        tx.rollback().await?;
        Ok(())
    }
}
