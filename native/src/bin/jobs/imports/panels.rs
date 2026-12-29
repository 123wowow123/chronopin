use super::*;
const DATA: &str = include_str!("personality.json");
const PREFIX: &str = "AA-PersonalityBench";
const SOURCE: &str = "https://artificialanalysis.ai/articles/aa-personalitybench";
fn make(data: &Value, label: &str) -> Result<Value> {
    let models = data["models"].as_array().ok_or("Missing model set")?;
    let bars = |key: &str| {
        let mut rows = models
            .iter()
            .map(|m| {
                let mut row = json!({"label":m["label"],"value":m[key]});
                if m["label"] == label {
                    row["highlight"] = json!(true)
                }
                row
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|r| std::cmp::Reverse(r["value"].as_i64()));
        rows
    };
    let rows = |lang: &Value| {
        models
            .iter()
            .map(|m| {
                let effort = m["effort"].as_str().unwrap_or_default();
                let localized = lang["effort"][effort].as_str().unwrap_or(effort);
                json!([
                    format!("{} ({localized})", m["label"].as_str().unwrap_or_default()),
                    m["transparency"].to_string(),
                    format!(
                        "{} ({})",
                        m["friendly"],
                        m["ci"].as_str().unwrap_or_default()
                    ),
                    m["words"].to_string(),
                    m["lists"].to_string(),
                    m["bold"].to_string()
                ])
            })
            .collect::<Vec<_>>()
    };
    let mut a = json!({});
    let mut b = json!({});
    let mut t = json!({});
    for (k, tr) in data["tr"].as_object().ok_or("Missing translations")? {
        let note = |key: &str| {
            format!(
                "{}{}",
                tr[key].as_str().unwrap_or_default(),
                tr["note"].as_str().unwrap_or_default()
            )
        };
        a[k] = json!({"title":tr["tTitle"],"unit":tr["idxUnit"],"note":note("tLead")});
        b[k] = json!({"title":tr["fTitle"],"unit":"Elo","note":note("fLead")});
        t[k] = json!({"title":tr["tabTitle"],"columns":tr["cols"],"rows":rows(tr),"note":note("tabLead")});
    }
    let note = "Artificial Analysis launch snapshot from 19 October 2026. The study used 900 private questions without a system prompt and pairwise judgments by Gemini 3.8 Flash, Claude Sonnet 5.5 and GLM 5.3 Flash. Scores describe the strength of a trait. They do not establish model quality.";
    Ok(json!({"charts":[
 {"title":format!("{PREFIX}: Transparency index"),"unit":"index (1-100)","higherIsBetter":true,"sourceUrl":SOURCE,"bars":bars("transparency"),"note":format!("Percentile for truthfulness, uncertainty, assumptions, nuance and independence. {note}"),"i18n":a},
 {"title":format!("{PREFIX}: Friendly trait"),"unit":"Elo","sourceUrl":SOURCE,"bars":bars("friendly"),"note":format!("Pairwise Elo with GPT-6.1 Sol anchored at 1000. {note}"),"i18n":b}],
 "tables":[{"title":format!("{PREFIX}: personality and style"),"sourceUrl":SOURCE,"columns":["Model","Transparency index","Friendly Elo (95% CI)","Words per reply","Lists per reply","Bold per reply"],"rows":rows(&Value::Null),"note":format!("Style counts are averages per response. {note}"),"i18n":t}]}))
}
fn merge(old: &Value, panels: &Value) -> Result<Value> {
    let mut output = json!({});
    for k in ["charts", "tables"] {
        let mut rows = old[k]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| !r["title"].as_str().is_some_and(|s| s.starts_with(PREFIX)))
            .cloned()
            .collect::<Vec<_>>();
        rows.extend(
            panels[k]
                .as_array()
                .ok_or("Invalid panel collection")?
                .iter()
                .cloned(),
        );
        output[k] = json!(rows);
    }
    shared::check("performance", &output, &Value::Null)
}
pub(super) async fn run(tx: &Transaction<'_>, f: &Flags) -> Result<u64> {
    let data: Value = serde_json::from_str(DATA)?;
    let mut dump = json!({});
    let mut count = 0;
    for (key, label) in data["pins"].as_object().ok_or("Missing pin labels")? {
        let pin: i32 = key.parse()?;
        let panels = make(&data, label.as_str().ok_or("Invalid label")?)?;
        dump[key] = panels.clone();
        let Some(row)=tx.query_opt(r#"SELECT to_jsonb(x) FROM "Pin" p LEFT JOIN "PinPerf" x ON x."pinId"=p.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL FOR UPDATE OF p"#,&[&pin]).await?else{continue};
        let old = row.get::<_, Option<Value>>(0).unwrap_or_default();
        let next = merge(&old, &panels)?;
        if old["charts"] != next["charts"] || old["tables"] != next["tables"] {
            count+=tx.execute(r#"INSERT INTO "PinPerf" ("pinId",charts,tables,"checkedAt") VALUES($1,$2,$3,now()) ON CONFLICT ("pinId") DO UPDATE SET charts=excluded.charts,tables=excluded.tables,"checkedAt"=now()"#,&[&pin,&next["charts"],&next["tables"]]).await?;
        }
    }
    if let Some(file) = f.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(file)?, &dump)?
    }
    Ok(count)
}
#[test]
fn localized_and_repeatable() {
    let data: Value = serde_json::from_str(DATA).unwrap();
    for label in data["pins"].as_object().unwrap().values() {
        let panel = make(&data, label.as_str().unwrap()).unwrap();
        assert_eq!(panel["tables"][0]["i18n"].as_object().unwrap().len(), 15);
        assert_eq!(
            panel["charts"][0]["bars"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["highlight"] == true)
                .count(),
            1
        );
        assert_eq!(merge(&panel, &panel).unwrap(), panel);
    }
}
