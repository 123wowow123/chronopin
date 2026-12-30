use super::*;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Debug)]
struct IndexPin {
    id: i32,
    title: String,
    #[serde(default)]
    description: Option<String>,
}

struct Index {
    base: String,
    http: reqwest::Client,
}
impl Index {
    fn connect() -> Result<Self> {
        if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("FAISS writes are disabled offline".into());
        }
        let base =
            env::var("FAISS_URL").map_err(|_| "Explicit FAISS_URL required for index writes")?;
        let url = url::Url::parse(&base)?;
        if !matches!(url.scheme(), "http" | "https")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Invalid FAISS_URL".into());
        }
        Ok(Self {
            base: format!("{}/faiss", base.trim_end_matches('/')),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }
    async fn write(&self, path: &str, value: Option<Value>) -> Result<()> {
        let uri = format!("{}{path}", self.base);
        let request = if path == "/add" {
            self.http.post(uri)
        } else {
            self.http.delete(uri)
        };
        let request = if let Some(body) = value {
            request.json(&body)
        } else {
            request
        };
        let response = request.send().await?;
        if !response.status().is_success() {
            return Err(format!("FAISS {path} returned {}", response.status()).into());
        }
        let _: Value = response.json().await?;
        Ok(())
    }
}

pub async fn index(db: &Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let flags = parse(args, &["dry-run"], &["pinfile"])?;
    let (reset, seed, live) = match cmd {
        "delete:search:pins" => (true, false, false),
        "search:refresh" => (true, true, false),
        "search:refresh:db" => (true, false, true),
        "search:index:db" => (false, false, true),
        "create:search" => (false, true, false),
        _ => return Err("Unknown search operation".into()),
    };
    if !seed && flags.contains_key("pinfile") {
        return Err("--pinfile is only valid for seed indexing".into());
    }
    // Validate and load the entire input before clearing an existing index.
    let pins: Vec<IndexPin> = if live {
        db.query(r#"SELECT id,title,description FROM "Pin" WHERE "utcDeletedDateTime" IS NULL ORDER BY id"#,&[]).await?.into_iter().map(|r|IndexPin{id:r.get(0),title:r.get(1),description:r.get(2)}).collect()
    } else if seed {
        let file = flags
            .get("pinfile")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("scripts/backup/seedPins.json"));
        let reader = std::io::BufReader::new(fs::File::open(&file).map_err(|e| {
            format!(
                "{}: {e}. Supply --pinfile or index the database.",
                file.display()
            )
        })?);
        if file.extension().is_some_and(|s| s == "gz") {
            serde_json::from_reader(flate2::read::GzDecoder::new(reader))?
        } else {
            serde_json::from_reader(reader)?
        }
    } else {
        Vec::new()
    };
    if flags.contains_key("dry-run") {
        println!("Dry run, reset={reset}, {} pins", pins.len());
        return Ok(());
    }
    let index = Index::connect()?;
    if reset {
        index.write("/reset", None).await?;
    }
    for pin in &pins {
        index.write("/add",Some(json!({"id":pin.id,"title":pin.title,"description":pin.description.as_deref().unwrap_or("")}))).await?;
    }
    println!("Indexed {} pins", pins.len());
    Ok(())
}

pub async fn unusable(db: &mut Client, args: &[String]) -> Result<()> {
    let flags = parse(args, &["dry-run"], &["dir"])?;
    let path = Path::new(flags.get("dir").ok_or("Provide --dir")?).join("results/wikis");
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let p = entry.path();
        if !entry.file_type()?.is_file() || p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = p
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<i32>().ok())
        else {
            continue;
        };
        let Ok(data) = serde_json::from_reader::<_, Value>(fs::File::open(p)?) else {
            continue;
        };
        if let Some(reason) = data["unusable"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            found.insert(
                id,
                format!("Blocked: the page holds no article - {reason}")
                    .chars()
                    .take(2000)
                    .collect::<String>(),
            );
        }
    }
    let tx = db.transaction().await?;
    for (id, reason) in found {
        if flags.contains_key("dry-run"){
            if tx.query_opt(r#"SELECT id FROM "Source" WHERE id=$1 AND "wikiVersion"=0"#,&[&id]).await?.is_some(){println!("Would mark {id} {reason}");}
        }else if tx.execute(r#"UPDATE "Source" SET status='failed',attempts=3,"lastError"=$2,"utcAttemptedDateTime"=now()
            WHERE id=$1 AND "wikiVersion"=0"#,&[&id,&reason]).await?==1{println!("Marked {id}");}
    }
    tx.commit().await?;
    Ok(())
}

fn test_email(email: &str) -> bool {
    let email = email.to_ascii_lowercase();
    email
        .strip_prefix("e2e-")
        .and_then(|s| s.strip_suffix("@example.com"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

pub async fn fixture(db: &Client, cmd: &str, args: &[String]) -> Result<()> {
    development()?;
    match (cmd, args) {
        ("e2e:product-pin", []) => {
            let row=db.query_opt(r#"SELECT p.id FROM "Pin" p WHERE p."productName" IS NOT NULL
              AND p."utcDeletedDateTime" IS NULL AND NOT EXISTS(SELECT 1 FROM "PinTag" t
              WHERE t."pinId"=p.id AND t.kind='category' AND t.name IN ('Automotive','Property','Labour'))
              ORDER BY p.id DESC LIMIT 1"#,&[]).await?.ok_or("No product pin to list on")?;
            println!("{}", row.get::<_, i32>(0));
        }
        ("e2e:setting", [op, key]) if op == "get" => {
            let row=db.query_opt(r#"SELECT row_to_json(r) FROM (SELECT value,"userId","utcUpdatedDateTime" FROM "AppSetting" WHERE key=$1) r"#,&[key]).await?;
            println!("{}", row.map_or(Value::Null, |r| r.get(0)));
        }
        ("e2e:setting", [op, key, raw]) if op == "put" => {
            let data: Value = serde_json::from_str(raw)?;
            if data.is_null() {
                db.execute(r#"DELETE FROM "AppSetting" WHERE key=$1"#, &[key])
                    .await?;
            } else {
                db.execute(r#"INSERT INTO "AppSetting" (key,value,"userId","utcUpdatedDateTime")
                  SELECT $1,value,"userId","utcUpdatedDateTime" FROM jsonb_populate_record(NULL::"AppSetting",$2)
                  ON CONFLICT (key) DO UPDATE SET value=excluded.value,"userId"=excluded."userId","utcUpdatedDateTime"=excluded."utcUpdatedDateTime""#,&[key,&data]).await?;
            }
        }
        ("e2e:admin", [email]) if test_email(email) => {
            let row=db.query_opt(r#"UPDATE "User" SET role='admin' WHERE email=$1::text::citext AND "utcDeletedDateTime" IS NULL RETURNING id"#,&[email]).await?.ok_or("Missing test account")?;
            println!("admin {}", row.get::<_, i32>(0));
        }
        ("e2e:verify-link", [email]) if test_email(email) => {
            let row=db.query_opt(r#"SELECT id,email::text FROM "User" WHERE email=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,&[email]).await?.ok_or("Missing test account")?;
            let secret = env::var("SESSION_SECRET")?;
            if secret.is_empty() {
                return Err("SESSION_SECRET cannot be empty".into());
            }
            let now = chrono::Utc::now().timestamp();
            let claims = json!({"id":row.get::<_,i32>(0),"email":row.get::<_,String>(1),"purpose":"verify-email","iat":now,"exp":now+3*86400});
            let jwt = jsonwebtoken::encode(
                &jsonwebtoken::Header::default(),
                &claims,
                &jsonwebtoken::EncodingKey::from_secret(secret.as_bytes())?,
            )?;
            println!("/auth/verify-email?token={jwt}");
        }
        _ => return Err("Invalid fixture arguments or non-test account".into()),
    }
    Ok(())
}

pub async fn cleanup(db: &mut Client, args: &[String]) -> Result<()> {
    development()?;
    let flags = parse(args, &["dry-run"], &[])?;
    let tx = db.transaction().await?;
    let users: Vec<i32> = tx
        .query(
            r#"SELECT id FROM "User" WHERE email ~* '^e2e-[a-z0-9-]+@example\.com$' FOR UPDATE"#,
            &[],
        )
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect();
    let pins = tx
        .query(
            r#"SELECT id,"companyId" FROM "Pin" WHERE "userId"=ANY($1) FOR UPDATE"#,
            &[&users],
        )
        .await?;
    let ids = pins.iter().map(|r| r.get::<_, i32>(0)).collect::<Vec<_>>();
    let companies = pins
        .iter()
        .filter_map(|r| r.get::<_, Option<i32>>(1))
        .collect::<Vec<_>>();
    println!("{} test accounts, {} pins", users.len(), ids.len());
    if flags.contains_key("dry-run") || users.is_empty() {
        tx.rollback().await?;
        return Ok(());
    }
    // Keep media that another pin still needs.
    tx.execute(r#"DELETE FROM "Medium" m WHERE EXISTS (SELECT 1 FROM "PinMedium" x WHERE x."mediumId"=m.id AND x."pinId"=ANY($1))
      AND NOT EXISTS (SELECT 1 FROM "PinMedium" x WHERE x."mediumId"=m.id AND x."pinId"<>ALL($1))"#,&[&ids]).await?;
    for r in tx.query(r#"SELECT c.table_name::text,c.column_name::text FROM information_schema.columns c
      JOIN information_schema.tables t USING (table_schema,table_name)
      WHERE c.table_schema='public' AND t.table_type='BASE TABLE' AND c.table_name NOT IN ('Pin','User')
      AND c.column_name IN ('pinId','otherPinId','userId','followerId','followeeId','addedByUserId','decidedByUserId')
      ORDER BY c.table_name"#,&[]).await?{
        let name=r.get::<_,&str>(0);
        let col=r.get::<_,&str>(1);
        let which=if matches!(col,"pinId"|"otherPinId"){&ids}else{&users};
        let sql=format!("DELETE FROM public.{} WHERE {}=ANY($1)",super::tables::quote(name),super::tables::quote(col));
        tx.execute(&sql,&[which]).await?;
    }
    tx.execute(r#"DELETE FROM "Pin" WHERE id=ANY($1)"#, &[&ids])
        .await?;
    tx.execute(r#"DELETE FROM "User" WHERE id=ANY($1)"#, &[&users])
        .await?;
    tx.execute(r#"DELETE FROM "Company" c WHERE c.id=ANY($1) AND NOT EXISTS (SELECT 1 FROM "Pin" WHERE "companyId"=c.id)"#,&[&companies]).await?;
    tx.commit().await?;
    if !ids.is_empty() {
        match Index::connect() {
            Ok(index) => {
                for id in ids {
                    if let Err(e) = index.write("/remove", Some(json!({"id":id}))).await {
                        eprintln!("Reindex needed for {id}, {e}");
                    }
                }
            }
            Err(e) => eprintln!("Reindex needed, {e}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_addresses() {
        for s in ["e2e-123@example.com", "E2E-login-12@example.com"] {
            assert!(test_email(s));
        }
        for s in [
            "e2e-@example.com",
            "e2e-a@other.example",
            "user@example.com",
            "e2e-x@example.com.fake",
        ] {
            assert!(!test_email(s));
        }
    }
    #[test]
    fn seed_projection() {
        let row: IndexPin =
            serde_json::from_str(r#"{"id":4,"title":"A","author":{"email":"test"},"media":[]}"#)
                .unwrap();
        assert_eq!(
            serde_json::to_value(row).unwrap(),
            json!({"id":4,"title":"A","description":null})
        );
    }
}

#[cfg(test)]
mod transport {
    use super::*;
    use axum::{
        Json, Router,
        routing::{delete, post},
    };
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn faiss_verbs_and_payloads() -> Result<()> {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let added = writes.clone();
        let removed = writes.clone();
        let router = Router::new()
            .route(
                "/faiss/reset",
                delete(|| async { Json(json!({"count":0})) }),
            )
            .route(
                "/faiss/add",
                post(move |Json(pin): Json<Value>| async move {
                    added.lock().unwrap().push(pin);
                    Json(json!({"count":1}))
                }),
            )
            .route(
                "/faiss/remove",
                delete(move |Json(pin): Json<Value>| async move {
                    removed.lock().unwrap().push(pin);
                    Json(json!({"count":0}))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let index = Index {
            base: format!("http://{}/faiss", listener.local_addr()?),
            http: reqwest::Client::builder().no_proxy().build()?,
        };
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let row = json!({"id":7,"title":"Weekly timeline","description":"Sample"});
        let id = json!({"id":7});
        index.write("/reset", None).await?;
        index.write("/add", Some(row.clone())).await?;
        index.write("/remove", Some(id.clone())).await?;
        assert!(index.write("/missing", None).await.is_err());
        assert_eq!(*writes.lock().unwrap(), vec![row, id]);
        server.abort();
        Ok(())
    }
}
