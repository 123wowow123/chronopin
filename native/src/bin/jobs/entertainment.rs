use super::*;
use std::collections::BTreeSet;
use std::time::Duration;
use url::Url;
#[path = "entertainment/catalog.rs"]
mod catalog;
#[path = "entertainment/dedupe.rs"]
mod dedupe;
#[path = "entertainment/game.rs"]
mod game;
#[path = "entertainment/listings.rs"]
mod listings;
use crate::remote_media as remote;
#[path = "entertainment/steam.rs"]
mod steam;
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
    json!({"metacritic":data["metacritic"],"releaseYear":steam::year(data),"type":data["type"],"name":data["name"],"comingSoon":data["release_date"]["coming_soon"]==true,"demo":data["demos"][0]["appid"],"price":price,"platforms":platforms,"maturityRating":esrb,"descriptors":labels})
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
pub(crate) async fn apply_players(db: &mut Client, plan: &Value) -> Result<usize> {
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
 ARRAY(SELECT u FROM (SELECT p."sourceUrl" AS u UNION ALL SELECT r.url FROM "PinReference" r WHERE r."pinId"=p.id) x WHERE u ILIKE '%store.steampowered.com/%'),p."productName",extract(year FROM p."utcStartDateTime")::int
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1))
 AND EXISTS(SELECT 1 FROM "PinBaseCache" c WHERE c.id=p.id AND 'Gaming'=ANY(c.categories))
 AND (NOT $2 OR NOT EXISTS(SELECT 1 FROM "PinSteamApp" a WHERE a."pinId"=p.id))
 AND ($4::int IS NULL OR p."utcCreatedDateTime">=now()-make_interval(days=>$4))
 ORDER BY p.id LIMIT $3"#;
fn selected(f: &Flags) -> Result<Vec<i32>> {
    let mut ids = vec![];
    for key in ["pin", "ids"] {
        if let Some(value) = f.get(key) {
            for text in value.split(',') {
                let id = text
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Positive pin IDs required")?;
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    Ok(ids)
}
fn options(cmd: &str, args: &[String]) -> Result<Flags> {
    let mut iter = args.iter();
    let mut pins = vec![];
    let mut normal = vec![];
    while let Some(arg) = iter.next() {
        if arg == "--pin" {
            pins.push(iter.next().ok_or("Missing pin ID")?.to_owned());
        } else if let Some(pin) = arg.strip_prefix("--pin=") {
            pins.push(pin.to_owned());
        } else {
            normal.push(arg.to_owned());
        }
    }
    let mut f = if cmd == "players:backfill" {
        parse(&normal, &[], &["plan", "apply", "cache", "limit", "ids"])?
    } else {
        let mut bools = vec!["apply", "all", "dry-run"];
        let mut keys = vec!["cache", "limit", "dir", "file", "out", "ids"];
        match cmd {
            "merchants:steam" | "games:info" => keys.push("pause"),
            "media:dedupe" => keys.push("distance"),
            "media:top-up" => {
                bools.push("min");
                keys.extend(["delay", "offset"])
            }
            "media:videos" | "media:twitch" | "media:alt-videos" => {
                keys.extend(["delay", "category", "offset", "from-id"])
            }
            "media:screen" => {
                bools.push("streaming-only");
                keys.push("skip-trailer")
            }
            _ => {}
        }
        parse(&normal, &bools, &keys)?
    };
    if !pins.is_empty() {
        f.insert("pin".into(), pins.join(","));
    }
    if let Some(delay) = f.get("delay")
        && !(0.0..=3600.).contains(&delay.parse::<f64>()?)
    {
        return Err("Expected 0 to 3600 seconds".into());
    }
    if let Some(offset) = f.get("offset") {
        offset.parse::<u32>()?;
    }
    if let Some(start) = f.get("from-id")
        && start.parse::<i32>()? < 0
    {
        return Err("Expected nonnegative from-id".into());
    }
    Ok(f)
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let players = cmd == "players:backfill";
    let f = options(cmd, args)?;
    let apply = f.contains_key("apply") && !f.contains_key("dry-run");
    let ids = selected(&f)?;
    let limit: i64 = f.get("limit").map(|x| x.parse()).transpose()?.unwrap_or(
        if players || cmd == "media:dedupe" {
            i64::MAX
        } else {
            300
        },
    );
    if limit <= 0 {
        return Err("Positive --limit required".into());
    }
    if cmd == "media:dedupe" {
        return dedupe::run(db, &f, limit, apply).await;
    }
    if cmd == "media:top-up" {
        return listings::pictures(db, &f, &ids, limit, apply).await;
    }
    if matches!(cmd, "merchants:prices" | "media:video-thumbs") {
        return listings::run(db, cmd, &f, &ids, limit, apply).await;
    }
    if !matches!(cmd, "players:backfill" | "games:info" | "merchants:steam") {
        return catalog::run(db, cmd, &f, &ids, limit, apply).await;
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
    let pause = f
        .get("pause")
        .map(|s| s.parse::<u64>())
        .transpose()?
        .unwrap_or(1000);
    if pause > 60000 {
        return Err("pause exceeds 60000 milliseconds".into());
    }
    let selection = GameSelection::Requested { ids: &ids, limit };
    let plan = plan(db, cmd, &mut cache, selection, apply, pause).await?;
    if let Some(file) = f.get("plan").or_else(|| f.get("out")) {
        write(file, if players { &plan } else { &plan["posts"] })?
    }
    if let Some(file) = f.get("cache")
        && !Path::new(file).exists()
    {
        write(file, &cache)?
    }
    println!("{}", plan);
    Ok(())
}
fn names(title: &str, name: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let words = |text: &str| {
        text.replace(['™', '®', '©'], "")
            .nfkd()
            .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
            .collect::<String>()
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let name = words(name);
    let wanted = name.strip_prefix("the ").unwrap_or(&name);
    let wanted = wanted.strip_suffix(" demo").unwrap_or(wanted);
    !wanted.is_empty() && format!(" {} ", words(title)).contains(&format!(" {wanted} "))
}
enum GameSelection<'a> {
    Requested { ids: &'a [i32], limit: i64 },
    Recent(i32),
}

pub(super) async fn plan_daily_players(db: &Client, cache: &mut Value, days: i32) -> Result<Value> {
    plan(
        db,
        "players:backfill",
        cache,
        GameSelection::Recent(days),
        false,
        0,
    )
    .await
}

async fn plan(
    db: &Client,
    cmd: &str,
    cache: &mut Value,
    selection: GameSelection<'_>,
    apply: bool,
    pause: u64,
) -> Result<Value> {
    let (ids, limit, days) = match selection {
        GameSelection::Requested { ids, limit } => (ids, limit, None),
        GameSelection::Recent(days) => (&[][..], i64::MAX, Some(days)),
    };
    let players = cmd == "players:backfill";
    let mut pins = vec![];
    let mut review = vec![];
    let mut posts = vec![];
    let mut checked = 0;
    let mut failed = vec![];
    for r in db.query(GAMES, &[&ids, &players, &limit, &days]).await? {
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
        let mut app_ids = if own { merchants } else { ids(3) };
        let product: Option<&str> = r.get(4);
        let year: Option<i32> = r.get(5);
        if !players && app_ids.is_empty() {
            match steam::search(cache, &title, product, year, pause).await {
                Ok(Some(id)) => {
                    app_ids.insert(id);
                }
                Ok(None) => {}
                Err(e) => {
                    review.push(json!({"pinId":pin,"title":title,"why":e.to_string()}));
                }
            }
        }
        if app_ids.is_empty() && cmd != "games:info" {
            continue;
        }
        checked += 1;
        let mut apps = vec![];
        let mut seen = BTreeSet::new();
        for id in app_ids {
            let d = match lookup(cache, id).await {
                Ok(v) => v,
                Err(e) => {
                    if days.is_some() {
                        failed.push(format!("{pin}: {e}"));
                        apps.clear();
                        break;
                    }
                    review.push(json!({"pinId":pin,"appId":id,"title":title,"why":e.to_string()}));
                    continue;
                }
            };
            let name = d["name"].as_str().unwrap_or_default();
            let kind = d["type"].as_str().unwrap_or_default();
            let named =
                names(&title, name) || (!players && product.is_some_and(|s| names(s, name)));
            if !players && !own && !steam::fits(&d, year) {
                review.push(json!({"pinId":pin,"appId":id,"title":title,"why":"Steam release year mismatch"}));
                continue;
            }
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
            if cmd == "merchants:steam" {
                let mut merchant = json!({"label":"Steam","url":url});
                if let Some(price) = d["price"].as_f64().filter(|n| *n >= 0.) {
                    merchant["price"] = json!(price)
                }
                posts.push(json!({"pinId":pin,"merchants":[merchant]}));
            }
            if cmd == "merchants:steam" && apply {
                let price = d["price"].as_f64().filter(|n| *n >= 0.);
                db.execute(r#"INSERT INTO "Merchant" ("pinId",label,url,price) SELECT $1,'Steam',$2,$3::float8 WHERE NOT EXISTS(SELECT 1 FROM "Merchant" WHERE "pinId"=$1 AND url ILIKE 'https://store.steampowered.com/%')"#,&[&pin,&url,&price]).await?;
            }
            if !players || apps.len() >= 5 {
                break;
            }
        }
        if cmd == "games:info" {
            let app = apps
                .first()
                .and_then(|a| a["appId"].as_i64())
                .and_then(|v| i32::try_from(v).ok());
            if let Some(body) = game::build(cache, &title, product, year, app, pause).await? {
                if apply {
                    game::store(db, pin, &body).await?;
                }
                posts.push(json!({"pinId":pin,"body":body}));
            }
        }
        apps.truncate(5);
        if !apps.is_empty() {
            pins.push(json!({"pinId":pin,"title":title,"apps":apps}))
        }
    }
    Ok(if days.is_some() {
        json!({"pins":pins,"review":review,"failed":failed,"checked":checked})
    } else if !players {
        json!({"pins":pins,"review":review,"posts":posts})
    } else {
        json!({"pins":pins,"review":review})
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_pins() {
        let args = ["--pin", "2", "--pin=4", "--ids", "1,2", "--distance", "10"].map(str::to_owned);
        assert_eq!(
            selected(&options("media:dedupe", &args).unwrap()).unwrap(),
            vec![2, 4, 1]
        );
        assert!(options("media:top-up", &["--delay=NaN".into()]).is_err());
    }
    #[test]
    fn steam_whole_words() {
        assert!(names("Hades II Launches", "Hades II™ Demo"));
        assert!(!names("Cartoon", "Art"));
        assert!(names("A Pokémon announcement", "The Pokemon"));
    }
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
