use super::shared::{append, apply, axes, base, earning, matter, save, skipped};
use super::*;
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let (f, paths) = files(
        args,
        if cmd == "people:radar" {
            &["skip-hosts"]
        } else {
            &[]
        },
    )?;
    let dry = f.contains_key("dry-run");
    let skip = f
        .get("skip-hosts")
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let tx = db.transaction().await?;
    let mut n = 0;
    for path in paths {
        let entries: Vec<Value> = serde_json::from_reader(fs::File::open(path)?)?;
        for e in entries {
            if cmd == "people:apply" {
                if dry {
                    apply(None, &tx, &e, true)
                        .await
                        .map_err(|e| e.to_string())?;
                } else {
                    save(&tx, &e, None).await.map_err(|e| e.to_string())?;
                }
                n += 1;
                continue;
            }
            let Some(id) = e["id"].as_i64().and_then(|x| i32::try_from(x).ok()) else {
                continue;
            };
            let Some(person)=tx.query_opt(r#"SELECT "educationLevel" IS NULL FROM "Person" WHERE id=$1 AND name::text=$2 FOR UPDATE"#,&[&id,&e["name"].as_str()]).await?else{continue};
            if cmd == "people:gap" {
                let p = base(&e).map_err(|e| e.to_string())?;
                if person.get::<_, bool>(0) && !p["educationLevel"].is_null() && !dry {
                    tx.execute(r#"UPDATE "Person" p SET "educationLevel"=d."educationLevel","educationNote"=d."educationNote","educationSourceUrl"=d."educationSourceUrl"
                        FROM jsonb_populate_record(NULL::"Person",$2) d WHERE p.id=$1"#,&[&id,&p]).await?;
                }
                for raw in e["earnings"].as_array().into_iter().flatten() {
                    if let Some(row) = earning(raw)
                        && !row["sourceUrl"].is_null()
                        && !dry
                    {
                        append(&tx, id, "PersonEarning", &row)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                }
            } else {
                if e["mattersChecked"] == true {
                    for m in e["matters"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(matter)
                    {
                        let url = m["sourceUrl"].as_str().unwrap();
                        if !skipped(url,&skip)&&!dry&&tx.query_opt(r#"SELECT 1 FROM "PersonMatter" WHERE "personId"=$1 AND title=$2 AND "sourceUrl"=$3 LIMIT 1"#,&[&id,&m["title"].as_str(),&url]).await?.is_none(){
                            append(&tx,id,"PersonMatter",&m).await.map_err(|e|e.to_string())?;
                            tx.execute(r#"UPDATE "Person" SET "mattersCheckedDate"=coalesce("mattersCheckedDate",current_date) WHERE id=$1"#,&[&id]).await?;
                        }
                    }
                }
                let data = axes(&e["axes"], true, &skip);
                if data != json!({}) && !dry {
                    let changed=tx.execute(r#"UPDATE "PersonPhase" SET axes=$2::jsonb||axes WHERE id=(SELECT id FROM "PersonPhase" WHERE "personId"=$1 AND origin<>'generated' ORDER BY "startYear" DESC NULLS LAST,id DESC LIMIT 1)"#,&[&id,&data]).await?;
                    if changed == 0 {
                        tx.execute(r#"INSERT INTO "PersonPhase" ("personId",label,axes,origin) VALUES($1,'Overview',$2,'hand') ON CONFLICT ("personId",label) DO UPDATE SET axes="PersonPhase".axes||excluded.axes,origin='hand'"#,&[&id,&data]).await?;
                    }
                }
            }
            if !dry {
                rebuild(&tx, id).await?;
            }
            n += 1;
        }
    }
    tx.commit().await?;
    println!("{n} profiles {}", if dry { "checked" } else { "saved" });
    Ok(())
}
