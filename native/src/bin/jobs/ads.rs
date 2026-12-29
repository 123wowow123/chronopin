use super::*;
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
#[path = "../../pages/ads/copy.rs"]
mod copy;
#[path = "../../pages/ads/identity.rs"]
mod identity;
#[path = "ads/listing.rs"]
mod listing;
#[path = "ads/manage.rs"]
mod manage;
#[path = "ads/session.rs"]
mod session;
#[path = "ads/stock.rs"]
mod stock;
#[path = "../../pages/ads/window.rs"]
mod window;
use listing::Reader;
use manage::{action, str_at};
const PRODUCT: Ads = Ads {
    table: "ProductAd",
    id: "productAdId",
};
static SHOPS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("ads/shops.json")).unwrap());

use sha1::{Digest, Sha1};
use std::io::Write;
pub(super) const LANGS: [&str; 15] = [
    "es", "fr", "de", "ja", "zh", "ko", "hi", "ar", "th", "it", "ru", "pt", "ms", "vi", "id",
];
#[derive(Clone, Copy)]
struct Ads {
    table: &'static str,
    id: &'static str,
}
const PIN: Ads = Ads {
    table: "PinAd",
    id: "pinAdId",
};
const HOLIDAY: Ads = Ads {
    table: "HolidayAd",
    id: "holidayAdId",
};
pub(super) fn hash(title: &str) -> String {
    hex::encode(Sha1::digest(title.as_bytes()))
}
fn valid(title: &str, locale: &str) -> bool {
    LANGS.contains(&locale)
        && title.chars().any(char::is_alphanumeric)
        && title.encode_utf16().count() <= 300
}
pub(super) async fn tool(
    db: &mut Client,
    cmd: &str,
    input: &Value,
    run: Option<i32>,
) -> Result<Value> {
    let pin = input["pinId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| *n > 0);
    let holiday = input["holiday"].as_str().filter(|s| !s.is_empty());
    let rows = match cmd {
        "save_ad_translations" | "pending_ad_translations" => {
            return session::sponsor(db, input, run, cmd == "save_ad_translations").await;
        }
        "add_pin_ad" | "add_holiday_ad" | "pin_ads_check" | "holiday_ads_check" => {
            let mut reader = Reader::new(env::var_os("CHRONOPIN_AD_FIXTURES").map(PathBuf::from))?;
            let table = if cmd.contains("holiday") {
                HOLIDAY
            } else {
                PIN
            };
            if cmd.starts_with("add_") {
                return table.add(db, &mut reader, input, run, cmd).await;
            }
            let limit = input["limit"].as_i64().unwrap_or(40).clamp(1, 80);
            let mut result = table.check(db, &mut reader, false, limit).await?;
            if table.table == "PinAd" {
                result["productAds"] = PRODUCT.check(db, &mut reader, false, limit).await?;
                result["movieMerchandise"] = stock::movies(db, &mut reader, &[], 6, 3).await?;
                result["needsAds"] =
                    stock::needing(db, input["pins"].as_i64().unwrap_or(20).clamp(1, 40)).await?;
            } else {
                let filled = stock::fill(db, &mut reader, None, run).await?;
                result
                    .as_object_mut()
                    .unwrap()
                    .extend(filled.as_object().unwrap().clone());
                result["coverage"] = stock::coverage(db).await?;
            }
            return Ok(result);
        }

        "pin_ads" => {
            db.query(
                r#"SELECT to_jsonb(a) FROM "PinAd" a WHERE "pinId"=$1 ORDER BY status,id"#,
                &[&pin.ok_or("Invalid pin")?],
            )
            .await?
        }
        "holiday_ads" => {
            db.query(
                r#"SELECT to_jsonb(a) FROM "HolidayAd" a WHERE holiday=$1 ORDER BY status,tier,id"#,
                &[&holiday.ok_or("Missing holiday")?],
            )
            .await?
        }
        "products" => {
            db.query(r#"SELECT to_jsonb(a) FROM "ProductAd" a ORDER BY id"#, &[])
                .await?
        }
        "remove_pin_ad" | "remove_holiday_ad" => {
            let asin = input["asin"]
                .as_str()
                .ok_or("Missing ASIN")?
                .to_ascii_uppercase();
            if asin.len() != 10 || !asin.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err("Invalid ASIN".into());
            }
            let tx = db.transaction().await?;
            let removed = if cmd == "remove_pin_ad" {
                tx.execute(
                    r#"DELETE FROM "PinAd" WHERE "pinId"=$1 AND asin=$2"#,
                    &[&pin.ok_or("Invalid pin")?, &asin],
                )
                .await?
            } else {
                tx.execute(
                    r#"DELETE FROM "HolidayAd" WHERE holiday=$1 AND asin=$2"#,
                    &[&holiday.ok_or("Missing holiday")?, &asin],
                )
                .await?
            } == 1;
            if removed && let Some(run) = run {
                let action = json!([{"tool":cmd,"at":chrono::Utc::now(),"pinId":pin,"detail":format!("{} {asin}",holiday.unwrap_or_default()).trim()}]);
                if tx.execute(r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,&[&run,&action]).await?!=1{return Err("Job already closed".into())}
            }
            tx.commit().await?;
            return Ok(json!({"removed":removed}));
        }
        _ => return Err("Unknown ad command".into()),
    };
    Ok(Value::Array(rows.iter().map(|r| r.get(0)).collect()))
}
impl Ads {
    async fn pending(
        self,
        db: &Client,
        locales: &[&str],
        limit: usize,
        ids: Option<&[i32]>,
    ) -> Result<Vec<Value>> {
        let Self { table, id } = self;
        let sql = format!(
            r#"SELECT a.id,a.title,coalesce((SELECT jsonb_object_agg(locale,trim("sourceHash")) FROM "{table}Translation" t WHERE t."{id}"=a.id),'{{}}'::jsonb) FROM "{table}" a WHERE status='ok' AND ($1::int[] IS NULL OR id=ANY($1)) ORDER BY id"#
        );
        let mut todo = vec![];
        for row in db.query(&sql, &[&ids]).await? {
            if todo.len() >= limit {
                break;
            }
            let title: &str = row.get(1);
            let key = hash(title);
            let have: Value = row.get(2);
            let missing = locales
                .iter()
                .copied()
                .filter(|l| have[*l] != key)
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                todo.push(json!({(id):row.get::<_,i32>(0),"title":title,"sourceHash":key,"locales":missing}));
            }
        }
        Ok(todo)
    }
    async fn apply(self, db: &mut Client, items: &[Value]) -> Result<usize> {
        let Self { table, id } = self;
        let lookup = format!(r#"SELECT title FROM "{table}" WHERE id=$1 FOR SHARE"#);
        let upsert = format!(
            r#"INSERT INTO "{table}Translation" ("{id}",locale,title,"sourceHash") VALUES ($1,$2,$3,$4)
 ON CONFLICT ("{id}",locale) DO UPDATE SET title=excluded.title,"sourceHash"=excluded."sourceHash","utcUpdatedDateTime"=now()"#
        );
        let tx = db.transaction().await?;
        let mut saved = 0;
        for v in items {
            let Some(key) = v[id].as_i64().and_then(|n| i32::try_from(n).ok()) else {
                eprintln!("Skipping invalid {id}");
                continue;
            };
            let locale = v["locale"].as_str().unwrap_or_default();
            let title = v["title"].as_str().unwrap_or_default().trim();
            if !valid(title, locale) {
                eprintln!("Invalid title or locale for {key}");
                continue;
            }
            let Some(row) = tx.query_opt(&lookup, &[&key]).await? else {
                eprintln!("No such ad {key}");
                continue;
            };
            let current = hash(row.get(0));
            if v["sourceHash"] != current {
                eprintln!("Ad {key} was renamed");
                continue;
            }
            tx.execute(&upsert, &[&key, &locale, &title, &current])
                .await?;
            saved += 1;
        }
        tx.commit().await?;
        Ok(saved)
    }
    async fn titles(self, db: &mut Client, args: &[String]) -> Result<()> {
        let f = parse(args, &[], &["export", "apply", "locale", "limit"])?;
        if let Some(path) = f.get("apply") {
            if f.len() != 1 {
                return Err("Use --apply alone".into());
            }
            let items: Vec<Value> = serde_json::from_reader(fs::File::open(path)?)?;
            println!("{} saved", self.apply(db, &items).await?);
            return Ok(());
        }
        let locales = LANGS
            .into_iter()
            .filter(|l| {
                f.get("locale")
                    .is_none_or(|asked| asked.split(',').any(|s| s.trim() == *l))
            })
            .collect::<Vec<_>>();
        if locales.is_empty() {
            return Err("No supported target languages".into());
        }
        let limit = f
            .get("limit")
            .map(|s| s.parse::<usize>())
            .transpose()?
            .unwrap_or(100000);
        let todo = self.pending(db, &locales, limit, None).await?;
        if let Some(path) = f.get("export") {
            let mut file = fs::File::create_new(path)?;
            serde_json::to_writer_pretty(&mut file, &todo)?;
            writeln!(file)?;
            println!("{} exported", todo.len());
            return Ok(());
        }
        if todo.is_empty() {
            println!("0 pending");
            return Ok(());
        }
        println!("{} saved", self.translate(db, todo).await?);
        Ok(())
    }
    async fn auto(self, db: &mut Client, ids: &[i32]) {
        if self.table == "ProductAd"
            || ids.is_empty()
            || cfg!(test)
            || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1")
            || env::var_os("ANTHROPIC_API_KEY").is_none()
        {
            return;
        }
        if let Err(err) = self.translate_configured(db, ids).await {
            eprintln!("{} translation deferred: {err}", self.table)
        }
    }
    async fn translate_configured(self, db: &mut Client, ids: &[i32]) -> Result<()> {
        let Some(row)=db.query_opt(r#"SELECT value->'locales' FROM "AppSetting" WHERE key='multilingual' AND EXISTS(SELECT FROM "AppSetting" WHERE key='autoTranslate' AND value->'enabled'='true'::jsonb)"#,&[]).await?else{return Ok(())};
        let locales: Option<Value> = row.get(0);
        let langs = LANGS
            .into_iter()
            .filter(|lang| {
                locales
                    .as_ref()
                    .and_then(Value::as_array)
                    .is_some_and(|l| l.iter().any(|v| v == *lang))
            })
            .collect::<Vec<_>>();
        if !langs.is_empty() {
            let todo = self.pending(db, &langs, ids.len(), Some(ids)).await?;
            if !todo.is_empty() {
                self.translate(db, todo).await?;
            }
        }
        Ok(())
    }
    async fn translate(self, db: &mut Client, todo: Vec<Value>) -> Result<usize> {
        let translator = super::translations::Translator::new()?;
        let mut saved = 0;
        for v in todo {
            let locales = v["locales"].as_array().unwrap();
            let result = translator
                .translate(v["title"].clone(), &v["locales"], true)
                .await?;
            let items=locales.iter().map(|l|json!({(self.id):v[self.id],"locale":l,"title":result[l.as_str().unwrap()],"sourceHash":v["sourceHash"]})).collect::<Vec<_>>();
            saved += self.apply(db, &items).await?;
        }
        Ok(saved)
    }
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let Some((op, args)) = args.split_first() else {
        return Err("Ad subcommand required".into());
    };
    if matches!(
        op.as_str(),
        "check" | "stock" | "coverage" | "movies" | "fill" | "add"
    ) {
        let split = args
            .iter()
            .position(|s| s.starts_with("--"))
            .unwrap_or(args.len());
        let (params, flags) = args.split_at(split);
        let f = match op.as_str() {
            "movies" => parse(flags, &[], &["ids", "max", "dir"])?,
            "fill" => parse(flags, &["curl"], &["holiday", "dir"])?,
            "check" => parse(flags, &["all"], &["dir"])?,
            _ => parse(flags, &[], &["dir"])?,
        };
        if f.contains_key("curl") {
            eprintln!("Using Rust HTTP transport. Use --dir for archived pages.")
        }
        let mut reader = Reader::new(f.get("dir").map(PathBuf::from))?;
        let table = match cmd {
            "ads:holiday" => HOLIDAY,
            "ads:products" => PRODUCT,
            _ => PIN,
        };
        let result = match (cmd, op.as_str(), params) {
            (_, "check", []) => {
                table
                    .check(db, &mut reader, f.contains_key("all"), 40)
                    .await?
            }
            ("ads:holiday", "coverage", []) => stock::coverage(db).await?,
            ("ads:holiday", "fill", []) => {
                stock::fill(db, &mut reader, f.get("holiday").map(String::as_str), None).await?
            }
            ("ads:holiday", "add", [holiday, url]) => {
                HOLIDAY
                    .add(
                        db,
                        &mut reader,
                        &json!({"holiday":holiday,"url":url}),
                        None,
                        op,
                    )
                    .await?
            }
            ("ads:pin", "add", [pin, url]) => {
                PIN.add(
                    db,
                    &mut reader,
                    &json!({"pinId":pin.parse::<i32>()?,"url":url}),
                    None,
                    op,
                )
                .await?
            }
            ("ads:products", "add", [url, categories @ ..]) => {
                PRODUCT
                    .add(
                        db,
                        &mut reader,
                        &json!({"url":url,"categories":categories}),
                        None,
                        op,
                    )
                    .await?
            }
            ("ads:products", "stock", []) => {
                let data: Value = serde_json::from_str(include_str!("ads/products.json"))?;
                let mut output = vec![];
                for v in data["products"].as_array().unwrap() {
                    let mut result = PRODUCT.add(db, &mut reader, v, None, op).await?;
                    result["url"] = v["url"].clone();
                    output.push(result)
                }
                Value::Array(output)
            }
            ("ads:pin", "movies", []) => {
                let ids = f
                    .get("ids")
                    .map(|s| {
                        s.split(',')
                            .map(|i| i.trim().parse::<i32>())
                            .collect::<std::result::Result<Vec<_>, _>>()
                    })
                    .transpose()?
                    .unwrap_or_default();
                let max = f
                    .get("max")
                    .map(|s| s.parse::<usize>())
                    .transpose()?
                    .unwrap_or(3);
                stock::movies(db, &mut reader, &ids, 100, max).await?
            }
            _ => return Err("Invalid ad operation".into()),
        };
        println!("{}", serde_json::to_string_pretty(&result)?);
        if cmd == "ads:products"
            && (result.get("rejected").is_some()
                || result
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v.get("rejected").is_some())))
        {
            return Err("Rejected products".into());
        }
        return Ok(());
    }
    let (name, v) = match (cmd, op.as_str(), args) {
        ("ads:products", "list", []) => ("products", json!({})),
        ("ads:pin", "list", [pin]) => ("pin_ads", json!({"pinId":pin.parse::<i32>()?})),
        ("ads:holiday", "list", [holiday]) => ("holiday_ads", json!({"holiday":holiday})),
        ("ads:holiday", "remove", [holiday, asin]) => {
            ("remove_holiday_ad", json!({"holiday":holiday,"asin":asin}))
        }
        ("ads:pin", "remove", [pin, asin]) => (
            "remove_pin_ad",
            json!({"pinId":pin.parse::<i32>()?,"asin":asin}),
        ),
        ("ads:pin", "titles", _) => return PIN.titles(db, args).await,
        ("ads:holiday", "titles", _) => return HOLIDAY.titles(db, args).await,
        _ => return Err("Invalid ad arguments, see jobs --help".into()),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&tool(db, name, &v, None).await?)?
    );
    Ok(())
}
#[cfg(test)]
#[test]
fn translation_checks() {
    assert_eq!(hash("abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert!(valid("画材", "ja"));
    assert!(!valid("empty", "en"));
    assert!(!valid("!", "fr"));
    assert!(!valid(&"ç".repeat(301), "fr"));
}
