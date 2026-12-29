use super::*;
use std::{collections::BTreeSet, time::Duration};
#[allow(dead_code)]
#[path = "../../../pages/activity.rs"]
mod activity;
pub(super) async fn sync(db: &mut Client, root: &Path, f: &Flags) -> Result<()> {
    let file = f
        .get("file")
        .ok_or("Pass --file mapping city/slug to previous URLs")?;
    let previous: BTreeMap<String, String> = serde_json::from_reader(fs::File::open(file)?)?;
    let data = read(root.join("src/server/data/activities.json"))?;
    let mut by_key = BTreeMap::new();
    let mut counts = BTreeMap::new();
    for item in rows(&data)? {
        let key = format!("{}/{}", string(item, "citySlug")?, string(item, "slug")?);
        if by_key.insert(key, item).is_some() {
            return Err("Duplicate activity key".into());
        }
        *counts.entry(string(item, "sourceUrl")?).or_insert(0usize) += 1;
    }
    let remove = f
        .get("remove")
        .map(|s| s.split(',').map(str::trim).collect::<BTreeSet<_>>())
        .unwrap_or_default();
    let tx = db.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock(731907)", &[])
        .await?;
    let mut seen = BTreeSet::new();
    let mut changes = vec![];
    for key in previous.keys().map(String::as_str).chain(
        remove
            .iter()
            .copied()
            .filter(|k| !previous.contains_key(*k) && !previous.values().any(|url| url == k)),
    ) {
        let old = previous.get(key).map_or(key, String::as_str);
        if !values::http(old) || !seen.insert(old) {
            return Err("Expected unique previous URLs".into());
        }
        let remove = remove.contains(key) || remove.contains(old);

        let row=tx.query_opt(r#"SELECT p.id FROM "Pin" p WHERE p."sourceUrl"=$1 AND p."utcDeletedDateTime" IS NULL AND EXISTS (SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND t.name='Activities'::citext) FOR UPDATE"#,&[&old]).await?;
        let Some(pin) = row else { continue };
        let id = pin.get::<_, i32>(0);
        if remove {
            changes.push(json!({"pinId":id,"removed":true}));
            if f.contains_key("apply") {
                tx.execute(
                    r#"UPDATE "Pin" SET "utcDeletedDateTime"=now() WHERE id=$1"#,
                    &[&id],
                )
                .await?;
            }
            continue;
        }
        let v = *by_key
            .get(key)
            .ok_or_else(|| format!("Unknown activity key {key}"))?;
        activity::validate(v).map_err(|e| e.to_string())?;
        let url = activity::identity(v, counts[string(v, "sourceUrl")?]);
        if tx.query_opt(r#"SELECT id FROM "Pin" WHERE "sourceUrl"=$1 AND id<>$2 AND "utcDeletedDateTime" IS NULL LIMIT 1"#,&[&url,&id]).await?.is_some(){return Err(format!("Conflicting source URL for {key}").into())}
        let (city, zone) = &activity::CITIES[string(v, "citySlug")?];
        let (start, end) = activity::window(
            v,
            chrono::Utc::now()
                .with_timezone(&zone.parse::<chrono_tz::Tz>()?)
                .date_naive(),
        )
        .map_err(|e| e.to_string())?;
        let end = (end > start).then_some(end);
        changes.push(json!({"pinId":id,"key":key,"sourceUrl":url,"start":start.to_string(),"end":end.map(|d|d.to_string())}));
        if f.contains_key("apply") {
            tx.execute(r#"UPDATE "Pin" SET description=$1,"sourceUrl"=$2,"longFormSummary"=$3,address=$4,location=ST_SetSRID(ST_MakePoint($6::float8,$5::float8),4326)::geography,"dateConfidence"=$7,"dateConfidenceReasoning"=$8,"utcStartDateTime"=$9::date,"utcEndDateTime"=$10::date WHERE id=$11"#,&[&string(v,"description")?,&url,&activity::summary(v,city),&v["address"].as_str(),&v["latitude"].as_f64(),&v["longitude"].as_f64(),&v["dateConfidence"].as_str(),&v["dateReasoning"].as_str(),&start,&end,&id]).await?;
        }
    }
    let report = Value::Array(changes);
    if let Some(out) = f.get("out") {
        save(out, &report)?
    } else {
        println!("{report}")
    }
    if f.contains_key("apply") {
        tx.commit().await?
    } else {
        tx.rollback().await?
    }
    Ok(())
}
fn queries(address: &str, suffix: &str) -> Vec<String> {
    let parts = address
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>();
    let floor = regex::Regex::new(r"(?i)^(B?\d+F|north|south|east|west)\b").unwrap();
    let street = parts
        .iter()
        .copied()
        .filter(|p| !floor.is_match(p))
        .collect::<Vec<_>>();
    let mut out = vec![];
    for q in [
        address.to_owned(),
        street.join(", "),
        parts[parts.len().saturating_sub(2)..].join(", "),
    ] {
        if q.is_empty() {
            continue;
        }
        let q = if suffix.is_empty() {
            q
        } else {
            format!("{q}, {suffix}")
        };
        if !out.contains(&q) {
            out.push(q)
        }
    }
    out
}
fn city_matches(address: &str, cities: &BTreeSet<String>) -> bool {
    let mut parts = address
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .rev();
    let Some(last) = parts.next() else {
        return false;
    };
    if cities.contains("all") {
        return address.contains(',') && address.chars().any(char::is_alphabetic);
    }
    cities.contains(&last.to_lowercase())
        || parts.take(3).any(|p| cities.contains(&p.to_lowercase()))
}
fn point(v: &Value) -> Option<(f64, f64)> {
    let number = |k: &str| v[k].as_f64().or_else(|| v[k].as_str()?.parse::<f64>().ok());
    let (lat, lon) = (number("lat")?, number("lon")?);
    (lat.abs() <= 90. && lon.abs() <= 180.).then_some((lat, lon))
}
pub(super) async fn geocode(db: &mut Client, f: &Flags) -> Result<()> {
    let cities = f
        .get("cities")
        .map_or("Nagoya,Fukuoka,Sapporo", String::as_str)
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .collect::<BTreeSet<_>>();
    let suffix = f.get("suffix").map_or("Japan", String::as_str);
    let country = f.get("country").map_or("jp", String::as_str);
    let snapshot = f.get("snapshot").map(read).transpose()?;
    if snapshot.is_none() && env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline geocoding requires --snapshot FILE".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("chronopin (pin location backfill; contact via chronopin.app)")
        .build()?;
    let mut by_address = BTreeMap::new();
    for row in db.query(r#"SELECT id,address FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND location IS NULL AND address IS NOT NULL AND address<>''"#,&[]).await?{
 let address=row.get::<_,String>(1);if city_matches(&address,&cities){by_address.entry(address).or_insert_with(Vec::new).push(row.get::<_,i32>(0));}
 }
    let mut found = BTreeMap::new();
    let mut missed = vec![];
    let mut cache = BTreeMap::new();
    for address in by_address.keys() {
        if let Some(hit) = snapshot.as_ref().and_then(|v| v["found"].get(address)) {
            point(hit).ok_or("Invalid saved address coordinates")?;
            found.insert(address, hit.clone());
            continue;
        }
        for q in queries(address, suffix) {
            let hit = if let Some(cached) = cache.get(&q) {
                *cached
            } else {
                let hit = if let Some(ref v) = snapshot {
                    point(&v[&q]).or_else(|| point(&v[&q][0]))
                } else {
                    if !cache.is_empty() {
                        tokio::time::sleep(Duration::from_millis(1100)).await;
                    }
                    let mut request = client
                        .get("https://nominatim.openstreetmap.org/search")
                        .query(&[("q", q.as_str()), ("format", "jsonv2"), ("limit", "1")]);
                    if country != "all" {
                        request = request.query(&[("countrycodes", country)])
                    }
                    let response: Value = request.send().await?.error_for_status()?.json().await?;
                    point(&response[0])
                };
                cache.insert(q.clone(), hit);
                hit
            };
            if let Some((lat, lon)) = hit {
                found.insert(address, json!({"lat":lat,"lon":lon,"query":q}));
                break;
            }
        }
        if !found.contains_key(address) {
            missed.push(address)
        }
    }
    let report = json!({"found":found,"missed":missed});
    if let Some(out) = f.get("out") {
        save(out, &report)?
    } else {
        println!("{report}")
    }
    if f.contains_key("apply") {
        let tx = db.transaction().await?;
        for (address, v) in found {
            let (lat, lon) = point(&v).ok_or("Invalid coordinates")?;
            tx.execute(r#"UPDATE "Pin" SET location=ST_SetSRID(ST_MakePoint($2::float8,$3::float8),4326)::geography WHERE address=$1 AND id=ANY($4::int[]) AND location IS NULL AND "utcDeletedDateTime" IS NULL"#,&[&address,&lon,&lat,&by_address[address]]).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
#[test]
fn geocoder_queries() {
    let cities = BTreeSet::from(["sapporo".to_owned()]);
    assert!(city_matches("6F, Minami, Chuo-ku, Sapporo, Japan", &cities));
    assert!(!city_matches("Japan", &BTreeSet::from(["all".into()])));
    assert_eq!(
        queries("6F, Minami, Chuo-ku, Sapporo", "Japan"),
        vec![
            "6F, Minami, Chuo-ku, Sapporo, Japan",
            "Minami, Chuo-ku, Sapporo, Japan",
            "Chuo-ku, Sapporo, Japan"
        ]
    );
    assert_eq!(
        point(&json!({"lat":"43.05","lon":"141.3"})),
        Some((43.05, 141.3))
    );
    assert!(point(&json!({"lat":"91","lon":-170})).is_none());
}
