use super::media::activity_photos::{download, https};
use super::*;
use std::collections::BTreeSet;
#[path = "geodata/boundary.rs"]
mod boundary;
#[path = "geodata/cache.rs"]
mod cache;
#[path = "geodata/catalog.rs"]
mod catalog;
pub(super) async fn fetch_catalog(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    cache::run(root, cmd, args).await
}
#[path = "geodata/events.rs"]
pub(crate) mod events;
#[path = "geodata/research.rs"]
mod research;
#[path = "geodata/routes.rs"]
mod routes;
type Point = [f64; 2];
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}
fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    let value = text(v, k);
    if value.is_empty() {
        return Err(format!("Missing {k}").into());
    }
    Ok(value)
}
fn arg<'a>(f: &'a Flags, k: &str) -> Result<&'a str> {
    f.get(k)
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing --{k}").into())
}
fn read(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(path)?,
    ))?)
}
fn save(path: impl AsRef<Path>, v: &Value) -> Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer(&mut file, v)?;
    Ok(())
}
fn online() -> Result<()> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Network disabled, provide fixtures".into());
    }
    Ok(())
}
async fn fetch(url: &str) -> Result<Value> {
    online()?;
    let (_, bytes) = download(https(url)?, 64 * 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn points(v: &Value) -> Result<Vec<Point>> {
    let points = serde_json::from_value::<Vec<Point>>(v.clone())?;
    if points.len() < 2 || points.iter().any(|[x, y]| x.abs() > 180. || y.abs() > 90.) {
        return Err("Expected WGS84 [longitude,latitude] points".into());
    }
    Ok(points)
}
fn feature(geometry: Value, properties: Value) -> Value {
    json!({"type":"Feature","geometry":geometry,"properties":properties})
}
fn shape(features: Vec<Value>, source: &str, url: Option<&str>) -> Value {
    json!({"geojson":{"type":"FeatureCollection","features":features},"source":source,"sourceUrl":url})
}
fn merge(old: &Value, mut new: Value) -> Result<Value> {
    let kind = required(&new["geojson"]["features"][0]["properties"], "kind")?.to_string();
    if old.is_null() {
        return Ok(new);
    }
    let mut geo = old["geojson"]
        .as_object()
        .ok_or("Invalid previous shape")?
        .clone();
    let mut keep = geo["features"]
        .as_array()
        .ok_or("Invalid previous features")?
        .iter()
        .filter(|f| f["properties"]["kind"] != kind)
        .cloned()
        .collect::<Vec<_>>();
    if !keep.is_empty() {
        let source = required(old, "source")?;
        new["source"] = if new["source"] == "OpenStreetMap" && !source.contains("OpenStreetMap") {
            json!(format!("{source} + OpenStreetMap"))
        } else {
            json!(source)
        };
        new["sourceUrl"] = old["sourceUrl"].clone();
    }
    keep.extend(
        new["geojson"]["features"]
            .as_array()
            .ok_or("Missing new features")?
            .iter()
            .cloned(),
    );
    geo.extend(new["geojson"].as_object().unwrap().clone());
    new["geojson"] = Value::Object(geo);
    new["geojson"]["features"] = Value::Array(keep);
    Ok(new)
}
struct Change {
    id: i32,
    title: Option<String>,
    shape: Value,
    merge: bool,
}
const PREVIOUS: &str = r#"SELECT jsonb_build_object('geojson',geojson,'source',source,'sourceUrl',"sourceUrl") FROM "PinSiteShape" WHERE "pinId"=$1 FOR UPDATE"#;
const STORE: &str = r#"INSERT INTO "PinSiteShape"("pinId",geojson,source,"sourceUrl") VALUES($1,$2,$3,$4)
 ON CONFLICT ("pinId") DO UPDATE SET geojson=excluded.geojson,source=excluded.source,"sourceUrl"=excluded."sourceUrl","checkedAt"=now()
 RETURNING geojson"#;
async fn apply(db: &mut Client, root: &Path, changes: Vec<Change>) -> Result<()> {
    let mut updates = changes;
    updates.sort_by_key(|c| c.id);
    let tx = db.transaction().await?;
    let mut originals = BTreeMap::new();
    for c in updates {
        let id = c.id;
        let actual:String=tx.query_opt(r#"SELECT title::text FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await?.ok_or_else(||format!("Missing active pin {id}"))?.get(0);
        if c.title.as_ref().is_some_and(|t| t != &actual) {
            return Err(format!("Pin title mismatch for {id}").into());
        }
        let old = tx
            .query_opt(PREVIOUS, &[&id])
            .await?
            .map(|row| row.get::<_, Value>(0))
            .unwrap_or_default();
        if c.shape["source"] == "f1-circuits (OpenStreetMap)"
            && !old.is_null()
            && old["source"] != c.shape["source"]
        {
            return Err("Circuit has been assigned a different shape".into());
        }
        let next = if c.merge {
            merge(&old, c.shape)?
        } else {
            c.shape
        };
        if old == next {
            continue;
        }
        let source = required(&next, "source")?;
        let url = next["sourceUrl"].as_str();
        if source.chars().count() > 120 || url.is_some_and(|s| s.chars().count() > 4000) {
            return Err("Credit too long".into());
        }
        println!("Preparing {id}: {source}");
        originals.entry(id).or_insert(old);
        let row = tx
            .query_one(STORE, &[&id, &next["geojson"], &source, &url])
            .await?;
        if row.get::<_, Value>(0) != next["geojson"] {
            return Err("Shape verification failed".into());
        }
    }
    if !originals.is_empty() {
        save(
            root.join(".scrape/geodata").join(format!(
                "before-{}-{}.json",
                chrono::Utc::now().timestamp_micros(),
                std::process::id()
            )),
            &serde_json::to_value(originals)?,
        )?;
        tx.commit().await?;
    } else {
        tx.rollback().await?
    }
    Ok(())
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    if cmd == "events:earthquakes" {
        let mut forwarded = args
            .iter()
            .filter(|v| v.as_str() != "--apply" && v.as_str() != "--dry")
            .cloned()
            .collect::<Vec<_>>();
        if !args.iter().any(|v| v == "--apply" || v == "--dry-run") {
            forwarded.push("--dry-run".into())
        }
        if args.iter().any(|v| v == "--apply")
            && args.iter().any(|v| v == "--dry" || v == "--dry-run")
        {
            return Err("Conflicting modes".into());
        }
        return calendar::run(db, root, "earthquakes", &forwarded).await;
    }
    let mut flags = vec!["apply", "dry", "dry-run"];
    let mut keys = vec!["out"];
    match cmd {
        "boundaries:centres" | "boundaries:research-wikis" => keys.extend(["manifest", "file"]),
        "boundaries:import" => keys.extend(["manifest", "fixtures"]),
        "routes:course-line" => keys.extend(["file", "profile", "source", "url", "pins"]),
        "routes:osm-line" => keys.extend(["kind", "way", "relation", "tol", "pins", "file"]),
        "routes:osm-route" => keys.extend(["relation", "pins", "file"]),
        "routes:race-circuits" => {
            keys.push("file");
            flags.push("refresh");
        }
        "routes:prod" => keys.extend(["base", "token-file"]),
        "events:storms" => keys.extend(["days", "min-kts", "fixtures", "base"]),
        "events:storm-imagery" => keys.extend(["days", "pin", "min-kts", "fixtures", "base"]),
        "events:gdacs" => keys.extend(["days", "fixtures", "base"]),
        "events:volcanoes" => keys.push("base"),
        _ => return Err(format!("Unknown geodata job {cmd}").into()),
    }
    let f = parse(args, &flags, &keys)?;
    let write = f.contains_key("apply");
    if write && (f.contains_key("dry") || f.contains_key("dry-run")) {
        return Err("Conflicting modes".into());
    }
    if matches!(cmd, "boundaries:centres" | "boundaries:research-wikis") {
        return research::run(db, root, cmd == "boundaries:centres", &f, write).await;
    }
    if cmd.starts_with("events:") {
        return events::run(db, root, cmd, &f, write).await;
    }
    if cmd == "routes:prod" {
        return routes::transfer(db, &f, write).await;
    }
    let changes = if cmd == "boundaries:import" {
        boundary::load(&f).await?
    } else {
        routes::load(db, root, cmd, &f).await?
    };
    if let Some(out) = f.get("out") {
        let previews = changes
            .iter()
            .map(|c| json!({"pinId":c.id,"shape":c.shape}))
            .collect::<Vec<_>>();
        save(out, &Value::Array(previews))?;
    }
    println!("{} proposed changes", changes.len());
    if write {
        apply(db, root, changes).await?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_untouched_features_and_credits() {
        let old = shape(
            vec![feature(Value::Null, json!({"kind":"site"}))],
            "Site survey",
            None,
        );
        let district = shape(
            vec![feature(Value::Null, json!({"kind":"district"}))],
            "County",
            None,
        );
        let result = merge(&old, district.clone()).unwrap();
        assert_eq!(result["source"], "Site survey");
        assert_eq!(result["geojson"]["features"].as_array().unwrap().len(), 2);
        assert_eq!(merge(&result, district).unwrap(), result);
    }
    #[tokio::test]
    #[ignore = "requires private PostGIS test network"]
    async fn geodata_sql_cycle() -> Result<()> {
        let url = env::var("DATABASE_URL")?;
        let parsed = url::Url::parse(&url)?;
        assert_eq!(parsed.host_str(), Some("cp-rust-test-db"));
        assert_eq!(parsed.path(), "/chronopin");
        assert!(parsed.query().is_none());
        let (db, connection) = tokio_postgres::connect(&url, NoTls).await?;
        tokio::spawn(connection);
        db.batch_execute(r#"BEGIN;
    CREATE TEMP TABLE "Pin" (LIKE public."Pin" INCLUDING ALL);
    CREATE TEMP TABLE "PinMedium" (LIKE public."PinMedium" INCLUDING ALL);
    CREATE TEMP TABLE "PinTag" (LIKE public."PinTag" INCLUDING ALL);
    CREATE TEMP TABLE "PinSiteShape" (LIKE public."PinSiteShape" INCLUDING ALL);
    INSERT INTO "Pin"(title,"userId","utcStartDateTime","sourceUrl",location) VALUES ('Test Grand Prix',994991,'2028-06-02','https://example.invalid/race',ST_MakePoint(10,20)::geography);
    INSERT INTO "PinTag"("pinId",name,kind,source) VALUES(1,'Formula 1','topic','user')"#).await?;
        let matched = db
            .query_one(events::LOOKUP, &[&"https://example.invalid/race"])
            .await?;
        assert_eq!(matched.get::<_, i32>(0), 1);
        assert!(!matched.get::<_, bool>(1));
        assert_eq!(db.query(routes::RACES, &[&false]).await?.len(), 1);
        assert!(db.query_opt(PREVIOUS, &[&1i32]).await?.is_none());
        let geo = json!({"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"LineString","coordinates":[[10,20],[10,21]]},"properties":{"kind":"route"}}]});
        let saved = db
            .query_one(
                STORE,
                &[&1i32, &geo, &"f1-circuits (OpenStreetMap)", &None::<String>],
            )
            .await?;
        assert_eq!(saved.get::<_, Value>(0), geo);
        assert!(db.query(routes::RACES, &[&false]).await?.is_empty());
        assert_eq!(db.query(routes::RACES, &[&true]).await?.len(), 1);
        assert_eq!(
            db.query_one(routes::EXPORT, &[]).await?.get::<_, Value>(2)["geojson"],
            geo
        );
        db.batch_execute("ROLLBACK").await?;
        Ok(())
    }
}
