use super::*;
use std::collections::HashSet;
use url::Url;

pub(super) fn source_key(s: &str) -> String {
    let Ok(url) = Url::parse(s) else {
        return s.to_owned();
    };
    let host = url.host_str().unwrap_or_default();
    format!(
        "{}{}{}",
        host.strip_prefix("www.").unwrap_or(host),
        url.path().strip_suffix('/').unwrap_or(url.path()),
        &url[url::Position::AfterPath..]
    )
}

fn field<'a>(row: &'a Value, name: &str) -> Result<&'a str> {
    row[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Invalid restaurant {name}").into())
}

fn profiles(root: &Path) -> Result<Value> {
    let read = |file: &str| -> Result<Vec<Value>> {
        Ok(serde_json::from_reader(fs::File::open(
            root.join("src/server/data").join(format!("{file}.json")),
        )?)?)
    };
    // Preserve first-seen source URL and insertion order, including when a
    // menu and a region use different spellings of the same host.
    let mut ids = BTreeMap::<String, usize>::new();
    let mut rows = Vec::<Value>::new();
    let mut merge = |url: &str, key: &str, value: Value| {
        let source = source_key(url);
        let i = *ids.entry(source.clone()).or_insert_with(|| {
            rows.push(json!({"sourceKey":source,"profile":{"pinSourceUrl":url}}));
            rows.len() - 1
        });
        rows[i]["profile"][key] = value;
    };
    for (file, k) in [
        ("restaurantMenus", "menu"),
        ("restaurantDetails", "details"),
    ] {
        for entry in read(file)? {
            let url = field(&entry, "pinSourceUrl")?.to_owned();
            merge(&url, k, entry);
        }
    }
    let tops = read("topRestaurants")?;
    let regional = read("regionalRestaurants")?;
    let prices = read("restaurantPrices")?;
    let mut ranges = BTreeMap::new();
    for row in tops.iter().chain(&regional).chain(&prices) {
        if let Some(price) = row["priceRange"]
            .as_str()
            .filter(|s| (1..=4).contains(&s.len()) && s.bytes().all(|b| b == b'$'))
        {
            let url = field(row, "sourceUrl").or_else(|_| field(row, "pinSourceUrl"))?;
            ranges.insert(source_key(url), price);
        }
    }
    for (top, entries) in [(true, &tops), (false, &regional)] {
        for e in entries {
            let source = field(e, "sourceUrl")?;
            let mut tile = json!({
                "checkedAt":e["checkedAt"].as_str().or(e["day"].as_str()).unwrap_or("2026-10-10"),
                "kind":if top{"top"}else{field(e,"kind")?},
                "websiteUrl":e["websiteUrl"].as_str().unwrap_or(source),
                "recognition":e["recognition"].as_str().unwrap_or(""),
                "priceRange":ranges.get(&source_key(source)).copied().unwrap_or(""),
                "imageSourceUrl":e["imageSourceUrl"].as_str().filter(|s|!s.is_empty()).unwrap_or(source)
            });
            for k in [
                "regionSlug",
                "slug",
                "name",
                "neighborhood",
                "cuisine",
                "description",
                "address",
                "image",
                "imageCredit",
                "imageNote",
            ] {
                if let Some(v) = e.get(k) {
                    tile[k] = v.clone();
                }
            }
            if e["openingConfirmed"] == true {
                tile["openingConfirmed"] = true.into();
                tile["day"] = e["day"].clone();
            }
            if e["kidsFriendly"].is_boolean() {
                tile["kidsFriendly"] = e["kidsFriendly"].clone();
            }
            merge(source, "tile", tile);
        }
    }
    Ok(Value::Array(rows))
}

fn schema_name(name: &str) -> bool {
    name.strip_suffix(".sql")
        .and_then(|s| s.split_once('_'))
        .is_some_and(|(n, title)| {
            !n.is_empty() && !title.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        })
}

pub async fn run(db: &mut Client, root: &Path, reset: bool) -> Result<()> {
    let dir = root.join("scripts/db/schema");
    let mut files = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let e = entry?;
        let name = e
            .file_name()
            .into_string()
            .map_err(|_| "Invalid schema filename")?;
        if e.file_type()?.is_file() && schema_name(&name) {
            files.push(name);
        }
    }
    files.sort();
    if files.first().map(String::as_str) != Some("0001_baseline.sql") {
        return Err("Missing schema baseline".into());
    }
    // Serialize CLI invocations, including the initial migration-table check.
    db.batch_execute("SELECT pg_advisory_lock(1724198649)")
        .await?;
    if reset {
        let tx = db.transaction().await?;
        tx.batch_execute("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
            .await?;
        tx.commit().await?;
    }
    db.batch_execute(r#"CREATE TABLE IF NOT EXISTS "schemaMigrations" ("name" varchar(255) PRIMARY KEY,"appliedAt" timestamptz NOT NULL DEFAULT now())"#).await?;
    let done: HashSet<String> = db
        .query(r#"SELECT "name" FROM "schemaMigrations""#, &[])
        .await?
        .into_iter()
        .map(|row| row.get(0))
        .collect();
    let changes_view = regex::Regex::new(r#"VIEW\s+"PinBaseView""#)?;
    let mut count = 0;
    for name in files.into_iter().filter(|name| !done.contains(name)) {
        let sql = fs::read_to_string(dir.join(&name))?;
        eprintln!("Applying {name}");
        let tx = db.transaction().await?;
        tx.batch_execute(&sql).await?;
        if name == "0148_restaurant_content.sql" {
            let data = profiles(root)?;
            let n=tx.execute(r#"INSERT INTO "RestaurantContent" ("sourceKey","profile")
                SELECT v."sourceKey",v."profile" FROM jsonb_to_recordset($1::jsonb) AS v("sourceKey" text,"profile" jsonb)
                ON CONFLICT ("sourceKey") DO NOTHING"#,&[&data]).await?;
            eprintln!("Imported {n} restaurant profiles");
        }
        // Recording success and refreshing changed view columns commit together.
        if name.as_str() >= "0072" && changes_view.is_match(&sql) {
            tx.batch_execute(r#"SELECT "pinBaseCacheRebuild"()"#)
                .await?;
        }
        tx.execute(
            r#"INSERT INTO "schemaMigrations" ("name") VALUES ($1)"#,
            &[&name],
        )
        .await?;
        tx.commit().await?;
        count += 1;
    }
    println!("Schema up to date, {count} files applied");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(schema_name("0230_example.sql"));
        for name in [
            "foo.sql",
            "012_.sql",
            "_test.sql",
            "5_test.sql.old",
            "012.sql",
        ] {
            assert!(!schema_name(name));
        }
    }
    #[test]
    fn keys() {
        assert_eq!(
            source_key("https://www.Example.com/restaurant/?room=1#food"),
            "example.com/restaurant?room=1#food"
        );
        assert_eq!(source_key("missing"), "missing");
    }
}
