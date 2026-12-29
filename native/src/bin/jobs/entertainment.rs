use super::*;
use std::collections::BTreeSet;
use std::time::Duration;
use url::Url;
#[path = "entertainment/catalog.rs"]
mod catalog;
#[path = "entertainment/listings.rs"]
mod listings;
#[path = "../../media/remote.rs"]
mod remote;
fn app_id(raw: &str) -> Option<i32> {
    let u = Url::parse(raw).ok()?;
    if u.domain() != Some("store.steampowered.com") || !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let mut path = u.path_segments()?;
    if path.next()? != "app" {
        return None;
    }
    path.next()?.parse::<i32>().ok().filter(|n| *n > 0)
}
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn info(data: &Value) -> Value {
    let rating = &data["ratings"]["esrb"];
    let labels = rating["descriptors"]
        .as_str()
        .unwrap_or_default()
        .split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(20)
        .collect::<Vec<_>>();
    let platforms = ["windows", "mac", "linux"]
        .into_iter()
        .filter(|k| data["platforms"][*k] == true)
        .map(|k| if k == "mac" { "macos" } else { k })
        .collect::<Vec<_>>();
    let esrb = rating["rating"]
        .as_str()
        .map(str::to_ascii_uppercase)
        .filter(|s| !s.is_empty() && s.len() <= 32);
    let price = if data["is_free"] == true {
        Some(0.)
    } else if data["price_overview"]["currency"] == "USD" {
        data["price_overview"]["final"]
            .as_f64()
            .filter(|n| *n >= 0.)
            .map(|n| n / 100.)
    } else {
        None
    };
    json!({"type":data["type"],"name":data["name"],"comingSoon":data["release_date"]["coming_soon"]==true,"demo":data["demos"][0]["appid"],"price":price,"platforms":platforms,"maturityRating":esrb,"descriptors":labels})
}
async fn lookup(cache: &mut Value, id: i32) -> Result<Value> {
    let key = id.to_string();
    if let Some(d) = cache.get(&key) {
        return Ok(d.clone());
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Missing offline Steam entry".into());
    }
    tokio::time::sleep(Duration::from_millis(1600)).await;
    let url = Url::parse(&format!(
        "https://store.steampowered.com/api/appdetails?appids={id}&cc=us&l=en"
    ))?;
    let (_, bytes) = remote::bounded(url, 4 * 1024 * 1024)
        .await
        .map_err(|_| "Steam lookup failed")?;
    let body: Value = serde_json::from_slice(&bytes)?;
    let entry = &body[&key];
    if entry["success"] != true {
        return Err("Steam app missing".into());
    }
    let d = info(&entry["data"]);
    cache[key] = d.clone();
    Ok(d)
}
fn input(path: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: &str, data: &Value) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer_pretty(&mut f, data)?;
    Ok(())
}
async fn apply_players(db: &mut Client, plan: &Value) -> Result<usize> {
    let mut count = 0;
    let tx = db.transaction().await?;
    for p in plan["pins"].as_array().ok_or("Expected pins")? {
        let pin = p["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or("Invalid pin")?;
        let apps = p["apps"]
            .as_array()
            .filter(|a| (1..=5).contains(&a.len()))
            .ok_or("Invalid apps")?;
        if tx
            .query_opt(
                r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
                &[&pin],
            )
            .await?
            .is_none()
            || tx
                .query_opt(
                    r#"SELECT 1 FROM "PinSteamApp" WHERE "pinId"=$1 LIMIT 1"#,
                    &[&pin],
                )
                .await?
                .is_some()
        {
            continue;
        }
        for app in apps {
            let id = app["appId"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or("Invalid app ID")?;
            let kind = app["kind"]
                .as_str()
                .filter(|k| matches!(*k, "game" | "demo"))
                .ok_or("Invalid app kind")?;
            tx.execute(r#"INSERT INTO "PinSteamApp" ("pinId","appId",kind) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING"#,&[&pin,&id,&kind]).await?;
        }
        count += 1;
    }
    tx.commit().await?;
    Ok(count)
}
const GAMES: &str = r#"SELECT p.id,p.title,
 ARRAY(SELECT m.url FROM "Merchant" m WHERE m."pinId"=p.id AND m.url ILIKE '%store.steampowered.com/%'),
 ARRAY(SELECT u FROM (SELECT p."sourceUrl" AS u UNION ALL SELECT r.url FROM "PinReference" r WHERE r."pinId"=p.id) x WHERE u ILIKE '%store.steampowered.com/%')
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND ($1::int IS NULL OR p.id=$1)
 AND EXISTS(SELECT 1 FROM "PinBaseCache" c WHERE c.id=p.id AND 'Gaming'=ANY(c.categories))
 AND (NOT $2 OR NOT EXISTS(SELECT 1 FROM "PinSteamApp" a WHERE a."pinId"=p.id))
 ORDER BY p.id LIMIT $3"#;
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let players = cmd == "players:backfill";
    let f = if players {
        parse(args, &[], &["plan", "apply", "cache", "limit", "pin"])?
    } else {
        parse(
            args,
            &["apply", "all", "dry-run"],
            &["cache", "limit", "pin", "dir", "file", "out", "ids"],
        )?
    };
    let apply = f.contains_key("apply") && !f.contains_key("dry-run");
    let pin: Option<i32> = f.get("pin").map(|x| x.parse()).transpose()?;
    let limit: i64 = f
        .get("limit")
        .map(|x| x.parse())
        .transpose()?
        .unwrap_or(if players { 100000 } else { 300 });
    if limit <= 0 {
        return Err("Positive --limit required".into());
    }
    if cmd == "media:top-up" {
        return listings::pictures(db, &f, pin, limit, apply).await;
    }
    if matches!(
        cmd,
        "merchants:prices" | "media:video-thumbs" | "media:dedupe"
    ) {
        return listings::run(db, cmd, &f, pin, limit, apply).await;
    }
    if !matches!(cmd, "players:backfill" | "games:info" | "merchants:steam") {
        return catalog::run(db, cmd, &f, pin, limit, apply).await;
    }
    if players && apply {
        let n = apply_players(db, &input(&f["apply"])?).await?;
        println!("{}", json!({"added":n}));
        return Ok(());
    }
    if players && !f.contains_key("plan") {
        return Err("Pass --plan PATH or --apply PATH".into());
    }
    let mut cache = match f.get("cache") {
        Some(p) if Path::new(p).is_file() => input(p)?,
        _ => json!({}),
    };
    if !cache.is_object() {
        return Err("Invalid cache file".into());
    }
    let mut pins = vec![];
    let mut review = vec![];
    for r in db.query(GAMES, &[&pin, &players, &limit]).await? {
        let pin: i32 = r.get(0);
        let title: String = r.get(1);
        let ids = |i: usize| {
            r.get::<_, Vec<String>>(i)
                .iter()
                .filter_map(|s| app_id(s))
                .collect::<BTreeSet<_>>()
        };
        let merchants = ids(2);
        let own = !merchants.is_empty();
        if own && cmd == "merchants:steam" {
            continue;
        }
        let mut apps = vec![];
        let mut seen = BTreeSet::new();
        for id in if own { merchants } else { ids(3) } {
            let d = match lookup(&mut cache, id).await {
                Ok(v) => v,
                Err(e) => {
                    review.push(json!({"pinId":pin,"appId":id,"title":title,"why":e.to_string()}));
                    continue;
                }
            };
            let name = d["name"].as_str().unwrap_or_default();
            let kind = d["type"].as_str().unwrap_or_default();
            let named =
                !name.is_empty() && norm(&title).contains(&norm(name.trim_end_matches(" Demo")));
            if !matches!(kind, "game" | "demo") || !named {
                review.push(json!({"pinId":pin,"title":title,"appId":id,"why":format!("{kind} {name} needs review")}));
                if !own || !matches!(kind, "game" | "demo") {
                    continue;
                }
            }
            if !players && kind != "game" {
                continue;
            }
            if seen.insert(id) {
                apps.push(json!({"appId":id,"kind":kind,"name":name}))
            }
            if players
                && kind == "game"
                && d["comingSoon"] == true
                && let Some(demo) = d["demo"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .filter(|n| *n > 0)
                && seen.insert(demo)
            {
                apps.push(json!({"appId":demo,"kind":"demo","name":format!("{name} demo")}));
            }
            let url = format!("https://store.steampowered.com/app/{id}/");
            if cmd == "merchants:steam" && apply {
                let price = d["price"].as_f64().filter(|n| *n >= 0.);
                db.execute(r#"INSERT INTO "Merchant" ("pinId",label,url,price) SELECT $1,'Steam',$2,$3::float8 WHERE NOT EXISTS(SELECT 1 FROM "Merchant" WHERE "pinId"=$1 AND url ILIKE 'https://store.steampowered.com/%')"#,&[&pin,&url,&price]).await?;
            }
            if cmd == "games:info" && apply && d["platforms"].is_array() {
                let rating = d["maturityRating"].as_str();
                let board = rating.map(|_| "ESRB");
                db.execute(r#"INSERT INTO "PinGameInfo" ("pinId","maturityBoard","maturityRating",descriptors,platforms,source,"sourceUrl") VALUES ($1,$2,$3,$4,$5,'steam',$6) ON CONFLICT ("pinId") DO UPDATE SET "maturityBoard"=excluded."maturityBoard","maturityRating"=excluded."maturityRating",descriptors=excluded.descriptors,platforms=excluded.platforms,source='steam',"sourceUrl"=excluded."sourceUrl","checkedAt"=now() WHERE "PinGameInfo".source='steam'"#,&[&pin,&board,&rating,&d["descriptors"],&d["platforms"],&url]).await?;
            }
            if !players || apps.len() >= 5 {
                break;
            }
        }
        apps.truncate(5);
        if !apps.is_empty() {
            pins.push(json!({"pinId":pin,"title":title,"apps":apps}))
        }
    }
    let plan = json!({"pins":pins,"review":review});
    if let Some(file) = f.get("plan") {
        write(file, &plan)?
    }
    if let Some(file) = f.get("cache")
        && !Path::new(file).exists()
    {
        write(file, &cache)?
    }
    println!("{}", plan);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_links() {
        assert_eq!(
            app_id("https://store.steampowered.com/app/123/Game/?q=1"),
            Some(123)
        );
        assert_eq!(
            app_id("https://store.steampowered.com.bad.org/app/123/"),
            None
        );
        assert_eq!(app_id("https://store.steampowered.com/app/0"), None);
    }
    #[test]
    fn details() {
        let r = info(
            &json!({"platforms":{"windows":true,"mac":true},"price_overview":{"currency":"USD","final":1299},"demos":[{"appid":3}]}),
        );
        assert_eq!(r["price"], 12.99);
        assert_eq!(r["platforms"], json!(["windows", "macos"]));
        assert_eq!(r["demo"], 3);
    }
}
