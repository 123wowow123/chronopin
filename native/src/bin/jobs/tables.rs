// A table snapshot is a set of gzip JSON Lines files and the manifest used
// by the existing backup:tables command. Preserve PostgreSQL's own numeric,
// geometry and timestamp encodings through both passes.
use super::*;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use tokio_postgres::{IsolationLevel, Transaction};

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    taken_at: String,
    tables: BTreeMap<String, Saved>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    rows: u64,
    file: String,
    columns: Vec<String>,
    primary_key: Vec<String>,
}
#[derive(Default)]
struct Table {
    columns: Vec<Column>,
    keys: Vec<String>,
}
struct Column {
    name: String,
    kind: String,
    generated: bool,
    serial: bool,
}
const OMIT: &[&str] = &[
    "spatial_ref_sys",
    "PinBaseCache",
    "PinTagCache",
    "PinConfidence",
    "PinSearchQuality",
    "PinAddressPlace",
];

pub(super) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
fn only(flags: &Flags, name: &str) -> bool {
    flags
        .get("only")
        .is_none_or(|s| s.split(',').any(|t| t.trim() == name))
}
fn private_file(path: &Path) -> Result<fs::File> {
    Ok(fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?)
}

async fn schema(tx: &Transaction<'_>, flags: &Flags) -> Result<BTreeMap<String, Table>> {
    let mut tables = BTreeMap::<String, Table>::new();
    for row in tx.query(r#"SELECT c.table_name::text,c.column_name::text,c.udt_name::text,
         c.is_generated='ALWAYS',c.identity_generation IS NOT NULL OR coalesce(c.column_default LIKE 'nextval(%',false)
        FROM information_schema.columns c JOIN information_schema.tables t USING(table_schema,table_name)
        WHERE c.table_schema='public' AND t.table_type='BASE TABLE'
        ORDER BY c.table_name,c.ordinal_position"#,&[]).await?{
        let name=row.get::<_,String>(0);
        if OMIT.contains(&name.as_str()) || !only(flags,&name){continue;}
        tables.entry(name).or_default().columns.push(Column{name:row.get(1),kind:row.get(2),generated:row.get(3),serial:row.get(4)});
    }
    for row in tx
        .query(
            r#"SELECT tc.table_name::text,k.column_name::text
        FROM information_schema.table_constraints tc JOIN information_schema.key_column_usage k
        USING(constraint_name,table_schema,table_name)
        WHERE tc.table_schema='public' AND tc.constraint_type='PRIMARY KEY'
        ORDER BY tc.table_name,k.ordinal_position"#,
            &[],
        )
        .await?
    {
        if let Some(t) = tables.get_mut(row.get::<_, &str>(0)) {
            t.keys.push(row.get(1));
        }
    }
    if let Some(only) = flags.get("only") {
        for name in only.split(',').map(str::trim) {
            if !tables.contains_key(name) {
                return Err(format!("Unknown or excluded table {name}").into());
            }
        }
    }
    Ok(tables)
}

async fn save(db: &mut Client, dir: &Path, flags: &Flags) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let path = dir.join("manifest.json");
    let mut manifest: Manifest = if flags.contains_key("only") && path.exists() {
        serde_json::from_reader(fs::File::open(&path)?)?
    } else {
        Manifest::default()
    };
    let now = chrono::Utc::now();
    manifest.taken_at = now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let stamp = now.timestamp_micros();
    let tx = db
        .build_transaction()
        .read_only(true)
        .isolation_level(IsolationLevel::RepeatableRead)
        .start()
        .await?;
    for (name, t) in schema(&tx, flags).await? {
        if name.contains('/') {
            return Err("Table name cannot be used for backup filename".into());
        }
        let cols = t
            .columns
            .iter()
            .map(|c| {
                let col = quote(&c.name);
                match c.kind.as_str() {
                    "geometry" | "geography" | "timestamp" | "timestamptz" | "date" => {
                        format!("{col}::text AS {col}")
                    }
                    _ => col,
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        let order = if t.keys.is_empty() {
            String::new()
        } else {
            format!(
                " ORDER BY {}",
                t.keys
                    .iter()
                    .map(|s| quote(s))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        let file = format!("{name}.{stamp}.jsonl.gz");
        let mut zip = GzEncoder::new(private_file(&dir.join(&file))?, Compression::default());
        tx.batch_execute(&format!("DECLARE export_rows NO SCROLL CURSOR FOR SELECT row_to_json(r)::text FROM (SELECT {cols} FROM public.{}{order}) r",quote(&name))).await?;
        let mut rows = 0;
        loop {
            let batch = tx.query("FETCH 512 FROM export_rows", &[]).await?;
            if batch.is_empty() {
                break;
            }
            for row in batch {
                let line = row.get::<_, &str>(0);
                writeln!(
                    zip,
                    "{}",
                    line.replace('\u{2028}', "\\u2028")
                        .replace('\u{2029}', "\\u2029")
                )?;
                rows += 1;
            }
        }
        tx.batch_execute("CLOSE export_rows").await?;
        zip.finish()?.sync_all()?;
        println!("{name} {rows}");
        manifest.tables.insert(
            name,
            Saved {
                rows,
                file,
                columns: t.columns.into_iter().map(|c| c.name).collect(),
                primary_key: t.keys,
            },
        );
    }
    tx.commit().await?;
    // The old manifest and all its files stay usable until publication.
    let stage = dir.join(format!("manifest.{stamp}.tmp"));
    let mut out = private_file(&stage)?;
    serde_json::to_writer_pretty(&mut out, &manifest)?;
    out.sync_all()?;
    fs::rename(stage, path)?;
    Ok(())
}

fn check_selection(manifest: &Manifest, flags: &Flags) -> Result<()> {
    if let Some(selection) = flags.get("only") {
        for name in selection.split(',').map(str::trim) {
            if name == "schemaMigrations" || !manifest.tables.contains_key(name) {
                return Err(format!("No restorable table named {name} in this snapshot").into());
            }
        }
    }
    Ok(())
}

async fn restore(db: &mut Client, dir: &Path, flags: &Flags) -> Result<()> {
    development()?;
    let manifest: Manifest = serde_json::from_reader(fs::File::open(dir.join("manifest.json"))?)?;
    check_selection(&manifest, flags)?;
    let tx = db.transaction().await?;
    let tables = schema(&tx, flags).await?;
    tx.batch_execute("SET LOCAL session_replication_role=replica")
        .await?;
    let mut sequences = Vec::new();
    for (name, saved) in manifest.tables {
        let Some(t) = tables.get(&name) else {
            continue;
        };
        if name == "schemaMigrations" {
            continue;
        }
        let filename = Path::new(&saved.file);
        if filename.file_name() != Some(filename.as_os_str()) || !saved.file.ends_with(".jsonl.gz")
        {
            return Err("Invalid backup filename".into());
        }
        let file = dir.join(filename);
        if !file.symlink_metadata()?.is_file() {
            return Err("Expected a regular backup file".into());
        }
        let cols = t
            .columns
            .iter()
            .filter(|c| !c.generated && saved.columns.contains(&c.name))
            .map(|c| quote(&c.name))
            .collect::<Vec<_>>()
            .join(",");
        if cols.is_empty() {
            return Err(format!("No matching columns for {name}").into());
        }
        let table = format!("public.{}", quote(&name));
        let sql = format!(
            "INSERT INTO {table} ({cols}) OVERRIDING SYSTEM VALUE SELECT {cols} FROM jsonb_populate_recordset(NULL::{table},$1::text::jsonb) ON CONFLICT DO NOTHING"
        );
        let mut lines = BufReader::new(GzDecoder::new(fs::File::open(file)?)).lines();
        let mut read = 0u64;
        let mut added = 0u64;
        loop {
            let mut batch = String::from("[");
            for line in lines.by_ref().take(512) {
                let line = line?;
                if !line.starts_with('{') || !line.ends_with('}') {
                    return Err(format!("Invalid backup row for {name}").into());
                }
                if batch.len() > 1 {
                    batch.push(',');
                }
                batch.push_str(&line);
                read += 1;
            }
            if batch.len() == 1 {
                break;
            }
            batch.push(']');
            added += tx.execute(&sql, &[&batch]).await?;
        }
        if read != saved.rows {
            return Err(format!("Row count mismatch in {name}").into());
        }
        println!("{name} {added} of {read} restored");
        for col in t.columns.iter().filter(|c| c.serial) {
            sequences.push((table.clone(), col.name.clone()));
        }
    }
    tx.batch_execute(
        r#"SET LOCAL session_replication_role=origin;
        SELECT "pinConfidenceRebuild"(); SELECT "pinSearchQualityRebuild"();
        SELECT "pinTagCacheRebuild"(); SELECT "pinBaseCacheRebuild"()"#,
    )
    .await?;
    for (table, col) in sequences {
        let sql = format!(
            "SELECT setval(pg_get_serial_sequence($1,$2),greatest(max({}),1)) FROM {table} HAVING count(*)>0",
            quote(&col)
        );
        tx.query(&sql, &[&table, &col]).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn run(db: &mut Client, root: &Path, args: &[String]) -> Result<()> {
    let flags = parse(args, &["restore"], &["dir", "only"])?;
    let dir = flags
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("scripts/backup/tables"));
    if flags.contains_key("restore") {
        restore(db, &dir, &flags).await
    } else {
        save(db, &dir, &flags).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sql_names() {
        assert_eq!(quote("a\"b"), "\"a\"\"b\"");
    }
    #[test]
    fn refuses_missing_restore_selection() {
        let snapshot = Manifest::default();
        assert!(check_selection(&snapshot, &Flags::new()).is_ok());
        assert!(check_selection(&snapshot, &Flags::from([("only".into(), "Pin".into())])).is_err());
    }
    #[test]
    fn filters() {
        let f = Flags::from([("only".into(), "Pin, User".into())]);
        assert!(only(&f, "User"));
        assert!(!only(&f, "PinTag"));
    }
}
