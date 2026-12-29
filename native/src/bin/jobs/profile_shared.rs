use chrono::{NaiveDate, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::Transaction;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub(super) fn text(v: &Value, n: usize) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(n).collect())
}
pub(super) fn https(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| {
        s.len() <= 2000
            && url::Url::parse(s).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
    })
}
pub(super) fn impact(v: &Value) -> Option<Value> {
    let url = https(&v["evidenceUrl"])?;
    if !matches!(v["confidence"].as_str(), Some("high" | "medium" | "low")) {
        return None;
    }
    let mut scores = json!({});
    for key in [
        "efficiency",
        "externalities",
        "growth",
        "fiscal",
        "distortion",
        "distribution",
    ] {
        if let Some(n) = v["scores"][key]
            .as_f64()
            .filter(|n| (-2.0..=2.0).contains(n))
        {
            scores[key] = json!((n * 2. + 0.5).floor() / 2.);
        }
    }
    if scores.as_object()?.is_empty() {
        return None;
    }
    Some(
        json!({"impactScores":scores,"impactConfidence":v["confidence"],"impactContested":v["contested"]==true,
        "impactBasis":text(&v["basis"],1000),"impactEvidenceUrl":url,"impactAssessedDate":v["assessedDate"].as_str().and_then(|s|s.parse::<NaiveDate>().ok())}),
    )
}
fn references(profile: &Value) -> Vec<(String, bool)> {
    let mut rows = vec![];
    if let Some(id) = profile["bioguideId"].as_str().filter(|s| {
        s.len() == 7
            && s.as_bytes()[0].is_ascii_uppercase()
            && s.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    }) {
        rows.push((
            format!("https://bioguide.congress.gov/search/bio/{id}"),
            true,
        ));
    }
    for k in [
        "wikiUrl",
        "politicsSourceUrl",
        "religionSourceUrl",
        "weightSourceUrl",
        "healthSourceUrl",
        "educationSourceUrl",
    ] {
        if let Some(url) = https(&profile[k]) {
            rows.push((url.into(), k == "wikiUrl"));
        }
    }
    for group in [
        "earnings",
        "contributions",
        "properties",
        "trips",
        "matters",
        "phases",
    ] {
        for line in profile[group].as_array().into_iter().flatten() {
            for link in [&line["sourceUrl"], &line["impact"]["evidenceUrl"]] {
                if let Some(url) = https(link) {
                    rows.push((url.into(), false));
                }
            }
            if let Some(axes) = line["axes"].as_object() {
                for axis in axes.values() {
                    if let Some(url) = https(&axis["evidenceUrl"]) {
                        rows.push((url.into(), false));
                    }
                }
            }
        }
    }
    rows
}
fn source(url: &str) -> Result<(String, String, &'static str)> {
    let u = url::Url::parse(url)?;
    let host = u.host_str().unwrap_or_default().trim_start_matches("www.");
    let path = u.path().to_ascii_lowercase();
    let kind = match host {
        "youtube.com" | "youtu.be" | "m.youtube.com" | "music.youtube.com" => "youtube",
        "x.com" | "twitter.com" => "tweet",
        _ if path.ends_with(".pdf") => "pdf",
        _ if host == "podcasts.apple.com"
            || host == "open.spotify.com"
            || [".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav"]
                .iter()
                .any(|ext| path.ends_with(ext)) =>
        {
            "podcast"
        }
        _ => "web",
    };
    let key = format!(
        "{}{}{}",
        host,
        u.path().trim_end_matches('/'),
        &u[url::Position::AfterPath..url::Position::AfterQuery]
    );
    Ok((key, host.into(), kind))
}

pub(crate) async fn build(tx: &Transaction<'_>, id: i32) -> Result<Value> {
    let mut p: Value = tx
        .query_one(include_str!("person_profile.sql"), &[&id])
        .await?
        .get(0);
    let old = tx
        .query(
            r#"SELECT "sourceId","utcAddedDateTime" FROM "PersonSource" WHERE "personId"=$1"#,
            &[&id],
        )
        .await?
        .into_iter()
        .map(|r| (r.get::<_, i32>(0), r.get::<_, chrono::DateTime<Utc>>(1)))
        .collect::<BTreeMap<_, _>>();
    tx.execute(r#"DELETE FROM "PersonSource" WHERE "personId"=$1"#, &[&id])
        .await?;
    let mut ids = BTreeMap::new();
    let mut refs = json!({});
    let mut basics = BTreeSet::new();
    let mut sources = vec![];
    let now = Utc::now();
    for (url, basic) in references(&p) {
        let (key, host, kind) = source(&url)?;
        let n = if let Some(n) = ids.get(&key) {
            *n
        } else {
            let n = i16::try_from(sources.len() + 1)?;
            let mut title = None;
            let mut recorded = now;
            if key.len() <= 2000 {
                let record=tx.query_one(r#"INSERT INTO "Source" ("urlKey",url,kind) VALUES($1,$2,$3)
                  ON CONFLICT ("urlKey") DO UPDATE SET "urlKey"=excluded."urlKey" RETURNING id,title"#,&[&key,&url,&kind]).await?;
                let sid: i32 = record.get(0);
                title = record.get::<_, Option<String>>(1);
                recorded = old.get(&sid).copied().unwrap_or(now);
                tx.execute(r#"INSERT INTO "PersonSource" ("personId","sourceId",ref,"utcAddedDateTime") VALUES($1,$2,$3,$4)"#,&[&id,&sid,&n,&recorded]).await?;
            }
            ids.insert(key, n);
            sources.push(json!({"ref":n,"url":url,"host":host,"title":title,"recorded":recorded.date_naive()}));
            n
        };
        if basic {
            basics.insert(n);
        }
        refs[&url] = json!(n);
    }
    p["references"] = Value::Array(sources);
    p["refs"] = refs;
    p["basics"] = json!(basics);
    p["builtAt"] = json!(now);
    p["wikiVersion"] = json!(1);
    Ok(p)
}

fn page(p: &Value) -> String {
    let mut body = String::new();
    let source = |v: &Value| {
        v.as_str()
            .and_then(|s| p["refs"][s].as_i64())
            .map(|n| format!("[^s{n}]"))
            .unwrap_or_default()
    };
    let basic = p["basics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| format!("[^s{v}]"))
        .collect::<String>();
    let title = p["name"].as_str().unwrap_or("");
    let slug = p["slug"].as_str().unwrap_or("");
    let refs=p["references"].as_array().into_iter().flatten().map(|s|json!({"id":format!("s{}",s["ref"]),"resource":s["url"],"title":s["title"].as_str().or(s["host"].as_str())})).collect::<Vec<_>>();
    body.push_str(&format!("---\ntype: Person\ntitle: {}\nresource: {}\ntags: {}\nsources: {}\ngenerated: {}\n---\n\n# {title}\n\n",p["name"],json!(format!("https://www.chronopin.com/person/{slug}")),json!(["person",p["role"]]),json!(refs),json!({"by":"chronopin-person-wiki/1","at":p["builtAt"]})));
    for (field, label) in [
        ("office", "Office"),
        ("party", "Party"),
        ("birthDate", "Born"),
        ("leftOfficeDate", "Left office"),
        ("deathDate", "Died"),
        ("inOfficeSince", "In office since"),
        ("description", "Description"),
    ] {
        if let Some(text) = p[field].as_str() {
            body.push_str(&format!("- {label}: {text}{basic}\n"));
        }
    }
    for (field, url) in [
        ("politics", "politicsSourceUrl"),
        ("religion", "religionSourceUrl"),
        ("weightKg", "weightSourceUrl"),
        ("health", "healthSourceUrl"),
        ("educationNote", "educationSourceUrl"),
    ] {
        if !p[field].is_null() && https(&p[url]).is_some() {
            body.push_str(&format!(
                "- {field}: {}{}\n",
                p[field]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| p[field].to_string()),
                source(&p[url])
            ));
        }
    }
    for (group, label, keys) in [
        (
            "earnings",
            "Earnings",
            &[
                "year",
                "label",
                "currency",
                "amount",
                "amountLow",
                "amountHigh",
                "note",
            ][..],
        ),
        (
            "contributions",
            "Contributions",
            &["date", "kind", "title", "summary", "role", "reference"][..],
        ),
        (
            "properties",
            "Property",
            &[
                "name",
                "kind",
                "location",
                "acquiredYear",
                "currency",
                "valueLow",
                "valueHigh",
                "note",
            ][..],
        ),
        (
            "trips",
            "Trips",
            &["startDate", "endDate", "destination", "kind", "note"][..],
        ),
        (
            "matters",
            "Matters",
            &[
                "filedDate",
                "resolvedDate",
                "title",
                "authority",
                "status",
                "summary",
            ][..],
        ),
        (
            "phases",
            "Phases",
            &["label", "startYear", "endYear", "summary"][..],
        ),
        (
            "researchNotes",
            "Research notes",
            &["topic", "checkedDate", "coverage", "note"][..],
        ),
    ] {
        if let Some(entries) = p[group].as_array().filter(|a| !a.is_empty()) {
            body.push_str(&format!("\n## {label}\n\n"));
            if group == "researchNotes" {
                body.push_str("These notes describe research coverage. Each factual claim needs a cited source.\n\n");
            }
            for item in entries {
                let fields = keys
                    .iter()
                    .filter_map(|&k| {
                        let v = &item[k];
                        if v.is_null() {
                            None
                        } else {
                            Some(
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string()),
                            )
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                body.push_str(&format!(
                    "- {fields}{}{}\n",
                    source(&item["sourceUrl"]),
                    source(&item["impact"]["evidenceUrl"])
                ));
            }
        }
    }
    if let Some(refs) = p["references"].as_array().filter(|a| !a.is_empty()) {
        body.push_str("\n## Sources\n\n");
        for item in refs {
            body.push_str(&format!(
                "[^s{}]: {}. {}\n",
                item["ref"],
                item["title"]
                    .as_str()
                    .or(item["host"].as_str())
                    .unwrap_or(""),
                item["url"].as_str().unwrap_or("")
            ));
        }
    }
    body
}
pub(crate) async fn rebuild(tx: &Transaction<'_>, id: i32) -> Result<()> {
    let profile = build(tx, id).await?;
    tx.execute(r#"INSERT INTO "PersonWiki" ("personId",profile,page,"wikiVersion","utcBuiltDateTime") VALUES($1,$2,$3,1,now())
    ON CONFLICT ("personId") DO UPDATE SET profile=excluded.profile,page=excluded.page,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&id,&profile,&page(&profile)]).await?;
    Ok(())
}
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
pub(super) fn day(v: &Value) -> Option<NaiveDate> {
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
pub(super) fn earning(v: &Value) -> Option<Value> {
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
pub(super) fn matter(v: &Value) -> Option<Value> {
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
pub(super) fn axes(v: &Value, radar: bool, skip: &[String]) -> Value {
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
pub(super) fn skipped(url: &str, skip: &[String]) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        u.host_str().is_some_and(|host| {
            skip.iter()
                .any(|s| host == s || host.ends_with(&format!(".{s}")))
        })
    })
}
pub(crate) fn child(group: &str, v: &Value) -> Option<Value> {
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
pub(crate) fn base(v: &Value) -> Result<Value> {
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
                | "politician"
                | "business"
                | "entertainment"
                | "sports"
                | "arts"
                | "science"
                | "media"
                | "netizen"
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

pub(crate) async fn save_base(
    target: Option<i32>,
    tx: &Transaction<'_>,
    mut p: Value,
) -> Result<i32> {
    let slug = p["slug"].as_str().unwrap().to_owned();
    let person = if let Some(id) = target {
        Some(
            tx.query_opt(r#"SELECT id FROM "Person" WHERE id=$1 FOR UPDATE"#, &[&id])
                .await?
                .ok_or("Person not found")?,
        )
    } else {
        tx.query_opt(r#"WITH data AS (SELECT * FROM jsonb_populate_record(NULL::"Person",$1))
        SELECT p.id FROM "Person" p,data d WHERE p."bioguideId"=d."bioguideId" OR p."govtrackId"=d."govtrackId"
        OR p."wikidataId"=d."wikidataId" OR p."wikiUrl"=d."wikiUrl" OR (p.slug=d.slug
        AND (p."bioguideId" IS NULL OR d."bioguideId" IS NULL OR p."bioguideId"=d."bioguideId")
        AND (p."govtrackId" IS NULL OR d."govtrackId" IS NULL OR p."govtrackId"=d."govtrackId")
        AND (p."wikidataId" IS NULL OR d."wikidataId" IS NULL OR p."wikidataId"=d."wikidataId")) FOR UPDATE OF p"#,&[&p]).await?
    };
    let keys = p
        .as_object()
        .unwrap()
        .keys()
        .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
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

pub(crate) async fn append(tx: &Transaction<'_>, id: i32, table: &str, row: &Value) -> Result<u64> {
    let cols = row
        .as_object()
        .unwrap()
        .keys()
        .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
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

pub(super) async fn apply(
    target: Option<i32>,
    tx: &Transaction<'_>,
    v: &Value,
    dry: bool,
) -> Result<i32> {
    let p = base(v)?;
    let id = if dry {
        0
    } else {
        save_base(target, tx, p).await?
    };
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
    Ok(id)
}

pub(crate) async fn save(tx: &Transaction<'_>, v: &Value, target: Option<i32>) -> Result<i32> {
    apply(target, tx, v, false).await
}
#[cfg(test)]
mod profile_tests {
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_source_keys() {
        assert_eq!(
            source("https://www.Example.org/path/#fragment").unwrap().0,
            "example.org/path"
        );
        assert_eq!(source("https://example.org/f.pdf?part=1").unwrap().2, "pdf");
    }
}
