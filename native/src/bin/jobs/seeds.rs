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

const CALENDAR_FILES: [&str; 5] = [
    "aphelion.json",
    "solstice.json",
    "perihelion.json",
    "equinox.json",
    "religiousDays.json",
];

// Read the small public reference files before starting a potentially large
// private export. Keep these exact bytes until the snapshot is complete.
fn calendar_inputs(dir: &Path) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut files = Vec::new();
    for name in CALENDAR_FILES {
        let path = dir.join(name);
        let data = fs::read(&path).map_err(|e| {
            format!(
                "{}: {e}. Provide --calendar-dir for a full backup.",
                path.display()
            )
        })?;
        let records: Vec<Value> =
            serde_json::from_slice(&data).map_err(|e| format!("{}: {e}", path.display()))?;
        if records
            .iter()
            .any(|r| !r["title"].is_string() || !r["utcStartDateTime"].is_string())
        {
            return Err(format!("Invalid calendar records in {}", path.display()).into());
        }
        files.push((name, data));
    }
    Ok(files)
}

async fn calendar(tx: &Transaction<'_>, dir: &Path) -> Result<()> {
    let mut dates = Vec::new();
    for year in 1986..=2100 {
        for (title, date) in holidays(year) {
            dates.push(json!({"title":title,"utcStartDateTime":date}));
        }
    }
    for name in CALENDAR_FILES {
        dates.extend(read(&dir.join(name))?);
    }
    let count=tx.execute(r#"INSERT INTO "DateTime"(title,"utcStartDateTime","alwaysShow")
        SELECT DISTINCT d.title,d."utcStartDateTime",true FROM jsonb_populate_recordset(NULL::"DateTime",$1) d
        WHERE NOT EXISTS (SELECT FROM "DateTime" t WHERE t.title=d.title AND t."utcStartDateTime"=d."utcStartDateTime")"#,&[&Value::Array(dates)]).await?;
    println!("Calendar markers inserted: {count}");
    Ok(())
}

// Missing keys request SQL defaults. An explicit JSON null must stay null.
// Mixed older/newer records need a per-row expression even within one batch.
fn default_expression(field: &str, default: &str) -> String {
    let key = field.replace('\'', "''");
    let col = tables::quote(field);
    format!("CASE WHEN raw.item ? '{key}' THEN r.{col} ELSE ({default}) END")
}

// Only static table names reach this function. Keep self-referencing rows in
// the same statement, including companies whose parents appear later.
async fn insert(tx: &Transaction<'_>, name: &str, rows: &[Value]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let table = tables::quote(name);
    let columns=tx.query("SELECT a.attname::text,pg_get_expr(d.adbin,d.adrelid) FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid=a.attrelid AND d.adnum=a.attnum WHERE a.attrelid=$1::text::regclass AND a.attnum>0 AND NOT a.attisdropped AND a.attgenerated='' ORDER BY a.attnum",&[&table]).await?;
    let mut names = Vec::new();
    let mut projections = Vec::new();
    let mut mixed = false;
    let mut identity = false;
    for row in columns {
        let field: &str = row.get(0);
        if rows.iter().any(|v| v.get(field).is_some()) {
            identity |= field == "id";
            let col = tables::quote(field);
            if let Some(default) = row.get::<_, Option<&str>>(1)
                && rows.iter().any(|v| v.get(field).is_none())
            {
                mixed = true;
                projections.push(default_expression(field, default));
            } else {
                projections.push(format!("r.{col}"));
            }
            names.push(col);
        }
    }
    if names.is_empty() {
        return Err(format!("No usable fields for {name}").into());
    }
    let list = names.join(",");
    let filter = if name == "PinPerson" {
        r#"WHERE EXISTS(SELECT 1 FROM "Pin" p WHERE p.id=r."pinId")"#
    } else {
        ""
    };
    let input = if mixed {
        format!(
            "jsonb_array_elements($1::jsonb) raw(item) CROSS JOIN LATERAL jsonb_populate_record(NULL::{table},raw.item) r"
        )
    } else {
        format!("jsonb_populate_recordset(NULL::{table}, $1) r")
    };
    let select = projections.join(",");
    let sql = format!(
        "INSERT INTO {table} ({list}) OVERRIDING SYSTEM VALUE SELECT {select} FROM {input} {filter} ON CONFLICT DO NOTHING"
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

fn link_medium(id: &Value, item: &Value) -> Result<Value> {
    let mid = item["id"]
        .as_i64()
        .filter(|n| *n > 0 && *n <= i64::from(i32::MAX))
        .ok_or_else(|| format!("Missing media ID on pin {id}"))?;
    let weight = match item.get("weight") {
        None | Some(Value::Null) => 1.,
        Some(w) => w
            .as_f64()
            .filter(|n| (0.0..=1.0).contains(n))
            .ok_or_else(|| format!("Invalid media weight on pin {id}"))?,
    };
    Ok(json!({"pinId":id,"mediumId":mid,"weight":weight}))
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

const FLAT: &[(&str, &str)] = &[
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
    ("OutcomePhotos", "PinOutcomePhoto"),
    ("Forecasts", "PinForecast"),
    ("MarketImpacts", "PinMarketImpact"),
    ("ProductPictures", "ProductPicture"),
    ("CompanyExecutives", "CompanyExecutive"),
];

async fn public(tx: &Transaction<'_>, dir: &Path, private: bool) -> Result<()> {
    if tx.query_one(r#"SELECT EXISTS(SELECT FROM "Pin") OR EXISTS(SELECT FROM "User") OR EXISTS(SELECT FROM "Company")"#,&[]).await?.get::<_,bool>(0){
        return Err("Public seeds require empty User, Pin and Company tables".into());
    }
    if private && dir.join("seedUsers.json").exists() {
        insert(tx, "User", &read(&dir.join("seedUsers.json"))?).await?;
    } else {
        let users = read(&dir.join("seedUsersPublic.json"))?;
        tx.execute(r#"INSERT INTO "User"(id,"userName","firstName","lastName","pictureUrl",role,"utcCreatedDateTime")
        SELECT id,"userName","firstName","lastName","pictureUrl",coalesce(role,'user'),coalesce("utcCreatedDateTime",now())
        FROM jsonb_populate_recordset(NULL::"User",$1)"#,&[&Value::Array(users)]).await?;
    }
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
                            .push(link_medium(&id, &item)?);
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
    for &(file, table) in FLAT {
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
        let mut last = (0i32, String::new());
        let mut part = 1;
        loop {
            let rows=tx.query(r#"SELECT to_jsonb(t) - 'shapes' FROM "PinTranslation" t WHERE "pinId" IN (SELECT id FROM kept_pin) AND ("pinId",locale)>($1,$2) ORDER BY "pinId",locale LIMIT 20000"#,&[&last.0,&last.1]).await?;
            if rows.is_empty() && part > 1 {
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
            if rows.len() < 20000 {
                break;
            }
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
    let flags = parse(args, &[], &["dir", "only", "calendar-dir"])?;
    let scope = flags.get("only").map(String::as_str).unwrap_or("all");
    if flags.contains_key("calendar-dir") && !(save && scope == "all") {
        return Err("--calendar-dir applies only to full backup:data exports".into());
    }
    if save && !flags.contains_key("dir") {
        return Err("Pass --dir with a fresh private backup directory".into());
    }
    let reference = if save && scope == "all" {
        let input = flags
            .get("calendar-dir")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("scripts/backup"));
        calendar_inputs(&input)?
    } else {
        Vec::new()
    };
    let dir = flags
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/backup"));
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .start()
        .await?;
    if save {
        export::save(&tx, &dir, scope).await?;
        for (name, data) in reference {
            fs::File::create_new(dir.join(name))?.write_all(&data)?;
        }
    } else {
        if dir.join(".incomplete").exists() {
            return Err("Cannot import an incomplete backup".into());
        }
        match scope {
            "calendar" => calendar(&tx, &dir).await?,
            "public" => public(&tx, &dir, false).await?,
            "translations" => translations(&tx, &dir, false).await?,
            "people" | "stocks" | "sources" | "private" => groups(&tx, &dir, scope, true).await?,
            "all" => {
                calendar(&tx, &dir).await?;
                public(&tx, &dir, true).await?;
                for name in ["private", "sources", "stocks", "people"] {
                    groups(&tx, &dir, name, false).await?;
                }
                if fs::read_dir(&dir)?.flatten().any(|f| {
                    f.file_name()
                        .to_string_lossy()
                        .starts_with("seedTranslations.")
                }) {
                    translations(&tx, &dir, false).await?;
                }
            }
            _ => return Err("Unsupported --only scope".into()),
        }
    }
    tx.commit().await?;
    if save {
        fs::remove_file(dir.join(".incomplete"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn omitted_defaults() {
        assert_eq!(
            default_expression("owner's", "now()"),
            r#"CASE WHEN raw.item ? 'owner''s' THEN r."owner's" ELSE (now()) END"#
        );
    }
    #[test]
    fn historical_dates() {
        let mut v = json!({"user":{"id":3},"utcStartDateTime":"-002560-01-01T00:00:00.000Z","latitude":29.9,"longitude":31.1});
        pin(&mut v).unwrap();
        assert_eq!(v["utcStartDateTime"], "2561-01-01 00:00:00.000 BC");
        assert_eq!(v["location"], "SRID=4326;POINT(31.1 29.9)");
        assert_eq!(v["userId"], 3);
    }
    #[test]
    fn media_weight_compatibility() -> Result<()> {
        let pin = json!(100);
        assert_eq!(link_medium(&pin, &json!({"id":1}))?["weight"], 1.);
        assert_eq!(
            link_medium(&pin, &json!({"id":1,"weight":0.25}))?["weight"],
            0.25
        );
        assert!(link_medium(&pin, &json!({"id":1,"weight":2})).is_err());
        assert!(link_medium(&pin, &json!({})).is_err());
        Ok(())
    }
    #[test]
    fn packaged_dates() -> Result<()> {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/backup");
        if base.exists() {
            assert_eq!(calendar_inputs(&base)?.len(), 5);
        }
        assert!(calendar_inputs(&base.join("missing-calendar")).is_err());
        Ok(())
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

#[path = "seed_export.rs"]
mod export;

type Group = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);
const GROUPS: &[Group] = &[
    (
        "sources",
        "Sources",
        &[
            ("sources", "Source"),
            ("wikis", "SourceWiki"),
            ("pinSources", "PinSource"),
            ("lintFindings", "OkfLintFinding"),
            ("lintScans", "OkfLintScan"),
        ],
    ),
    (
        "stocks",
        "Stocks",
        &[
            ("relations", "CompanyRelation"),
            ("tickers", "PinTicker"),
            ("prices", "PinTickerPrice"),
        ],
    ),
    (
        "people",
        "People",
        &[
            ("people", "Person"),
            ("earnings", "PersonEarning"),
            ("contributions", "PersonContribution"),
            ("properties", "PersonProperty"),
            ("trips", "PersonTrip"),
            ("matters", "PersonMatter"),
            ("phases", "PersonPhase"),
            ("notes", "PersonResearchNote"),
            ("pins", "PinPerson"),
            ("holdings", "PersonHoldings"),
            ("districts", "PersonDistrict"),
            ("committees", "PersonCommittee"),
            ("trades", "PersonTrade"),
            ("campaigns", "PersonCampaign"),
            ("campaignRivals", "PersonCampaignRival"),
            ("campaignPacs", "PersonCampaignPac"),
        ],
    ),
    (
        "private",
        "Listings",
        &[("listings", "Listing"), ("ratings", "ListingRating")],
    ),
    (
        "private",
        "Messages",
        &[
            ("conversations", "Conversation"),
            ("members", "ConversationMember"),
            ("messages", "Message"),
            ("reports", "MessageReport"),
        ],
    ),
];

async fn groups(tx: &Transaction<'_>, dir: &Path, scope: &str, required: bool) -> Result<()> {
    let mut seen = false;
    for &(group, file, tables) in GROUPS {
        let path = dir.join(format!("seed{file}.json"));
        if scope != group || !path.exists() {
            continue;
        }
        seen = true;
        let mut object: BTreeMap<String, Vec<Value>> =
            serde_json::from_reader(BufReader::new(fs::File::open(path)?))?;
        for &(key, name) in tables {
            let Some(mut rows) = object.remove(key) else {
                continue;
            };
            if name == "Source" {
                let text = dir.join("seedSourceTexts.json.gz");
                if text.exists() {
                    let mut texts = std::collections::HashMap::new();
                    for mut entry in read(&text)? {
                        texts.insert(
                            entry["id"].as_i64().ok_or("Missing source ID")?,
                            entry["text"].take(),
                        );
                    }
                    for row in &mut rows {
                        row["text"] = texts
                            .remove(&row["id"].as_i64().ok_or("Missing source ID")?)
                            .unwrap_or_default();
                    }
                }
            }
            if name == "SourceWiki" || name == "Message" {
                rows.sort_by_key(|r| r["id"].as_i64());
            }
            insert(tx, name, &rows).await?;
        }
    }
    if seen && scope == "people" {
        for row in tx
            .query(r#"SELECT id FROM "Person" ORDER BY id"#, &[])
            .await?
        {
            people::rebuild(tx, row.get(0)).await?;
        }
    }
    if required && !seen {
        return Err(format!("No {scope} seed file found").into());
    }
    Ok(())
}
