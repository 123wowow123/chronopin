use super::{Flags, migration::source_key, parse};
use axum::http::StatusCode;
use chrono::NaiveDate;
use reqwest::{Method, Url};
use serde_json::{Value, json};
use std::fmt::Write;
use std::{env, fs, path::Path, time::Duration};
type Result<T> = std::result::Result<T, StatusCode>;
const BAD: StatusCode = StatusCode::BAD_REQUEST;
mod guides {
    use std::{collections::BTreeMap, sync::LazyLock};
    type Places = BTreeMap<String, (String, String, String)>;
    pub(super) static PLACES: LazyLock<Places> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../pages/data/restaurants.json"))
            .expect("restaurant regions")
    });
}
fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn items<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
#[path = "../../pages/restaurant_admin/validate.rs"]
mod validate;

pub(super) fn profile(p: &Value, special: bool, region: Option<&str>) -> Result<()> {
    validate::profile(p, special, region)
}

fn endpoint(base: &str, operation: &str, f: &Flags) -> super::Result<(Url, Method, Option<Value>)> {
    let origin = Url::parse(base)?;
    if !origin.username().is_empty() || origin.password().is_some() {
        return Err("Use CHRONOPIN_ADMIN_TOKEN for credentials".into());
    }
    let local = matches!(origin.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if origin.scheme() != "https" && !(origin.scheme() == "http" && local) {
        return Err("Remote management requires HTTPS".into());
    }
    let positive = |k: &str| -> super::Result<i32> {
        f.get(k)
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|i| *i > 0)
            .ok_or_else(|| format!("Pass a positive --{k}").into())
    };
    let path = if matches!(operation, "list" | "create") {
        if f.contains_key("id") {
            return Err("Cannot pass --id with list or create".into());
        }
        String::new()
    } else {
        format!("/{}", positive("id")?)
    };
    let mut url = origin.join(&format!("/api/admin/restaurant-specials{path}"))?;
    if let Some(region) = f.get("region") {
        url.query_pairs_mut().append_pair("region", region);
    }
    let (method, body) = match operation {
        "create" | "update" => {
            let body = serde_json::from_reader(fs::File::open(
                f.get("file").ok_or("Supply a JSON file with --file")?,
            )?)?;
            (
                if operation == "create" {
                    Method::POST
                } else {
                    Method::PUT
                },
                Some(body),
            )
        }
        "disable" | "enable" => (
            Method::PATCH,
            Some(json!({"enabled":operation=="enable","revision":positive("revision")?})),
        ),
        "list" | "get" => (Method::GET, None),
        _ => return Err("Expected list, get, create, update, disable or enable".into()),
    };
    Ok((url, method, body))
}
pub(super) async fn manage(args: &[String]) -> super::Result<()> {
    let (action, args) =
        if let Some((name, tail)) = args.split_first().filter(|(s, _)| !s.starts_with("--")) {
            (name.as_str(), tail)
        } else {
            ("list", args)
        };
    let f = parse(args, &[], &["url", "region", "id", "file", "revision"])?;
    let (url, method, body) = endpoint(
        f.get("url")
            .map(String::as_str)
            .unwrap_or("http://localhost:3000"),
        action,
        &f,
    )?;
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline mode disables API calls".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .build()?;
    let mut request = client
        .request(method, url)
        .bearer_auth(env::var("CHRONOPIN_ADMIN_TOKEN")?)
        .header("content-type", "application/json");
    if let Some(data) = body {
        request = request.json(&data)
    }
    let res = request.send().await?;
    if !res.status().is_success() {
        return Err(format!("Management API {}: {}", res.status(), res.text().await?).into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&res.json::<Value>().await?)?
    );
    Ok(())
}
pub(super) async fn specials(
    db: &mut tokio_postgres::Client,
    root: &Path,
    cmd: &str,
    args: &[String],
) -> super::Result<()> {
    if cmd == "restaurants:special-pins" {
        let f = parse(args, &["dry-run"], &["region"])?;
        let rows=db.query(r#"SELECT v.id,v.profile->>'name',v.profile->>'pinSourceUrl',p.id FROM "RestaurantSpecialVenue" v
 LEFT JOIN LATERAL (SELECT id FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND regexp_replace(btrim(p."sourceUrl"),'^https?://','','i')=regexp_replace(btrim(v.profile->>'pinSourceUrl'),'^https?://','','i') ORDER BY id LIMIT 1) p ON true
 WHERE v.enabled AND ($1::text IS NULL OR v."regionSlug"=$1) ORDER BY v.id"#,&[&f.get("region")]).await?;
        let mut n = 0;
        for r in &rows {
            if r.get::<_, Option<i32>>(3).is_none() {
                println!(
                    "{} {} {}",
                    r.get::<_, i32>(0),
                    r.get::<_, Option<&str>>(1).unwrap_or_default(),
                    r.get::<_, Option<&str>>(2).unwrap_or_default()
                );
                n += 1;
            }
        }
        println!(
            "{} venues, {n} missing pins require reviewed branch opening evidence",
            rows.len()
        );
        return Ok(());
    }
    let f = parse(args, &["dry-run"], &["dir"])?;
    let dir = f
        .get("dir")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("src/server/data"));
    let read = |name: &str| -> super::Result<Vec<Value>> {
        Ok(serde_json::from_reader(std::io::BufReader::new(
            fs::File::open(dir.join(name))?,
        ))?)
    };
    let mut venues = read("restaurantSpecials.json")?;
    venues.extend(
        read("restaurantMenus.json")?
            .into_iter()
            .filter(|v| !items(v, "specials").is_empty()),
    );
    let tx = db.transaction().await?;
    let mut added = 0;
    for v in &mut venues {
        let region = v
            .as_object_mut()
            .ok_or("Expected an object")?
            .remove("regionSlug");
        let region = region.as_ref().and_then(Value::as_str);
        let name = field(v, "pinSourceUrl");
        profile(v, true, region).map_err(|_| format!("Invalid special venue {name}"))?;
        if !f.contains_key("dry-run") {
            added+=tx.execute(r#"INSERT INTO "RestaurantSpecialVenue" ("sourceKey","regionSlug",profile,enabled) VALUES($1,$2,$3,true) ON CONFLICT ("sourceKey") DO NOTHING"#,&[&source_key(name),&region,&*v]).await?;
        }
    }
    tx.commit().await?;
    println!("{} venues validated, {added} inserted", venues.len());
    Ok(())
}
#[cfg(test)]
#[test]
fn api_contract() {
    let mut f = Flags::new();
    assert!(endpoint("http://example.org", "list", &f).is_err());
    assert!(endpoint("https://x@y.example", "list", &f).is_err());
    f.insert("id".into(), "2".into());
    assert!(endpoint("https://example.org", "enable", &f).is_err());
    f.insert("revision".into(), "5".into());
    let (url, method, body) = endpoint("http://localhost:3000/test", "disable", &f).unwrap();
    assert_eq!(url.path(), "/api/admin/restaurant-specials/2");
    assert_eq!(method, Method::PATCH);
    assert_eq!(body, Some(json!({"enabled":false,"revision":5})));
}
use deadpool_postgres::Transaction;
use std::collections::HashMap;
struct App {
    pool: deadpool_postgres::Pool,
}

impl App {
    async fn db(&self) -> Result<deadpool_postgres::Object> {
        self.pool.get().await.map_err(db_error)
    }
}

#[path = "../../pages/restaurant_admin/seed.rs"]
mod seed;
fn esc(text: &str) -> String {
    html_escape::encode_double_quoted_attribute(text).into_owned()
}
fn db_error(e: impl std::fmt::Display) -> StatusCode {
    eprintln!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR
}
async fn admin(tx: &Transaction<'_>, id: i32) -> Result<()> {
    // The CLI uses direct database credentials. Recheck that the selected curator is active.
    tx.query_opt(
        r#"SELECT id FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,
        &[&id],
    )
    .await
    .map_err(db_error)?
    .ok_or(BAD)?;
    Ok(())
}
async fn dimensions(src: &Value) -> Result<(i32, i32)> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") || !validate::blob(src) {
        return Err(BAD);
    }
    let mut res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(db_error)?
        .get(src.as_str().ok_or(BAD)?)
        .send()
        .await
        .map_err(|_| BAD)?
        .error_for_status()
        .map_err(|_| BAD)?;
    if !res.status().is_success() {
        return Err(BAD);
    }
    let mut bytes = vec![];
    while let Some(chunk) = res.chunk().await.map_err(|_| BAD)? {
        if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err(BAD);
        }
        bytes.extend_from_slice(&chunk);
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| BAD)?
        .into_dimensions()
        .map_err(|_| BAD)?;
    if w == 0 || h == 0 || w > 65535 || h > 65535 {
        return Err(BAD);
    }
    Ok((w as i32, h as i32))
}

pub(super) async fn catalog(db: &tokio_postgres::Client, args: &[String]) -> super::Result<()> {
    let f = parse(args, &["dry-run", "no-specials"], &["user-id", "regions"])?;
    let user=match f.get("user-id"){
 Some(s)=>s.parse::<i32>()?,
 None=>db.query_opt(r#"SELECT id FROM "User" WHERE "userName"='FoodDesk' AND "utcDeletedDateTime" IS NULL"#,&[]).await?.ok_or("Pass --user-id for an existing restaurant curator")?.get(0)
 };
    let mut body = json!({"userId":user,"dryRun":f.contains_key("dry-run"),"specials":!f.contains_key("no-specials")});
    if let Some(v) = f.get("regions") {
        body["regions"] = json!(v.split(',').map(str::trim).collect::<Vec<_>>());
    }
    let cfg = env::var("DATABASE_URL")?.parse::<tokio_postgres::Config>()?;
    let pool = deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
        cfg,
        tokio_postgres::NoTls,
    ))
    .max_size(1)
    .build()?;
    let app = App { pool };
    let result = seed::run(&app, user, body)
        .await
        .map_err(|e| format!("Restaurant seed failed ({e})"))?;
    println!("{result}");
    Ok(())
}
