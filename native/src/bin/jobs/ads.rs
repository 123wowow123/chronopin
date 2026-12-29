use super::*;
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
    async fn pending(self, db: &Client, locales: &[&str], limit: usize) -> Result<Vec<Value>> {
        let Self { table, id } = self;
        let sql = format!(
            r#"SELECT a.id,a.title,coalesce((SELECT jsonb_object_agg(locale,trim("sourceHash")) FROM "{table}Translation" t WHERE t."{id}"=a.id),'{{}}'::jsonb) FROM "{table}" a WHERE status='ok' ORDER BY id"#
        );
        let mut todo = vec![];
        for row in db.query(&sql, &[]).await? {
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
        let todo = self.pending(db, &locales, limit).await?;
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
        println!("{saved} saved");
        Ok(())
    }
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let Some((op, args)) = args.split_first() else {
        return Err("Ad subcommand required".into());
    };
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
