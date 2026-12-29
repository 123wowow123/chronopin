use super::*;
#[cfg(test)]
use chrono::NaiveDate;
use std::collections::BTreeSet;
#[path = "../../pages/activity.rs"]
mod shared;
use shared::*;
pub(super) async fn run(db: &mut Client, root: &Path, args: &[String]) -> Result<()> {
    let f = parse(args, &["dry-run"], &["cities", "dir"])?;
    let dir = f
        .get("dir")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("src/server/data"));
    let read = |name: &str| -> Result<Vec<Value>> {
        Ok(serde_json::from_reader(std::io::BufReader::new(
            fs::File::open(dir.join(name))?,
        ))?)
    };
    let catalog = read("activities.json")?;
    let photos = read("activityPhotos.json")?;
    let dry = f.contains_key("dry-run");
    let mut counts = BTreeMap::new();
    for item in &catalog {
        if let Err(e) = validate(item) {
            return Err(format!("{}/{}: {e}", field(item, "citySlug"), field(item, "slug")).into());
        }
        *counts.entry(field(item, "sourceUrl")).or_insert(0usize) += 1;
    }
    let filter = f
        .get("cities")
        .map(|s| s.split(',').map(str::trim).collect::<BTreeSet<_>>());
    if filter
        .as_ref()
        .is_some_and(|set| set.iter().any(|c| !CITIES.contains_key(*c)))
    {
        return Err("Unknown city".into());
    }
    let tx = db.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock(731907)", &[])
        .await?;
    let user:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE "userName"='@TravelDesk' AND "utcDeletedDateTime" IS NULL"#,&[]).await?.ok_or("Missing @TravelDesk curator")?.get(0);
    let mut linked = 0;
    let mut added = 0;
    let mut attached = 0;
    let mut pins = BTreeMap::new();
    for v in &catalog {
        let city = field(v, "citySlug");
        if filter.as_ref().is_some_and(|set| !set.contains(city)) {
            continue;
        }
        let url = identity(v, counts[field(v, "sourceUrl")]);
        let id=if let Some(row)=tx.query_opt(r#"SELECT id FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id LIMIT 1 FOR UPDATE"#,&[&url]).await?{linked+=1;row.get(0)}else{
 added+=1;
 if dry{continue}
 insert(&tx,user,v,&url).await.map_err(|e|e.to_string())?
 };
        pins.insert(format!("{city}/{}", field(v, "slug")), id);
    }
    if !dry {
        for v in photos {
            if let Some(id) = pins.get(field(&v, "key")) {
                attached += photo(&tx, *id, &v).await.map_err(|e| e.to_string())?
            }
        }
    }
    tx.commit().await?;
    println!(
        "{added} pins {}, {linked} linked, {attached} photos attached",
        if dry { "would be added" } else { "added" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seasonal_dates() {
        let jan = NaiveDate::from_ymd_opt(2024, 1, 3).unwrap();
        let v = json!({"startMonth":12,"endMonth":2});
        let (a, b) = window(&v, jan).unwrap();
        assert_eq!(a.to_string(), "2023-12-01");
        assert_eq!(b.to_string(), "2024-02-29");
        let exact =
            json!({"startMonth":1,"endMonth":1,"startDate":"2024-01-08","endDate":"2024-01-11"});
        assert_eq!(window(&exact, jan).unwrap().0.to_string(), "2024-01-08");
    }
    #[test]
    fn identities() {
        let v = json!({"sourceUrl":"https://example.org/a#city","slug":"hike"});
        assert_eq!(identity(&v, 2), "https://example.org/a#hike");
    }
}
