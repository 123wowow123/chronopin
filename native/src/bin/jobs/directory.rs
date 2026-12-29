use super::*;
use std::time::Duration;

async fn get(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Supply local inputs when offline".into());
    }
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("Chronopin/1.0 (https://www.chronopin.com)")
        .build()?
        .get(url)
        .query(query)
        .send()
        .await?
        .error_for_status()?;
    let data = response.json::<Value>().await?;
    if data.get("error").is_some() {
        return Err("Provider returned an error".into());
    }
    Ok(data)
}
fn wikipedia(v: &Value) -> Option<String> {
    let mut u = url::Url::parse("https://en.wikipedia.org/wiki/").ok()?;
    u.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push(&v.as_str()?.replace(' ', "_"));
    Some(u.to_string())
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}
fn former(x: &Value, terms: &[Value], last: &Value) -> Result<Value> {
    static STATES: LazyLock<BTreeMap<String, String>> =
        LazyLock::new(|| serde_json::from_str(include_str!("states.json")).unwrap());
    let senate = terms.iter().any(|v| v["type"] == "sen");
    let start = terms
        .iter()
        .find(|v| v["type"] == if senate { "sen" } else { "rep" })
        .ok_or("Missing term")?;
    let state = STATES
        .get(required(last, "state")?)
        .ok_or("Unknown state")?;
    let seat = if senate {
        state.clone()
    } else {
        let d = last["district"].as_i64().unwrap_or(0);
        let ord = district_label(d);
        format!("{state}'s {ord} congressional district")
    };
    let person = &x["name"];
    let name = format!(
        "{} {} {}",
        required(person, "first")?,
        required(person, "last")?,
        person["suffix"].as_str().unwrap_or("")
    );
    let party = match last["party"].as_str() {
        Some("Democrat") => Some("Democratic"),
        other => other,
    };
    let (role, office) = if senate {
        ("senator", "Former United States Senator")
    } else {
        ("representative", "Former United States Representative")
    };
    Ok(
        json!({"name":name.trim(),"role":role,"office":office,"jurisdiction":seat,"party":party,"birthDate":x["bio"]["birthday"],"inOfficeSince":start["start"],"leftOfficeDate":last["end"],"wikidataId":x["id"]["wikidata"],"bioguideId":x["id"]["bioguide"],"wikiUrl":wikipedia(&x["id"]["wikipedia"])}),
    )
}
pub(super) async fn terms(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply", "prod", "dry-run"],
        &["dir", "base", "token-file", "people-file"],
    )?;
    let apply = f.contains_key("apply") && !f.contains_key("dry-run");
    let remote = send::Directory::load(&f, apply).await?;
    let mut pending = Vec::new();
    let directory = f.get("dir");
    let input = |name: &'static str| async move {
        if let Some(dir) = directory {
            return Ok(serde_json::from_reader(fs::File::open(
                Path::new(dir).join(name),
            )?)?);
        }
        get(
            &format!("https://unitedstates.github.io/congress-legislators/{name}"),
            &[],
        )
        .await
    };
    let current = input("legislators-current.json").await?;
    let history = input("legislators-historical.json").await?;
    let sitting = current
        .as_array()
        .ok_or("No current legislators")?
        .iter()
        .map(|x| required(&x["id"], "bioguide"))
        .collect::<Result<BTreeSet<_>>>()?;
    if sitting.is_empty() {
        return Err("Empty current list".into());
    }
    let tx = db.transaction().await?;
    let mut ids = BTreeSet::new();
    let mut old = BTreeMap::new();
    for row in tx.query(r#"SELECT id,name::text,role,"bioguideId","wikidataId","wikiUrl","leftOfficeDate" FROM "Person""#,&[]).await?{
    let id:i32=row.get(0);
        let name:String=row.get(1);
        let date=if let Some(directory)=&remote{
            let Some(live)=directory.people.get(&id) else{continue};
            if live["name"]!=name{return Err(format!("Different remote name for ID {id}").into())}
            shared::day(&live["leftOfficeDate"])
        }else{row.get::<_,Option<NaiveDate>>(6)};
        for col in 3..=5{if let Some(id)=row.get::<_,Option<String>>(col){ids.insert(id);}}
        let role:&str=row.get(2);
        if let (Some(bio),Some(date))=(row.get::<_,Option<String>>(3),date)&&matches!(role,"representative"|"senator"){
            old.insert(bio,(id,name,date,role.to_string(),row.get::<_,Option<String>>(4)));
        }
    }
    let today = Utc::now().date_naive();
    let mut n = 0;
    for x in history.as_array().ok_or("Missing historical legislators")? {
        let bio = required(&x["id"], "bioguide")?;
        let terms = x["terms"].as_array().ok_or("Missing terms")?;
        let Some(last) = terms.last() else { continue };
        let Some(end) = shared::day(&last["end"]) else {
            continue;
        };
        if end > today || sitting.contains(bio) {
            continue;
        }
        if let Some((id, name, prev, role, wikidata)) = old.get(bio) {
            if (end - *prev).num_days() <= 30 {
                continue;
            }
            println!("{name}: {prev} -> {end}");
            if remote.is_some() {
                pending.push(json!({"name":name,"role":role,"bioguideId":bio,"wikidataId":wikidata,"leftOfficeDate":end}));
            } else if apply {
                if tx.execute(r#"UPDATE "Person" SET "leftOfficeDate"=$2,"utcUpdatedDateTime"=now() WHERE id=$1 AND "leftOfficeDate"=$3"#,&[&id,&end,prev]).await?!=1{return Err("Legislator changed, retry".into())}
                rebuild(&tx, *id).await?;
            }
        } else {
            if end < NaiveDate::from_ymd_opt(2015, 1, 1).unwrap()
                || ids.contains(bio)
                || x["id"]["wikidata"]
                    .as_str()
                    .is_some_and(|s| ids.contains(s))
                || wikipedia(&x["id"]["wikipedia"]).is_some_and(|s| ids.contains(&s))
            {
                continue;
            }
            let record = former(x, terms, last)?;
            println!("{}: former {}", record["name"], record["role"]);
            if let Some(directory) = &remote {
                if directory
                    .people
                    .values()
                    .any(|p| p["name"] == record["name"])
                {
                    return Err(format!("Review unmatched local ID for {}", record["name"]).into());
                }
                pending.push(record);
            } else if apply {
                shared::save(&tx, &record, None)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            ids.insert(bio.to_owned());
        }
        n += 1;
    }
    tx.commit().await?;
    if let Some(admin) = remote.and_then(|d| d.admin).filter(|_| apply) {
        for person in &pending {
            admin.call("POST", "/api/people", Some(person)).await?;
        }
    }
    println!("{n} changes");
    Ok(())
}
const API: &str = "https://www.wikidata.org/w/api.php?format=json";
fn hit(v: &Value) -> Option<&Value> {
    static KIND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)youtube|streamer|influencer|content creator|tiktok|podcast|vlogger|internet personality|twitch|online|blogger|media personality|social media").unwrap()
    });
    v["search"]
        .as_array()?
        .iter()
        .find(|v| v["description"].as_str().is_some_and(|s| KIND.is_match(s)))
}
fn creator(h: &Value, e: &Value) -> Result<Value> {
    static BORN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(born \d{4}\)$").unwrap());
    let label = e["labels"]["en"]["value"]
        .as_str()
        .or_else(|| h["label"].as_str())
        .ok_or("Missing label")?;
    let claim = |p: &str| &e["claims"][p][0]["mainsnak"]["datavalue"]["value"];
    let birth = claim("P569")["time"]
        .as_str()
        .and_then(|s| s.strip_prefix('+'))
        .and_then(|s| s.get(..10))
        .and_then(|s| s.parse::<NaiveDate>().ok());
    let photo = claim("P18").as_str();
    let url = photo.map(|file| {
        format!(
            "https://commons.wikimedia.org/wiki/Special:FilePath/{}?width=480",
            percent_encoding::utf8_percent_encode(file, percent_encoding::NON_ALPHANUMERIC)
        )
    });
    let office = BORN.replace(required(h, "description")?, "");
    let mut chars = office.chars();
    let office = format!(
        "{}{}",
        chars.next().unwrap_or_default().to_uppercase(),
        chars.as_str()
    );
    Ok(
        json!({"name":label,"role":"netizen","office":office,"jurisdiction":"Online","birthDate":birth,"wikidataId":h["id"],"wikiUrl":wikipedia(&e["sitelinks"]["enwiki"]["title"]),"websiteUrl":claim("P856"),"photoUrl":url,"photoCredit":photo.map(|v|format!("Wikimedia Commons, File:{v}"))}),
    )
}
pub(super) async fn creators(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["save"], &["file"])?;
    let captured = f
        .get("file")
        .map(|s| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(s)?)?) })
        .transpose()?;
    let mut count = 0;
    for name in serde_json::from_str::<Vec<String>>(include_str!("creators.json"))? {
        let data = if let Some(v) = &captured {
            v[&name].clone()
        } else {
            tokio::time::sleep(Duration::from_millis(400)).await;
            get(
                API,
                &[
                    ("action", "wbsearchentities"),
                    ("search", &name),
                    ("language", "en"),
                    ("limit", "8"),
                ],
            )
            .await?
        };
        let Some(h) = hit(&data) else { continue };
        let id = required(h, "id")?;
        let entities = if captured.is_some() {
            data.clone()
        } else {
            get(
                API,
                &[
                    ("action", "wbgetentities"),
                    ("ids", id),
                    ("props", "claims|sitelinks|labels"),
                    ("sitefilter", "enwiki"),
                ],
            )
            .await?
        };
        let record = creator(h, &entities["entities"][id])?;
        if record["wikiUrl"].is_null() {
            continue;
        }
        println!("{name} -> {} ({id})", record["name"]);
        if f.contains_key("save") {
            let tx = db.transaction().await?;
            shared::save(&tx, &record, None)
                .await
                .map_err(|e| e.to_string())?;
            tx.commit().await?;
        }
        count += 1;
    }
    println!("{count} creators matched");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seat() {
        let term = json!({"type":"rep","state":"TX","district":11,"party":"Democrat"});
        let data = former(
            &json!({"name":{"first":"Demo","last":"Seat"}}),
            std::slice::from_ref(&term),
            &term,
        )
        .unwrap();
        assert_eq!(data["jurisdiction"], "Texas's 11th congressional district");
        assert_eq!(data["party"], "Democratic");
    }
    #[test]
    fn creator_claims() {
        let v = json!({"search":[{"description":"footballer"},{"description":"Canadian YouTuber (born 2000)","label":"Demo"}]});
        let p=creator(hit(&v).unwrap(),&json!({"claims":{"P569":[{"mainsnak":{"datavalue":{"value":{"time":"+2000-00-00T00:00:00Z"}}}}]}})).unwrap();
        assert_eq!(p["office"], "Canadian YouTuber");
        assert!(p["birthDate"].is_null());
    }
}

fn current(role: &Value) -> Result<Option<Value>> {
    static STATES: LazyLock<BTreeMap<String, String>> =
        LazyLock::new(|| serde_json::from_str(include_str!("states.json")).unwrap());
    let p = &role["person"];
    let Some(bio) = p["bioguideid"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let Some(kind @ ("senator" | "representative")) = role["role_type"].as_str() else {
        return Ok(None);
    };
    let code = required(role, "state")?;
    let state = STATES.get(code).ok_or("Unknown jurisdiction")?;
    let d = role["district"].as_i64().unwrap_or(0);
    let office = match (kind, code) {
        ("senator", _) => format!("United States Senator from {state}"),
        (_, "PR") => format!("Resident Commissioner from {state}"),
        (_, "DC" | "VI" | "AS" | "GU" | "MP") => {
            format!("Delegate to the United States House of Representatives from {state}")
        }
        _ => format!(
            "United States Representative from {state}'s {} congressional district",
            district_label(d)
        ),
    };
    let first = required(p, "nickname").or_else(|_| required(p, "firstname"))?;
    let name = format!(
        "{first} {} {}",
        required(p, "lastname")?,
        p["namemod"].as_str().unwrap_or_default()
    );
    let id = p["link"].as_str().and_then(|s| {
        s.trim_end_matches('/')
            .rsplit('/')
            .next()?
            .parse::<i32>()
            .ok()
    });
    Ok(Some(
        json!({"name":name.trim(),"role":kind,"office":office,"jurisdiction":state,"party":role["party"],"birthDate":p["birthday"],"bioguideId":bio,"govtrackId":id,"websiteUrl":role["website"]}),
    ))
}

#[path = "person_history.rs"]
mod history;
pub(super) async fn import(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &[
            "congress",
            "former",
            "dry-run",
            "salary",
            "salary-current",
            "salary-former",
            "tenure",
            "laws",
            "education",
            "education-wiki",
            "enrich",
        ],
        &["file", "dir", "limit"],
    )?;
    if history::MODES
        .iter()
        .any(|&k| k != "congress" && k != "former" && f.contains_key(k))
        || (f.contains_key("former") && f.contains_key("file"))
    {
        return history::run(db, &f).await;
    }
    if f.contains_key("former") {
        if f.keys()
            .any(|k| !matches!(k.as_str(), "former" | "dir" | "dry-run"))
        {
            return Err("Use --former [--dir PATH] [--dry-run]".into());
        }
        let mut a = vec![];
        if let Some(dir) = f.get("dir") {
            a.extend(["--dir".to_string(), dir.clone()])
        }
        if !f.contains_key("dry-run") {
            a.push("--apply".into())
        }
        return terms(db, &a).await;
    }
    if !f.contains_key("congress") || f.contains_key("dir") {
        return Err("Choose --congress [--file JSON] or --former [--dir DIR]".into());
    }
    let input = if let Some(file) = f.get("file") {
        serde_json::from_reader(fs::File::open(file)?)?
    } else {
        get(
            "https://www.govtrack.us/api/v2/role?current=true&limit=700&format=json",
            &[],
        )
        .await?
    };
    let limit = f
        .get("limit")
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    let tx = db.transaction().await?;
    let mut count = 0;
    for r in input["objects"]
        .as_array()
        .ok_or("Expected GovTrack objects")?
        .iter()
        .take(limit)
    {
        if let Some(person) = current(r)? {
            if f.contains_key("dry-run") {
                println!("{person}")
            } else {
                shared::save(&tx, &person, None)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            count += 1;
        }
    }
    tx.commit().await?;
    println!("{count} congressional profiles processed");
    Ok(())
}

#[test]
fn current_member() {
    let p=current(&json!({"role_type":"representative","state":"TX","district":13,"person":{"nickname":"Bob","lastname":"Test","bioguideid":"BBBB01","link":"https://govtrack.us/a/102/"}})).unwrap().unwrap();
    assert_eq!(p["govtrackId"], 102);
    assert_eq!(p["name"], "Bob Test");
    assert!(p["office"].as_str().unwrap().contains("13th"));
    assert!(
        current(&json!({"role_type":"president"}))
            .unwrap()
            .is_none()
    );
}

fn district_label(d: i64) -> String {
    if d <= 0 {
        "at-large".to_owned()
    } else {
        let suffix = match (d % 100, d % 10) {
            (11..=13, _) => "th",
            (_, 1) => "st",
            (_, 2) => "nd",
            (_, 3) => "rd",
            _ => "th",
        };
        format!("{d}{suffix}")
    }
}
