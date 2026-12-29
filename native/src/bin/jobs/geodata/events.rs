use super::super::calendar::{Sources, discovery::Publisher};
use super::*;
use chrono::{DateTime, Duration, NaiveDate, Utc};
#[allow(dead_code)]
#[path = "../../../api/shapes.rs"]
mod shapes;
const VOLCANOES: &str = include_str!("volcanoes.json");
fn instant(raw: &str) -> Result<DateTime<Utc>> {
    if let Ok(day) = raw.parse::<NaiveDate>() {
        return Ok(day.and_hms_opt(0, 0, 0).unwrap().and_utc());
    }
    let raw = raw.replace(' ', "T");
    Ok(DateTime::parse_from_rfc3339(&raw)
        .or_else(|_| DateTime::parse_from_rfc3339(&format!("{raw}Z")))?
        .to_utc())
}
fn point(v: &Value) -> Result<Point> {
    let p: Point = serde_json::from_value(v.clone())?;
    if p[0].abs() > 180. || p[1].abs() > 90. {
        return Err("Invalid event coordinates".into());
    }
    Ok(p)
}
fn snapshot(day: NaiveDate, [lon, lat]: Point) -> Value {
    let bbox = format!(
        "{:.2},{:.2},{:.2},{:.2}",
        (lat - 10.).max(-90.),
        lon - 10.,
        (lat + 10.).min(90.),
        lon + 10.
    );
    json!({"type":1,"originalUrl":format!("https://wvs.earthdata.nasa.gov/api/v1/snapshot?REQUEST=GetSnapshot&LAYERS=VIIRS_SNPP_CorrectedReflectance_TrueColor&CRS=EPSG:4326&TIME={day}&BBOX={bbox}&FORMAT=image/jpeg&WIDTH=1024&HEIGHT=1024")})
}
fn storm(v: &Value, min: f64, imagery: bool) -> Result<Option<Value>> {
    let title = required(v, "title")?;
    if !imagery
        && !["cyclone", "hurricane", "typhoon", "storm"]
            .iter()
            .any(|s| title.to_lowercase().contains(s))
    {
        return Ok(None);
    }
    let Some(geometry) = v["geometry"].as_array().filter(|g| g.len() >= 3) else {
        return Ok(None);
    };
    let mut track = vec![];
    for g in geometry {
        track.push((
            instant(required(g, "date")?)?,
            point(&g["coordinates"])?,
            g["magnitudeValue"].as_f64().unwrap_or(0.),
        ));
    }
    track.sort_by_key(|p| p.0);
    let first = track[0];
    let last = track[track.len() - 1];
    let peak = track
        .iter()
        .copied()
        .reduce(|a, b| if a.2 >= b.2 { a } else { b })
        .unwrap();
    let kts = peak.2;
    if kts < min {
        return Ok(None);
    }
    let source = required(v, "link")?;
    https(source)?;
    if imagery {
        let mut seen = BTreeSet::new();
        let media = [first, peak, last]
            .into_iter()
            .filter(|p| seen.insert(p.0.date_naive()))
            .map(|p| snapshot(p.0.date_naive(), p.1))
            .collect::<Vec<_>>();
        return Ok(Some(json!({"sourceUrl":source,"media":media})));
    }
    let closed = v["closed"].as_str().map(instant).transpose()?;
    let ending = closed
        .map(|t| format!("The storm ended on {}.", t.date_naive()))
        .unwrap_or_else(|| "The last report listed the storm as active.".to_owned());
    let agencies = v["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| match text(s, "id") {
            "NOAA_NHC" => Some("National Hurricane Center"),
            "JTWC" => Some("Joint Typhoon Warning Center"),
            "EO" => Some("NASA Earth Observatory"),
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut description = format!(
        "NASA EONET recorded {} positions for {title} from {} to {}. Maximum sustained winds reached {kts} knots ({:.0} mph, {:.0} km/h) on {}. {ending}",
        track.len(),
        first.0.date_naive(),
        last.0.date_naive(),
        kts * 1.15078,
        kts * 1.852,
        peak.0.date_naive()
    );
    if !agencies.is_empty() {
        description.push_str(&format!(
            " Reporting agencies include {}.",
            agencies.join(" and ")
        ))
    }
    let path = track
        .iter()
        .map(|(_, p, _)| [p[1], p[0]])
        .collect::<Vec<_>>();
    let [lon, lat] = first.1;
    Ok(Some(
        json!({"title":format!("{title} peaks at {kts} knots"),"description":description,"sourceUrl":source,
 "address":format!("{lat:.1}, {lon:.1}"),"latitude":lat,"longitude":lon,"allDay":false,"utcStartDateTime":first.0.to_rfc3339(),"utcEndDateTime":closed.map(|t|t.to_rfc3339()),
 "dateConfidence":"confirmed","dateConfidenceReasoning":"The start is the first dated observation in the warning agencies' track. Active tracks and end dates may change.","categories":["Disaster"],"media":[],
 "flightPath":{"label":format!("{title} track"),"sourceUrl":source,"estimated":false,"points":path}}),
    ))
}
fn latest(feed: &Value) -> Result<Vec<&Value>> {
    let mut alerts = BTreeMap::new();
    for f in feed["features"]
        .as_array()
        .ok_or("Expected GDACS features")?
    {
        let p = &f["properties"];
        if !matches!(
            text(p, "alertlevel").to_lowercase().as_str(),
            "orange" | "red"
        ) {
            continue;
        }
        let key = p["eventid"].as_u64().ok_or("Missing flood id")?;
        let n = p["episodeid"].as_u64().ok_or("Missing episode")?;
        let item = alerts.entry(key).or_insert((n, f));
        if item.0 < n {
            *item = (n, f)
        }
    }
    Ok(alerts.into_values().map(|(_, f)| f).collect())
}
fn flood(f: &Value, now: DateTime<Utc>) -> Result<Value> {
    let [lon, lat] = point(&f["geometry"]["coordinates"])?;
    let p = &f["properties"];
    let from = instant(required(p, "fromdate")?)?;
    let to = instant(required(p, "todate")?)?;
    if from > to {
        return Err("Invalid flood dates".into());
    }
    let mut country = required(p, "country")?.to_string();
    if country.contains(',') {
        let countries = p["affectedcountries"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["countryname"].as_str())
            .collect::<Vec<_>>();
        if !countries.is_empty() {
            country = countries.join(", ")
        }
    }
    let level = required(p, "alertlevel")?.to_lowercase();
    let source = format!(
        "https://www.gdacs.org/report.aspx?eventid={}&eventtype=FL",
        p["eventid"]
    );
    let end = (to <= now - Duration::days(2)).then(|| to.to_rfc3339());
    let description = format!(
        "The Global Disaster Alert and Coordination System rated flooding in {country} at its {level} level. It tracked this event from {} through {}. The affected area uses {} observations or forecasts. The mapped extent does not measure casualties or damage.",
        from.date_naive(),
        to.date_naive(),
        text(p, "source")
    );
    Ok(
        json!({"title":format!("Flooding in {country} reaches a GDACS {level} alert in {}",from.format("%B %Y")),"description":description,"sourceUrl":source,"address":country,"latitude":lat,"longitude":lon,"allDay":false,
 "utcStartDateTime":from.to_rfc3339(),"utcEndDateTime":end,"dateConfidence":"confirmed","dateConfidenceReasoning":"GDACS reports the start and last update times. The end time may change during active flooding.","categories":["Disaster"],"media":[]}),
    )
}
fn extent(data: &Value, body: &Value, event: &Value) -> Result<Option<Value>> {
    let Some(area) = data["features"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["properties"]["Class"] == "Poly_Affected")
    else {
        return Ok(None);
    };
    let g = &area["geometry"];
    boundary::validate(g)?;
    let url = required(body, "sourceUrl")?;
    let observed = instant(required(&event["properties"], "todate")?)?
        .date_naive()
        .to_string();
    let mut doc = shape(
        vec![feature(
            g.clone(),
            json!({"kind":"flood","name":"Flood extent","source":"GDACS","sourceUrl":url,"observedAt":observed}),
        )],
        "GDACS",
        Some(url),
    );
    shapes::features(&mut doc["geojson"]["features"], 15000, false);
    Ok(Some(doc))
}
async fn source(f: &Flags, file: &str, url: &str) -> Result<Value> {
    if let Some(dir) = f.get("fixtures") {
        read(Path::new(dir).join(file))
    } else {
        fetch(url).await
    }
}
pub(crate) async fn proposals(f: &Flags, cmd: &str) -> Result<Vec<(Value, Option<Value>)>> {
    if cmd == "events:volcanoes" {
        return Ok(serde_json::from_str::<Vec<Value>>(VOLCANOES)?
            .into_iter()
            .map(|v| (v, None))
            .collect());
    }
    let imagery = cmd == "events:storm-imagery";
    let floods = cmd == "events:gdacs";
    let days = f
        .get("days")
        .map(|s| s.parse::<i64>())
        .transpose()?
        .unwrap_or(if floods {
            90
        } else if imagery {
            45
        } else {
            30
        });
    if !(1..=3660).contains(&days) {
        return Err("Invalid --days".into());
    }
    let mut out = vec![];
    if floods {
        let now = Utc::now();
        let url = format!(
            "https://www.gdacs.org/gdacsapi/api/events/geteventlist/SEARCH?eventlist=FL&fromdate={}&todate={}&alertlevel=Orange;Red",
            (now - Duration::days(days)).date_naive(),
            now.date_naive()
        );
        let data = source(f, "gdacs.json", &url).await?;
        for event in latest(&data)? {
            let body = flood(event, now)?;
            let p = &event["properties"];
            let file = format!("gdacs-{}.json", p["eventid"]);
            let shape = if let Some(url) = p["url"]["geometry"].as_str() {
                match source(f, &file, url).await {
                    Ok(doc) => extent(&doc, &body, event)?,
                    Err(e) => {
                        eprintln!("No extent for {file}: {e}");
                        None
                    }
                }
            } else {
                None
            };
            out.push((body, shape))
        }
    } else {
        let min = f
            .get("min-kts")
            .map(|s| s.parse::<f64>())
            .transpose()?
            .unwrap_or(64.);
        if !(0.0..=500.).contains(&min) {
            return Err("Invalid wind threshold".into());
        }
        let feed=source(f,"storms.json",&format!("https://eonet.gsfc.nasa.gov/api/v3/events?status=all&days={days}&category=severeStorms&limit=200")).await?;
        for event in feed["events"].as_array().ok_or("Expected EONET events")? {
            if let Some(pin) = storm(event, min, imagery)? {
                out.push((pin, None))
            }
        }
        out.sort_by(|a, b| text(&a.0, "utcStartDateTime").cmp(text(&b.0, "utcStartDateTime")));
    }
    Ok(out)
}
pub(super) const LOOKUP: &str = r#"SELECT p.id,EXISTS(SELECT FROM "PinMedium" pm WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL)
 FROM "Pin" p WHERE p."sourceUrl"=$1 AND p."utcDeletedDateTime" IS NULL ORDER BY p.id LIMIT 2"#;
pub(super) async fn run(
    db: &mut Client,
    root: &Path,
    cmd: &str,
    f: &Flags,
    write: bool,
) -> Result<()> {
    let mut proposed = proposals(f, cmd).await?;
    if let Some(raw) = f.get("pin") {
        let pin = raw.parse::<i32>()?;
        let source:String=db.query_opt(r#"SELECT "sourceUrl"::text FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND "sourceUrl" IS NOT NULL"#,&[&pin]).await?.ok_or("Pin not found or no source")?.get(0);
        proposed.retain(|(body, _)| body["sourceUrl"] == source);
    }
    if let Some(out) = f.get("out") {
        let preview = proposed
            .iter()
            .map(|(pin, geo)| json!({"pin":pin,"shape":geo}))
            .collect::<Vec<_>>();
        save(out, &Value::Array(preview))?
    }
    if !write {
        for (p, _) in proposed {
            println!("{} {}", text(&p, "title"), text(&p, "sourceUrl"))
        }
        return Ok(());
    }
    online()?;
    let pin = f.get("pin").map(|id| id.parse::<i32>()).transpose()?;
    let sources = Sources::new(f)?;
    let mut publisher = Publisher::new(&sources, f)?;
    for (body, shape) in proposed {
        let url = required(&body, "sourceUrl")?;
        let rows = db.query(LOOKUP, &[&url]).await?;
        if cmd == "events:storm-imagery" {
            if rows.len() == 1 && !rows[0].get::<_, bool>(1) {
                let id = rows[0].get::<_, i32>(0);
                if pin.is_none_or(|n| n == id) {
                    let base = f
                        .get("base")
                        .map(String::as_str)
                        .unwrap_or("http://localhost:3000")
                        .trim_end_matches('/');
                    let remote: Value = reqwest::Client::builder()
                        .redirect(reqwest::redirect::Policy::none())
                        .timeout(std::time::Duration::from_secs(25))
                        .build()?
                        .get(format!("{base}/api/pins/{id}"))
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?;
                    if remote["sourceUrl"] != url || remote["id"] != id {
                        return Err("Database and curator API differ".into());
                    }
                    if remote["media"].as_array().is_some_and(|m| !m.is_empty()) {
                        continue;
                    }
                    publisher
                        .submit(Some(id), "", json!({"media":body["media"]}))
                        .await?;
                }
            }
        } else if rows.is_empty() {
            let Some(id) = publisher.submit(None, "", body.clone()).await? else {
                continue;
            };
            if let Some(shape) = shape {
                let matches = db.query(LOOKUP, &[&url]).await?;
                if matches.len() != 1 || matches[0].get::<_, i32>(0) != id {
                    return Err("Database and curator API differ".into());
                }
                apply(
                    db,
                    root,
                    vec![Change {
                        id,
                        title: Some(required(&body, "title")?.into()),
                        shape,
                        merge: true,
                    }],
                )
                .await?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storm_path_and_frames() {
        let v = json!({"title":"Cyclone Sample","link":"https://eonet.gsfc.nasa.gov/test","geometry":[
 {"date":"2028-03-01","coordinates":[3,4],"magnitudeValue":35},
 {"date":"2028-02-28","coordinates":[1,2],"magnitudeValue":55},
 {"date":"2028-02-29","coordinates":[2,3],"magnitudeValue":75}]});
        let body = storm(&v, 64., false).unwrap().unwrap();
        assert_eq!(body["flightPath"]["points"][0], json!([2., 1.]));
        assert_eq!(body["latitude"], 2.);
        assert!(body["utcEndDateTime"].is_null());
        assert!(storm(&v, 80., false).unwrap().is_none());
        assert_eq!(
            storm(&v, 64., true).unwrap().unwrap()["media"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }
    #[test]
    fn newest_episode_and_end_date() {
        let mut event = json!({"geometry":{"coordinates":[1,2]},"properties":{"eventid":5,"episodeid":1,"country":"Sample","alertlevel":"Orange","fromdate":"2027-01-02","todate":"2027-01-03","source":"GLOFAS"}});
        let older = event.clone();
        event["properties"]["episodeid"] = json!(2);
        let feed = json!({"features":[event,older]});
        let selected = latest(&feed).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0]["properties"]["episodeid"], 2);
        let active = flood(selected[0], instant("2027-01-04").unwrap()).unwrap();
        assert!(active["utcEndDateTime"].is_null());
        let ended = flood(selected[0], instant("2027-01-06").unwrap()).unwrap();
        assert!(ended["utcEndDateTime"].is_string());
        let data = json!({"features":[{"properties":{"Class":"Poly_Affected"},"geometry":{"type":"Polygon","coordinates":[[[1,2],[2,3],[2,4],[1,2]]]}}]});
        assert_eq!(
            extent(&data, &ended, selected[0]).unwrap().unwrap()["source"],
            "GDACS"
        );
    }
    #[test]
    fn reviewed_reports() {
        let data: Vec<Value> = serde_json::from_str(VOLCANOES).unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0]["references"].as_array().unwrap().len(), 4);
        assert_eq!(data[1]["media"].as_array().unwrap().len(), 3);
    }
}
