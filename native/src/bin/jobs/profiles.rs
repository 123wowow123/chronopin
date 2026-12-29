use super::*;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
fn day(v: &Value) -> Option<NaiveDate> {
    v.as_str()?.parse().ok()
}
fn whole(v: &Value) -> Option<i64> {
    v.as_f64()
        .filter(|x| (0.0..1e13).contains(x))
        .map(|x| x.round() as i64)
}
fn currency(v: &Value) -> String {
    v.as_str()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .unwrap_or("USD")
        .to_ascii_uppercase()
}
fn kind<'a>(v: &'a Value, choices: &[&'a str]) -> &'a str {
    v.as_str()
        .filter(|s| choices.contains(s))
        .unwrap_or(choices[0])
}
fn earning(v: &Value) -> Option<Value> {
    let year = v["year"].as_i64().filter(|n| (1950..=2100).contains(n))?;
    let amount = whole(&v["amount"]);
    let (low, high) = if amount.is_none() {
        let (a, b) = (whole(&v["amountLow"])?, whole(&v["amountHigh"])?);
        (Some(a.min(b)), Some(a.max(b)))
    } else {
        (None, None)
    };
    let kind = kind(
        &v["kind"],
        &[
            "salary",
            "outside-income",
            "royalties",
            "investments",
            "pension",
            "endorsements",
            "prize-money",
            "business-income",
            "other",
        ],
    );
    Some(
        json!({"year":year,"kind":kind,"label":text(&v["label"],200).unwrap_or_default(),"amount":amount,"amountLow":low,"amountHigh":high,"sourceUrl":https(&v["sourceUrl"]),"currency":currency(&v["currency"]),"note":text(&v["note"],1000)}),
    )
}
fn matter(v: &Value) -> Option<Value> {
    let status = v["status"].as_str()?;
    if !matches!(
        status,
        "investigated"
            | "charged"
            | "convicted"
            | "pleaded-guilty"
            | "acquitted"
            | "dismissed"
            | "closed-no-action"
            | "settled"
            | "found-liable"
            | "sanctioned"
            | "findings-issued"
            | "pardoned"
            | "overturned"
    ) {
        return None;
    }
    let title = text(&v["title"], 400)?;
    let url = https(&v["sourceUrl"])?;
    let filed = day(&v["filedDate"]);
    let resolved = day(&v["resolvedDate"]).filter(|d| filed.is_none_or(|start| *d >= start));
    let kind = kind(
        &v["kind"],
        &[
            "other",
            "insider-trading",
            "securities",
            "corruption",
            "fraud",
            "tax",
            "campaign-finance",
            "ethics",
            "obstruction",
            "misconduct",
        ],
    );
    Some(
        json!({"kind":kind,"status":status,"title":title,"sourceUrl":url,"summary":text(&v["summary"],2000),"authority":text(&v["authority"],200),"filedDate":filed,"resolvedDate":resolved,"penalty":text(&v["penalty"],500),"asOf":day(&v["asOf"])}),
    )
}
fn axes(v: &Value, radar: bool, skip: &[String]) -> Value {
    let mut out = json!({});
    for key in [
        "standing",
        "health",
        "social",
        "economic",
        "education",
        "wealth",
        "position",
        "misconduct",
    ] {
        if radar && matches!(key, "education" | "wealth" | "position" | "misconduct") {
            continue;
        }
        let axis = &v[key];
        let Some(score) = axis["score"].as_f64().filter(|x| (0.0..=5.0).contains(x)) else {
            continue;
        };
        let Some(url) = https(&axis["evidenceUrl"]) else {
            continue;
        };
        if skipped(url, skip)
            || !matches!(axis["confidence"].as_str(), Some("high" | "medium" | "low"))
        {
            continue;
        }
        out[key] = json!({"score":(score*2.).round()/2.,"basis":text(&axis["basis"],600),"confidence":axis["confidence"],"evidenceUrl":url});
    }
    out
}
fn skipped(url: &str, skip: &[String]) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.host_str().is_some_and(|host| {
            skip.iter()
                .any(|s| host == s || host.ends_with(&format!(".{s}")))
        })
    })
}
fn child(group: &str, v: &Value) -> Option<Value> {
    match group {
        "earnings" => earning(v),
        "matters" => matter(v),
        "trips" => {
            let destination = text(&v["destination"], 200)?;
            let start = day(&v["startDate"])?;
            Some(
                json!({"destination":destination,"startDate":start,"endDate":day(&v["endDate"]).filter(|d|*d>=start),"kind":kind(&v["kind"],&["leisure","sponsored","official"]),"note":text(&v["note"],1000),"sourceUrl":https(&v["sourceUrl"])}),
            )
        }
        "properties" => {
            let name = text(&v["name"], 200)?;
            Some(
                json!({"name":name,"kind":kind(&v["kind"],&["residence","second-home","investment","land","other"]),"location":text(&v["location"],200),"valueLow":whole(&v["valueLow"]),"valueHigh":whole(&v["valueHigh"]),"currency":currency(&v["currency"]),"acquiredYear":v["acquiredYear"].as_i64().filter(|y|(1701..2100).contains(y)),"asOf":day(&v["asOf"]),"sourceUrl":https(&v["sourceUrl"]),"note":text(&v["note"],1000)}),
            )
        }
        "phases" => {
            let label = text(&v["label"], 80)?;
            let data = axes(&v["axes"], false, &[]);
            if data == json!({}) {
                return None;
            }
            let start = v["startYear"]
                .as_i64()
                .filter(|y| (1500..=2200).contains(y));
            let end = v["endYear"]
                .as_i64()
                .filter(|y| (start.unwrap_or(1500)..=2200).contains(y));
            Some(
                json!({"label":label,"origin":"hand","startYear":start,"endYear":end,"summary":text(&v["summary"],600),"axes":data}),
            )
        }
        "researchNotes" => {
            let topic = v["topic"].as_str().filter(|s| {
                matches!(
                    *s,
                    "legal" | "society" | "standing" | "education" | "wealth" | "other"
                )
            })?;
            let note = text(&v["note"], 4000)?;
            let urls = v["unciteable"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|u| {
                    https(&u["url"]).map(|url| json!({"url":url,"why":text(&u["why"],200)}))
                })
                .take(20)
                .collect::<Vec<_>>();
            Some(
                json!({"topic":topic,"note":note,"coverage":kind(&v["coverage"],&["partial","searched","not-found"]),"checkedDate":day(&v["checkedDate"]).unwrap_or_else(||Utc::now().date_naive()),"unciteable":urls}),
            )
        }
        "contributions" => {
            let title = text(&v["title"], 400)?;
            let mut c = json!({"kind":kind(&v["kind"],&["law","bill","executive-order","committee","office","initiative","award","work","company","record","other"]),"title":title,"summary":text(&v["summary"],2000),"role":text(&v["role"],16),"date":day(&v["date"]),"reference":text(&v["reference"],120),"importance":v["importance"].as_i64().filter(|n|(1..=5).contains(n)).unwrap_or(3),"sourceUrl":https(&v["sourceUrl"]),"origin":kind(&v["origin"],&["hand","congress","wikidata"])});
            if let Some(impact) = impact(&v["impact"]) {
                c.as_object_mut()?.extend(impact.as_object()?.clone());
            }
            Some(c)
        }
        _ => None,
    }
}
fn base(v: &Value) -> Result<Value> {
    let name = text(&v["name"], 200).ok_or("Expected a person name")?;
    let slug = name
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        return Err("Person name produces no URL slug".into());
    }
    let mut p = json!({"name":name,"slug":slug});
    for (key, n) in [
        ("office", 200),
        ("jurisdiction", 120),
        ("party", 80),
        ("politics", 1000),
        ("description", 4000),
        ("photoCredit", 300),
        ("bioguideId", 12),
    ] {
        if let Some(t) = text(&v[key], n) {
            p[key] = json!(t);
        }
    }
    for key in [
        "birthDate",
        "deathDate",
        "inOfficeSince",
        "leftOfficeDate",
        "mattersCheckedDate",
    ] {
        if let Some(d) = day(&v[key]) {
            p[key] = json!(d);
        }
    }
    for key in ["wikiUrl", "websiteUrl", "photoUrl", "politicsSourceUrl"] {
        if let Some(url) = https(&v[key]) {
            p[key] = json!(url);
        }
    }
    if let Some(id) = v["govtrackId"]
        .as_i64()
        .filter(|n| *n > 0 && *n <= i32::MAX.into())
    {
        p["govtrackId"] = json!(id);
    }
    if let Some(q) = v["wikidataId"].as_str().filter(|q| {
        q.starts_with('Q')
            && (2..=13).contains(&q.len())
            && q[1..].bytes().all(|b| b.is_ascii_digit())
    }) {
        p["wikidataId"] = json!(q);
    }
    if matches!(
        v["role"].as_str(),
        Some(
            "president"
                | "vice-president"
                | "cabinet"
                | "senator"
                | "representative"
                | "governor"
                | "other"
        )
    ) {
        p["role"] = v["role"].clone();
    }
    for (key, n) in [("health", 2000), ("religion", 120)] {
        let field = format!("{key}SourceUrl");
        if let (Some(t), Some(url)) = (text(&v[key], n), https(&v[&field])) {
            p[key] = json!(t);
            p[field] = json!(url);
            if key == "health" {
                p["healthAsOf"] = json!(day(&v["healthAsOf"]));
            }
        }
    }
    if let (Some(weight), Some(source)) = (
        v["weightKg"]
            .as_f64()
            .filter(|w| (25.0..=400.0).contains(w)),
        https(&v["weightSourceUrl"]),
    ) {
        p["weightKg"] = json!((weight * 10.).round() / 10.);
        p["weightSourceUrl"] = json!(source);
        p["weightAsOf"] = json!(day(&v["weightAsOf"]));
    }
    if let (Some(level), Some(source)) = (
        v["educationLevel"]
            .as_f64()
            .filter(|s| (1.0..=5.0).contains(s)),
        https(&v["educationSourceUrl"]),
    ) {
        p["educationLevel"] = json!((level * 2.).round() / 2.);
        p["educationNote"] = json!(text(&v["educationNote"], 300));
        p["educationSourceUrl"] = json!(source);
    }
    Ok(p)
}

async fn save_base(tx: &Transaction<'_>, mut p: Value) -> Result<i32> {
    let slug = p["slug"].as_str().unwrap().to_owned();
    let person=tx.query_opt(r#"WITH data AS (SELECT * FROM jsonb_populate_record(NULL::"Person",$1))
        SELECT p.id FROM "Person" p,data d WHERE p."bioguideId"=d."bioguideId" OR p."govtrackId"=d."govtrackId"
        OR p."wikidataId"=d."wikidataId" OR p."wikiUrl"=d."wikiUrl" OR (p.slug=d.slug
        AND (p."bioguideId" IS NULL OR d."bioguideId" IS NULL OR p."bioguideId"=d."bioguideId")
        AND (p."govtrackId" IS NULL OR d."govtrackId" IS NULL OR p."govtrackId"=d."govtrackId")
        AND (p."wikidataId" IS NULL OR d."wikidataId" IS NULL OR p."wikidataId"=d."wikidataId")) FOR UPDATE OF p"#,&[&p]).await?;
    let keys = p
        .as_object()
        .unwrap()
        .keys()
        .map(|s| tables::quote(s))
        .collect::<Vec<_>>();
    if let Some(row) = person {
        let id: i32 = row.get(0);
        let changes = keys
            .iter()
            .filter(|k| !matches!(k.as_str(), "\"name\"" | "\"slug\""))
            .map(|k| format!("{k}=coalesce(d.{k},p.{k})"))
            .chain(std::iter::once("\"utcUpdatedDateTime\"=now()".to_owned()))
            .collect::<Vec<_>>()
            .join(",");
        tx.execute(&format!(r#"UPDATE "Person" p SET {changes} FROM jsonb_populate_record(NULL::"Person",$1) d WHERE p.id=$2"#),&[&p,&id]).await?;
        return Ok(id);
    }
    let mut n = 2;
    while tx
        .query_opt(
            r#"SELECT id FROM "Person" WHERE slug=$1"#,
            &[&p["slug"].as_str()],
        )
        .await?
        .is_some()
    {
        p["slug"] = json!(format!("{slug}-{n}"));
        n += 1;
    }
    let cols = keys.join(",");
    Ok(tx.query_one(&format!(r#"INSERT INTO "Person" ({cols}) SELECT {cols} FROM jsonb_populate_record(NULL::"Person",$1) RETURNING id"#),&[&p]).await?.get(0))
}

async fn append(tx: &Transaction<'_>, id: i32, table: &str, row: &Value) -> Result<u64> {
    let cols = row
        .as_object()
        .unwrap()
        .keys()
        .map(|s| tables::quote(s))
        .collect::<Vec<_>>()
        .join(",");
    Ok(tx.execute(&format!(r#"INSERT INTO "{table}" ("personId",{cols}) SELECT $1,{cols} FROM jsonb_populate_record(NULL::"{table}",$2) ON CONFLICT DO NOTHING"#),&[&id,row]).await?)
}
const CHILDREN: &[(&str, &str)] = &[
    ("earnings", "PersonEarning"),
    ("contributions", "PersonContribution"),
    ("properties", "PersonProperty"),
    ("trips", "PersonTrip"),
    ("matters", "PersonMatter"),
    ("phases", "PersonPhase"),
    ("researchNotes", "PersonResearchNote"),
];

async fn apply(tx: &Transaction<'_>, v: &Value, dry: bool) -> Result<()> {
    let p = base(v)?;
    let id = if dry { 0 } else { save_base(tx, p).await? };
    for &(group, table) in CHILDREN {
        let Some(list) = v.get(group) else { continue };
        let mut rows = list
            .as_array()
            .ok_or_else(|| format!("{group} must be an array"))?
            .iter()
            .map(|r| child(group, r).ok_or_else(|| format!("Invalid {group} entry")))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if dry {
            continue;
        }
        let mut condition = "";
        if group == "contributions" {
            if !rows.is_empty() && rows.iter().all(|c| c["origin"] != "hand") {
                condition = "AND origin<>'hand'";
            }
            for row in &mut rows {
                if row["impactScores"].is_null()&&let Some(old)=tx.query_opt(r#"SELECT jsonb_build_object('impactScores',"impactScores",'impactConfidence',"impactConfidence",'impactContested',"impactContested",'impactBasis',"impactBasis",'impactEvidenceUrl',"impactEvidenceUrl",'impactAssessedDate',"impactAssessedDate") FROM "PersonContribution" WHERE "personId"=$1 AND kind=$2 AND title=$3 AND reference IS NOT DISTINCT FROM $4 AND "impactScores" IS NOT NULL LIMIT 1"#,&[&id,&row["kind"].as_str(),&row["title"].as_str(),&row["reference"].as_str()]).await?{
                    row.as_object_mut().unwrap().extend(old.get::<_,Value>(0).as_object().unwrap().clone());
                }
            }
        }
        tx.execute(
            &format!(r#"DELETE FROM "{table}" WHERE "personId"=$1 {condition}"#),
            &[&id],
        )
        .await?;
        for row in rows {
            append(tx, id, table, &row).await?;
        }
    }
    if !dry {
        rebuild(tx, id).await?;
    }
    Ok(())
}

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
                apply(&tx, &e, dry).await?;
                n += 1;
                continue;
            }
            let Some(id) = e["id"].as_i64().and_then(|x| i32::try_from(x).ok()) else {
                continue;
            };
            let Some(person)=tx.query_opt(r#"SELECT "educationLevel" IS NULL FROM "Person" WHERE id=$1 AND name::text=$2 FOR UPDATE"#,&[&id,&e["name"].as_str()]).await?else{continue};
            if cmd == "people:gap" {
                let p = base(&e)?;
                if person.get::<_, bool>(0) && !p["educationLevel"].is_null() && !dry {
                    tx.execute(r#"UPDATE "Person" p SET "educationLevel"=d."educationLevel","educationNote"=d."educationNote","educationSourceUrl"=d."educationSourceUrl"
                        FROM jsonb_populate_record(NULL::"Person",$2) d WHERE p.id=$1"#,&[&id,&p]).await?;
                }
                for raw in e["earnings"].as_array().into_iter().flatten() {
                    if let Some(row) = earning(raw)
                        && !row["sourceUrl"].is_null()
                        && !dry
                    {
                        append(&tx, id, "PersonEarning", &row).await?;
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
                            append(&tx,id,"PersonMatter",&m).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_evidence() {
        let p=base(&json!({"name":"Jane Doe","weightKg":80,"religion":"unsourced","educationLevel":5,"health":"unsupported"})).unwrap();
        assert_eq!(p, json!({"name":"Jane Doe","slug":"jane-doe"}));
        assert!(matter(&json!({"title":"claim","status":"charged"})).is_none());
        assert_eq!(
            earning(&json!({"year":2022,"amountLow":5,"amountHigh":1})).unwrap()["amountHigh"],
            5
        );
    }
    #[test]
    fn preserve_researched_axes() {
        let input = json!({"position":{"score":2.1,"confidence":"high","evidenceUrl":"https://example.org/page"},"health":{"score":1.25,"confidence":"medium","evidenceUrl":"https://docs.example.org/test"}});
        assert_eq!(axes(&input, true, &[])["health"]["score"], 1.5);
        assert_eq!(axes(&input, true, &["example.org".into()]), json!({}));
    }
}
