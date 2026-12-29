use super::*;
use chrono::{NaiveDate, Weekday};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::io::{BufReader, BufWriter, Write};
use tokio_postgres::Transaction;

fn holidays(year: i32) -> Vec<(&'static str, NaiveDate)> {
    let day = |month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
    let nth =
        |month, weekday, n| NaiveDate::from_weekday_of_month_opt(year, month, weekday, n).unwrap();
    let mut dates = vec![
        ("New Year's Day", day(1, 1)),
        ("Martin Luther King Jr. Day", nth(1, Weekday::Mon, 3)),
        ("Washington's Birthday", nth(2, Weekday::Mon, 3)),
        (
            "Memorial Day",
            NaiveDate::from_weekday_of_month_opt(year, 5, Weekday::Mon, 5)
                .unwrap_or_else(|| nth(5, Weekday::Mon, 4)),
        ),
        ("Independence Day", day(7, 4)),
        ("Labor Day", nth(9, Weekday::Mon, 1)),
        ("Columbus Day", nth(10, Weekday::Mon, 2)),
        ("Veterans Day", day(11, 11)),
        ("Thanksgiving Day", nth(11, Weekday::Thu, 4)),
        ("Christmas Day", day(12, 25)),
    ];
    if year >= 2021 {
        dates.push(("Juneteenth", day(6, 19)));
    }
    dates
}

fn read(path: &Path) -> Result<Vec<Value>> {
    let file =
        BufReader::new(fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?);
    Ok(if path.extension().is_some_and(|s| s == "gz") {
        serde_json::from_reader(GzDecoder::new(file))?
    } else {
        serde_json::from_reader(file)?
    })
}

async fn calendar(tx: &Transaction<'_>, dir: &Path) -> Result<()> {
    let mut dates = Vec::new();
    for year in 1986..=2100 {
        for (title, date) in holidays(year) {
            dates.push(json!({"title":title,"utcStartDateTime":date}));
        }
    }
    for name in [
        "aphelion",
        "solstice",
        "equinox",
        "perihelion",
        "religiousDays",
    ] {
        dates.extend(read(&dir.join(format!("{name}.json")))?);
    }
    let count=tx.execute(r#"INSERT INTO "DateTime"(title,"utcStartDateTime","alwaysShow")
        SELECT DISTINCT d.title,d."utcStartDateTime",true FROM jsonb_populate_recordset(NULL::"DateTime",$1) d
        WHERE NOT EXISTS (SELECT FROM "DateTime" t WHERE t.title=d.title AND t."utcStartDateTime"=d."utcStartDateTime")"#,&[&Value::Array(dates)]).await?;
    println!("Calendar markers inserted: {count}");
    Ok(())
}

// Only static table names reach this function. Select writable columns
// from the database so omitted fields keep their PostgreSQL defaults.
async fn insert(tx: &Transaction<'_>, name: &str, rows: &[Value]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let table = tables::quote(name);
    let columns=tx.query("SELECT attname::text FROM pg_attribute WHERE attrelid=$1::text::regclass AND attnum>0 AND NOT attisdropped AND attgenerated='' ORDER BY attnum",&[&table]).await?;
    let mut names = Vec::new();
    let mut identity = false;
    for row in columns {
        let field: &str = row.get(0);
        if rows.iter().any(|v| v.get(field).is_some()) {
            identity |= field == "id";
            names.push(tables::quote(field));
        }
    }
    if names.is_empty() {
        return Err(format!("No usable fields for {name}").into());
    }
    let list = names.join(",");
    let sql = format!(
        "INSERT INTO {table} ({list}) SELECT {list} FROM jsonb_populate_recordset(NULL::{table}, $1) ON CONFLICT DO NOTHING"
    );
    let mut inserted = 0;
    // A company can reference a parent appearing later in the same file.
    for batch in rows.chunks(if name == "Company" { rows.len() } else { 500 }) {
        inserted += tx
            .execute(&sql, &[&Value::Array(batch.to_vec())])
            .await
            .map_err(|e| format!("{name}: {e:?}"))?;
    }
    if identity {
        tx.batch_execute(&format!("SELECT setval(pg_get_serial_sequence('{table}','id'),max(id)) FROM {table} HAVING count(*)>0")).await?;
    }
    println!("{name}: {inserted}/{} inserted", rows.len());
    Ok(())
}

fn pin(row: &mut Value) -> Result<()> {
    let user = row["user"]["id"]
        .as_i64()
        .or_else(|| row["userId"].as_i64())
        .ok_or("Missing pin author")?;
    row["userId"] = json!(user);
    if let (Some(lat), Some(lon)) = (row["latitude"].as_f64(), row["longitude"].as_f64()) {
        row["location"] = json!(format!("SRID=4326;POINT({lon} {lat})"));
    }
    for key in [
        "utcStartDateTime",
        "utcEndDateTime",
        "sourceStartDateTime",
        "sourceEndDateTime",
        "originalStartDate",
    ] {
        if let Some(date) = row[key].as_str()
            && (date.starts_with('-') || date.starts_with("0000-"))
        {
            let (year, rest) = date
                .trim_start_matches('-')
                .split_once('-')
                .ok_or("Malformed BC date")?;
            row[key] = json!(format!(
                "{:04}-{} BC",
                year.parse::<u32>()?.checked_add(1).ok_or("Year overflow")?,
                rest.trim_end_matches('Z').replace('T', " ")
            ));
        }
    }
    Ok(())
}

async fn public(tx: &Transaction<'_>, dir: &Path) -> Result<()> {
    if tx.query_one(r#"SELECT EXISTS(SELECT FROM "Pin") OR EXISTS(SELECT FROM "User") OR EXISTS(SELECT FROM "Company")"#,&[]).await?.get::<_,bool>(0){
        return Err("Public seeds require empty User, Pin and Company tables".into());
    }
    let users = read(&dir.join("seedUsersPublic.json"))?;
    tx.execute(r#"INSERT INTO "User"(id,"userName","firstName","lastName","pictureUrl",role,"utcCreatedDateTime")
        SELECT id,"userName","firstName","lastName","pictureUrl",coalesce(role,'user'),coalesce("utcCreatedDateTime",now())
        FROM jsonb_populate_recordset(NULL::"User",$1)"#,&[&Value::Array(users)]).await?;
    tx.batch_execute(r#"SELECT setval(pg_get_serial_sequence('"User"','id'),max(id)) FROM "User" HAVING count(*)>0;
        INSERT INTO "MediumType"(type) SELECT v FROM unnest(ARRAY['image','twitter','youtube']) v WHERE NOT EXISTS (SELECT FROM "MediumType" WHERE type=v)"#).await?;
    insert(tx, "Company", &read(&dir.join("seedCompanies.json"))?).await?;
    let mut pins = read(&dir.join("seedPins.json"))?;
    let mut related: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for row in &mut pins {
        pin(row)?;
        let id = row["id"].clone();
        for (key, name) in [
            ("media", "Medium"),
            ("merchants", "Merchant"),
            ("references", "PinReference"),
            ("ratings", "PinRating"),
            ("favorites", "Favorite"),
            ("likes", "Like"),
        ] {
            if let Some(Value::Array(items)) = row.as_object_mut().unwrap().remove(key) {
                for mut item in items {
                    if !item.is_object() {
                        return Err(format!("Expected a {name} object for pin {id}").into());
                    }
                    if name == "Medium" {
                        related
                            .entry("PinMedium")
                            .or_default()
                            .push(json!({"pinId":id,"mediumId":item["id"]}));
                    } else {
                        item["pinId"] = id.clone();
                    }
                    related.entry(name).or_default().push(item);
                }
            }
        }
    }
    insert(tx, "Pin", &pins).await?;
    drop(pins);
    for (table, rows) in related {
        insert(tx, table, &rows).await?;
    }
    for (file, table) in [
        ("Comments", "Comment"),
        ("CommentReactions", "CommentReaction"),
        ("Follows", "Follow"),
        ("CompanyFollows", "CompanyFollow"),
        ("UserBlocks", "UserBlock"),
        ("ThreadWatches", "ThreadWatch"),
        ("PinNotInterested", "PinNotInterested"),
        ("CompanyBlocks", "CompanyBlock"),
        ("PinDuplicates", "PinDuplicate"),
        ("AiFeedback", "AiFeedback"),
        ("PinUpdates", "PinUpdate"),
        ("Tags", "PinTag"),
        ("FlightPaths", "PinFlightPath"),
        ("Places", "PinPlace"),
        ("Series", "PinSeries"),
        ("EventInfo", "PinEventInfo"),
        ("Candidates", "PinCandidate"),
        ("Competitors", "PinCompetitor"),
        ("PinSentiments", "PinSentiment"),
        ("ProductPictures", "ProductPicture"),
        ("CompanyExecutives", "CompanyExecutive"),
    ] {
        let path = dir.join(format!("seed{file}.json"));
        if path.exists() {
            insert(tx, table, &read(&path)?).await?;
        }
    }
    tx.batch_execute(r#"SELECT "pinTagCacheRebuild"();SELECT "pinBaseCacheRebuild"()"#)
        .await?;
    Ok(())
}

async fn translations(tx: &Transaction<'_>, dir: &Path, save: bool) -> Result<()> {
    if save {
        // Require a fresh folder so stale parts can never be mixed with a new snapshot.
        fs::create_dir(dir)?;
        let mut last = (0i32, String::new());
        let mut part = 1;
        loop {
            let rows=tx.query(r#"SELECT to_jsonb(t) - 'shapes' FROM "PinTranslation" t WHERE ("pinId",locale)>($1,$2) ORDER BY "pinId",locale LIMIT 20000"#,&[&last.0,&last.1]).await?;
            if rows.is_empty() {
                break;
            }
            let path = dir.join(format!("seedTranslations.{part:03}.json.gz"));
            let mut out = GzEncoder::new(
                BufWriter::new(fs::File::create_new(path)?),
                Compression::best(),
            );
            out.write_all(b"[")?;
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    out.write_all(b",")?;
                }
                let v: Value = row.get(0);
                serde_json::to_writer(&mut out, &v)?;
                last = (
                    v["pinId"].as_i64().unwrap() as i32,
                    v["locale"].as_str().unwrap().into(),
                );
            }
            out.write_all(b"]")?;
            out.finish()?.flush()?;
            println!("Part {part}: {} translations", rows.len());
            part += 1;
        }
    } else {
        let mut files = Vec::new();
        for f in fs::read_dir(dir)? {
            let path = f?.path();
            if let Some(s) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("seedTranslations."))
                .and_then(|s| s.strip_suffix(".json.gz"))
            {
                files.push((s.parse::<usize>()?, path));
            }
        }
        files.sort();
        if files.is_empty() {
            let packed = dir.join("seedTranslations.json.gz");
            files.push((
                1,
                if packed.exists() {
                    packed
                } else {
                    dir.join("seedTranslations.json")
                },
            ));
        }
        for (i, (part, path)) in files.iter().enumerate() {
            if *part != i + 1 {
                return Err("Noncontiguous translation parts".into());
            }
            insert(tx, "PinTranslation", &read(path)?).await?;
        }
    }
    Ok(())
}

pub(super) async fn run(db: &mut Client, root: &Path, args: &[String], save: bool) -> Result<()> {
    let flags = parse(args, &[], &["dir", "only"])?;
    let dir = flags
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/backup"));
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .start()
        .await?;
    match (save, flags.get("only").map(String::as_str)) {
        (false, Some("public")) => public(&tx, &dir).await?,
        (false, Some("calendar")) => calendar(&tx, &dir).await?,
        (_, Some("translations")) => translations(&tx, &dir, save).await?,
        _ => return Err("Choose an explicit supported --only scope, see jobs --help".into()),
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_dates() {
        let mut v = json!({"user":{"id":3},"utcStartDateTime":"-002560-01-01T00:00:00.000Z","latitude":29.9,"longitude":31.1});
        pin(&mut v).unwrap();
        assert_eq!(v["utcStartDateTime"], "2561-01-01 00:00:00.000 BC");
        assert_eq!(v["location"], "SRID=4326;POINT(31.1 29.9)");
        assert_eq!(v["userId"], 3);
    }
    #[test]
    fn calendar_rules() {
        assert_eq!(holidays(2020).len(), 10);
        assert_eq!(holidays(2021).len(), 11);
        assert!(
            holidays(2021)
                .iter()
                .any(|d| d.1.to_string() == "2021-05-31")
        );
        assert!(
            holidays(2026)
                .iter()
                .any(|d| d.1.to_string() == "2026-11-26")
        );
    }
}
