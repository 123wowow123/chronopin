use super::*;
use regex::Regex;
use std::sync::LazyLock;
fn seat<'a>(office: &'a str, senator: bool, state: &'a str) -> Option<(&'a str, Option<u8>)> {
    static HOUSE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:United States|U\.S\.) Representative (?:from|for) ([A-Za-z .]+?)'s (?:(\d+)(?:st|nd|rd|th)(?: congressional)? district|at-large)").unwrap()
    });
    let office = office.trim();
    if let Some(m) = HOUSE.captures(office) {
        let code = match m.get(2) {
            Some(x) => x.as_str().parse::<u8>().ok()?,
            None => 0,
        };
        return Some((m.get(1)?.as_str(), Some(code)));
    }
    if let Some(s) = office.strip_prefix("United States Senator from ") {
        return Some((s.split(" (").next()?, None));
    }
    (senator && !state.is_empty() && !office.to_lowercase().starts_with("former"))
        .then_some((state, None))
}
fn geometry(g: &Value) -> bool {
    fn ring(r: &Value) -> bool {
        let Some(points) = r.as_array() else {
            return false;
        };
        points.len() >= 4
            && points.first() == points.last()
            && points.iter().all(|p| {
                p.is_array()
                    && p[0].as_f64().is_some_and(|x| x.abs() <= 180.)
                    && p[1].as_f64().is_some_and(|y| y.abs() <= 90.)
            })
    }
    fn polygon(p: &Value) -> bool {
        p.as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(ring))
    }
    let points = &g["coordinates"];
    match get(g, "type") {
        "Polygon" => polygon(points),
        "MultiPolygon" => points
            .as_array()
            .is_some_and(|a| !a.is_empty() && a.iter().all(polygon)),
        _ => false,
    }
}
fn features(path: &Path, key: &str) -> Result<BTreeMap<String, Value>> {
    let data = read(path)?;
    if data["exceededTransferLimit"] == true || !data["error"].is_null() {
        return Err("Incomplete TIGERweb response".into());
    }
    let mut result = BTreeMap::new();
    for item in data["features"]
        .as_array()
        .ok_or("Expected GeoJSON features")?
    {
        let k = get(&item["properties"], key);
        if k.is_empty()
            || !geometry(&item["geometry"])
            || result.insert(k.into(), item.clone()).is_some()
        {
            return Err(format!("Invalid or duplicate boundary {k}").into());
        }
    }
    Ok(result)
}
pub(super) async fn run(db: &mut Client, f: &Flags) -> Result<Value> {
    let dir = Path::new(
        f.get("dir")
            .ok_or("Provide --dir with states.geojson and districts.geojson")?,
    );
    let states = features(&dir.join("states.geojson"), "NAME")?;
    let districts = features(&dir.join("districts.geojson"), "GEOID")?;
    let date = f
        .get("date")
        .map(|s| s.parse::<chrono::NaiveDate>())
        .transpose()?
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let (congress, period) = if date >= chrono::NaiveDate::from_ymd_opt(2027, 1, 3).unwrap() {
        ("120th", "2027-2029")
    } else {
        ("119th", "2025-2027")
    };
    let tx = db.transaction().await?;
    let mut mapped = vec![];
    let mut skipped = vec![];
    for p in tx.query(r#"SELECT id,slug,coalesce(office,''),role='senator',coalesce(jurisdiction,'') FROM "Person" WHERE "leftOfficeDate" IS NULL AND role IN ('representative','senator') ORDER BY id FOR SHARE"#,&[]).await?{
 let slug:&str=p.get(1);
 let Some((state,d))=seat(p.get(2),p.get(3),p.get(4))else{skipped.push(slug.to_owned());continue};
 let Some(boundary)=states.get(state)else{skipped.push(slug.to_owned());continue};
 let (properties,g,vintage,link)=if let Some(code)=d{
 let fips=get(&boundary["properties"],"STATE");
 if fips.len()!=2||!fips.bytes().all(|b|b.is_ascii_digit()){return Err("Invalid state FIPS".into())}
 let geoid=format!("{fips}{code:02}");
 let Some(found)=districts.get(&geoid)else{skipped.push(slug.to_owned());continue};
 let label=if code==0{format!("{state} at-large")}else{format!("{state} {code}")};
 (json!({"name":label,"geoid":geoid}),&found["geometry"],format!("{congress} Congress ({period})"),format!("https://www.census.gov/programs-surveys/decennial-census/about/rdo/congressional-districts.{congress}_Congress.html"))
 }else{
 (json!({"name":state}),&boundary["geometry"],"Census TIGERweb states, current".into(),"https://tigerweb.geo.census.gov/arcgis/rest/services/TIGERweb/State_County/MapServer/0".into())
 };
 let row=json!({"label":properties["name"],"vintage":vintage,"source":"U.S. Census Bureau TIGERweb","sourceUrl":link,"geojson":{"type":"FeatureCollection","features":[{"type":"Feature","properties":properties,"geometry":g}]}});
 if f.contains_key("apply"){
 tx.execute(r#"INSERT INTO "PersonDistrict"("personId",label,geojson,vintage,source,"sourceUrl")
 SELECT $1::int,label,geojson,vintage,source,"sourceUrl" FROM jsonb_populate_record(NULL::"PersonDistrict",$2)
 ON CONFLICT("personId") DO UPDATE SET label=excluded.label,geojson=excluded.geojson,vintage=excluded.vintage,source=excluded.source,"sourceUrl"=excluded."sourceUrl","checkedAt"=now()"#,&[&p.get::<_,i32>(0),&row]).await?;
 }
 mapped.push(json!({"slug":slug,"row":row}));
 }
    tx.commit().await?;
    Ok(json!({"mapped":mapped,"skipped":skipped}))
}
#[test]
fn seats() {
    assert_eq!(
        seat(
            "United States Representative from Florida's 28th congressional district (Chair)",
            false,
            ""
        ),
        Some(("Florida", Some(28)))
    );
    assert_eq!(
        seat("U.S. Representative for Wyoming's at-large", false, ""),
        Some(("Wyoming", Some(0)))
    );
    assert_eq!(seat("Senate Leader", true, "Maine"), Some(("Maine", None)));
    assert!(seat("Former United States Senator", true, "Maine").is_none());
    let mut g = json!({"type":"Polygon","coordinates":[[[0,0],[0,1],[1,0],[0,0]]]});
    assert!(geometry(&g));
    g["coordinates"][0][2][1] = json!(91);
    assert!(!geometry(&g));
}
