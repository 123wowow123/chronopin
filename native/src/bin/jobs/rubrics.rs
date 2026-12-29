use super::*;
use tokio_postgres::Transaction;
#[allow(dead_code)]
#[path = "../../pages/source_wiki.rs"]
mod source;
#[path = "../../author/rubric_values.rs"]
mod values;

fn spec(kind: &str) -> Result<values::Spec> {
    values::SPECS
        .iter()
        .copied()
        .find(|s| s.0 == kind)
        .ok_or_else(|| "Unknown rubric".into())
}
pub(super) fn body(kind: &str, item: &Value, url: Option<&str>) -> Result<Value> {
    let mut fields = if kind == "taste" {
        let mut input = item.as_object().ok_or("Invalid profile")?.clone();
        input.remove("pinId");
        input.insert("sourceUrl".into(), json!(url.filter(|u| values::http(u))));
        Value::Object(input)
    } else {
        let mut input = item["scores"].clone();
        if !input.is_object() {
            return Err("Missing scores".into());
        }
        for k in ["basis", "sourceUrl", "reviews"] {
            if let Some(value) = item.get(k) {
                input[k] = value.clone();
            }
        }
        if kind == "car-performance" {
            input["rubricYear"] = item
                .get("rubricYear")
                .filter(|y| !y.is_null())
                .cloned()
                .unwrap_or(json!(2026))
        }
        input
    };
    fields["source"] = json!("session");
    Ok(fields)
}
async fn citation(
    tx: &Transaction<'_>,
    pin: i32,
    original: Option<&str>,
    v: &Value,
    dry: bool,
) -> Result<()> {
    let link = v["url"]
        .as_str()
        .filter(|s| values::http(s))
        .ok_or("Invalid citation URL")?;
    let key = source::wiki_key(link).ok_or("Unsupported citation URL")?;
    let primary = original.and_then(source::wiki_key).as_deref() == Some(&key);
    let title = v["title"]
        .as_str()
        .map(|s| s.trim().chars().take(1024).collect::<String>());
    let reasoning = v["reasoning"]
        .as_str()
        .map(|s| s.trim().chars().take(1000).collect::<String>());
    let mut entry = v.clone();
    entry["generatedBy"] = json!("process:dining-rubric");
    if !entry["wiki"].is_null() && !source::check(&entry) {
        return Err(format!("Invalid source page for {link}").into());
    }
    if dry {
        return Ok(());
    }
    if !primary {
        tx.execute(
            r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning)
 SELECT $1::int,$2::text,$3::text,90,$4::text WHERE NOT EXISTS(SELECT 1 FROM "PinReference" WHERE "pinId"=$1 AND url=$2::text)"#,
            &[&pin, &link, &title, &reasoning],
        )
        .await?;
    }
    let id: i32 = tx
        .query_one(
            r#"INSERT INTO "Source" ("urlKey",url,title,kind) VALUES($1,$2,$3,'web')
 ON CONFLICT ("urlKey") DO UPDATE SET title=coalesce("Source".title,excluded.title) RETURNING id"#,
            &[&key, &link, &title],
        )
        .await?
        .get(0);
    let role = if primary { "source" } else { "reference" };
    tx.execute(
        r#"INSERT INTO "PinSource" ("pinId","sourceId",role) VALUES($1,$2,$3)
 ON CONFLICT ("pinId","sourceId") DO UPDATE SET "utcRemovedDateTime"=NULL,role=excluded.role"#,
        &[&pin, &id, &role],
    )
    .await?;
    if !entry["wiki"].is_null() {
        let outcome = source::apply(tx, &entry, v["rewrite"] == true).await?;
        if !matches!(outcome["status"].as_str(), Some("saved" | "unchanged")) {
            return Err(format!("Source rejected: {outcome}").into());
        }
        tx.execute(r#"UPDATE "PinSource" SET "summarizedWikiVersion"=(SELECT "wikiVersion" FROM "Source" WHERE id=$2) WHERE "pinId"=$1 AND "sourceId"=$2"#,&[&pin,&id]).await?;
    }
    Ok(())
}
pub(super) async fn store(tx: &Transaction<'_>, table: &str, id: i32, data: Value) -> Result<bool> {
    let columns = data
        .as_object()
        .ok_or("Empty rubric")?
        .keys()
        .map(|k| format!("\"{k}\""))
        .collect::<Vec<_>>();
    let updates = columns
        .iter()
        .map(|k| format!("{k}=excluded.{k}"))
        .collect::<Vec<_>>()
        .join(",");
    let columns = columns.join(",");
    let sql = format!(
        r#"INSERT INTO "{table}" ("pinId",{columns}) SELECT $1,{columns} FROM jsonb_populate_record(NULL::"{table}",$2)
 ON CONFLICT ("pinId") DO UPDATE SET {updates},"checkedAt"=now() WHERE "{table}".source<>'hand'"#
    );
    Ok(tx.execute(&sql, &[&id, &data]).await? == 1)
}
pub(super) async fn run(db: &mut Client, root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let flags = parse(args, &["apply", "dry", "dry-run"], &["file", "out"])?;
    let (kind, file) = match cmd {
        "products:taste" => ("taste", "scripts/products/taste.json"),
        "products:carperf" => ("car-performance", "scripts/products/carPerf.json"),
        "restaurants:dining" => ("dining", "scripts/restaurants/diningRubric.json"),
        _ => return Err("Unknown rubric command".into()),
    };
    let dry = flags.contains_key("dry")
        || flags.contains_key("dry-run")
        || kind == "taste" && !flags.contains_key("apply");
    let file = flags
        .get("file")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join(file));
    let items: Vec<Value> = serde_json::from_reader(fs::File::open(file)?)?;
    let rubric = spec(kind)?;
    let table = rubric.1;
    let query = format!(r#"SELECT to_jsonb(x) FROM "{table}" x WHERE "pinId"=$1 FOR UPDATE"#);
    let tx = db.transaction().await?;
    let mut jobs = vec![];
    let mut saved = 0;
    let mut kept = 0;
    let mut skipped = 0;
    for entry in items {
        let id = entry["pinId"].as_i64().and_then(|n| i32::try_from(n).ok());
        let url = entry["pinSourceUrl"].as_str();
        let pins=tx.query(r#"SELECT id,"sourceUrl" FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND (CASE WHEN $2::text IS NULL THEN id=$1 ELSE "sourceUrl"=$2 END) LIMIT 2 FOR UPDATE"#,&[&id,&url]).await?;
        let [pin] = pins.as_slice() else {
            skipped += 1;
            continue;
        };
        let pin_id: i32 = pin.get(0);
        let pin_url: Option<&str> = pin.get(1);
        let input = body(kind, &entry, pin_url)?;
        let old = tx
            .query_opt(&query, &[&pin_id])
            .await?
            .map(|r| r.get::<_, Value>(0))
            .unwrap_or_default();
        let manual = old["source"] == "hand";
        let data = values::validate(rubric, &input, if manual { &Value::Null } else { &old })
            .map_err(|_| {
                format!("Invalid {kind} scores, sources or review fields on pin {pin_id}")
            })?;
        if manual {
            kept += 1
        } else if !dry && store(&tx, table, pin_id, data).await? {
            saved += 1
        }
        if kind == "dining" {
            for item in entry["sources"].as_array().into_iter().flatten() {
                citation(&tx, pin_id, pin_url, item, dry).await?;
            }
        }
        jobs.push(json!({"pinId":pin_id,"body":input}));
    }
    if let Some(target) = flags.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(target)?, &jobs)?;
    }
    tx.commit().await?;
    println!(
        "{} valid, {saved} saved, {kept} manual, {skipped} missing or ambiguous",
        jobs.len()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn car() {
        let entry = json!({"scores":{"range":4,"charging":null,"acceleration":3.5,"assistance":1,"space":3,"value":2}});
        let input = body("car-performance", &entry, None).unwrap();
        let old = json!({"reviews":[{"url":"https://example.org"}]});
        let data = values::validate(spec("car-performance").unwrap(), &input, &old).unwrap();
        assert_eq!(data["reviews"], old["reviews"]);
        assert_eq!(data["rubricYear"], 2026);
        assert!(
            values::validate(
                spec("car-performance").unwrap(),
                &input,
                &json!({"source":"hand"})
            )
            .is_err()
        );
    }
    #[test]
    fn dining() {
        let item = json!({"scores":{"food":4,"service":3.5,"ambience":4,"value":null,"acclaim":5}});
        let input = body("dining", &item, None).unwrap();
        assert!(values::validate(spec("dining").unwrap(), &input, &Value::Null).is_ok());
        assert!(values::validate(spec("taste").unwrap(), &input, &Value::Null).is_err());
    }
}
