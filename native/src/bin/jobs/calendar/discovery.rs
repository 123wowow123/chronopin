use super::*;
use chrono::{DateTime, Utc};
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("").trim()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn link(s: &str, host: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| h.strip_prefix("www.").unwrap_or(h) == host)
    })
}
fn coordinate(v: &Value, bound: f64) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.abs() <= bound)
}
fn date(raw: &str) -> Result<NaiveDate> {
    Ok(raw.parse()?)
}
fn midnight(d: NaiveDate) -> String {
    format!("{d}T00:00:00Z")
}
fn end_day(d: NaiveDate) -> Option<String> {
    d.succ_opt().map(midnight)
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 80 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
fn media(urls: &[&str]) -> Value {
    Value::Array(
        urls.iter()
            .filter(|u| u.starts_with("https://"))
            .map(|s| json!({"type":1,"originalUrl":s}))
            .collect(),
    )
}
fn ref_id(v: &Value) -> Result<i32> {
    Ok(i32::try_from(v["id"].as_i64().ok_or("Missing pin id")?)?)
}
impl Sources {
    async fn json(&self, key: &str, url: &str) -> Result<Value> {
        Ok(serde_json::from_str(&self.load(key, url, 0).await?)?)
    }
}
pub(crate) struct Publisher<'a> {
    http: &'a reqwest::Client,
    base: &'a str,
    token: Option<String>,
    dry: bool,
    export: Vec<Value>,
}
impl<'a> Publisher<'a> {
    pub(crate) fn new(source: &'a Sources, f: &'a Flags) -> Result<Self> {
        let dry = f.contains_key("dry-run");
        if offline() && !dry {
            return Err("Use --dry-run in offline mode".into());
        }
        let base = f
            .get("base")
            .map(String::as_str)
            .unwrap_or("http://localhost:3000")
            .trim_end_matches('/');
        let site = url::Url::parse(base)?;
        if site.origin().ascii_serialization() != base
            || !(site.scheme() == "https"
                || site.scheme() == "http"
                    && matches!(site.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return Err("Use an HTTPS origin or loopback --base".into());
        }
        Ok(Self {
            http: &source.http,
            base,
            token: None,
            dry,
            export: vec![],
        })
    }
    pub(crate) async fn submit(
        &mut self,
        id: Option<i32>,
        suffix: &str,
        body: Value,
    ) -> Result<Option<i32>> {
        println!(
            "{} {}",
            id.map(|i| format!("Update {i}{suffix}"))
                .unwrap_or_else(|| "Create".to_owned()),
            text(&body, "title")
        );
        self.export
            .push(json!({"pinId":id,"suffix":suffix,"body":body}));
        if self.dry {
            return Ok(None);
        }
        if self.token.is_none() {
            let login:Value=self.http.post(format!("{}/auth/local",self.base)).json(&json!({"email":env::var("CURATOR_EMAIL")?,"password":env::var("CURATOR_PASSWORD")?})).send().await?.error_for_status()?.json().await?;
            self.token = Some(login["token"].as_str().ok_or("Missing token")?.to_owned());
        }
        let pins = format!("{}/api/pins", self.base);
        let req = if let Some(id) = id {
            self.http.put(format!("{pins}/{id}{suffix}"))
        } else {
            self.http.post(pins)
        };
        let res = req
            .bearer_auth(self.token.as_ref().ok_or("Missing token")?)
            .json(&body)
            .send()
            .await?;
        if res.status() == reqwest::StatusCode::CONFLICT && id.is_none() {
            eprintln!("Existing source, skipped");
            return Ok(None);
        }
        let res = res.error_for_status()?;
        if id.is_some() {
            return Ok(id);
        }
        Ok(Some(ref_id(&res.json().await?)?))
    }
}
pub(super) async fn existing(db: &Client, url: &str) -> Result<Option<i32>> {
    Ok(db.query_opt(r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "sourceUrl"=$1 ORDER BY id LIMIT 1"#,&[&url]).await?.map(|r|r.get(0)))
}
fn limit(f: &Flags, n: usize) -> Result<usize> {
    Ok(f.get("limit").map(|s| s.parse()).transpose()?.unwrap_or(n))
}
pub(super) async fn run(db: &Client, cmd: &str, args: &[String]) -> Result<()> {
    let mut keys = vec!["base", "fixtures", "out", "limit"];
    let mut flags = vec!["dry-run"];
    match cmd {
        "earthquakes" => {
            keys.extend(["feed", "min-mag", "head", "parent", "prev-head"]);
            flags.push("media");
        }
        "launches:upcoming" | "spacex:launches" => keys.push("provider"),
        "tv:premieres" => keys.extend(["min-weight", "from", "to"]),
        "health:trials" => keys.extend(["min-enrollment", "from", "to"]),
        _ => return Err("Unknown discovery job".into()),
    }
    let mut f = parse(args, &flags, &keys)?;
    if cmd == "spacex:launches" {
        f.insert("provider".into(), "SpaceX".into());
    }
    let source = Sources::new(&f)?;
    let mut publisher = Publisher::new(&source, &f)?;
    match cmd {
        "earthquakes" => earthquakes(db, &source, &f, &mut publisher).await?,
        "tv:premieres" => premieres(db, &source, &f, &mut publisher).await?,
        "health:trials" => trials(db, &source, &f, &mut publisher).await?,
        _ => launches(db, &source, &f, &mut publisher).await?,
    }
    if let Some(path) = f.get("out") {
        save_json(Path::new(path), &Value::Array(publisher.export))?
    }
    Ok(())
}
fn quake(event: &Value, min: f64) -> Option<(DateTime<Utc>, Value)> {
    let p = &event["properties"];
    let place = text(p, "place");
    let magnitude = p["mag"].as_f64()?;
    if text(p, "type") != "earthquake"
        || magnitude < min
        || !link(text(p, "url"), "earthquake.usgs.gov")
        || place.is_empty()
    {
        return None;
    }
    let coords = &event["geometry"]["coordinates"];
    let (lon, lat, depth) = (
        coordinate(&coords[0], 180.)?,
        coordinate(&coords[1], 90.)?,
        coords[2].as_f64()?,
    );
    let when = DateTime::from_timestamp_millis(p["time"].as_i64()?)?;
    let mut description = format!(
        "USGS recorded a magnitude {magnitude:.1} earthquake {place} at {} UTC, at a depth of {depth:.0} km.",
        when.format("%Y-%m-%d %H:%M")
    );
    if let Some(alert) = p["alert"].as_str() {
        description.push_str(&format!(" The USGS PAGER alert level is {alert}."));
    }
    if let Some(felt) = p["felt"].as_u64().filter(|n| *n > 0) {
        description.push_str(&format!(" {felt} people reported feeling it."));
    }
    if p["tsunami"] == 1 {
        description.push_str(" A tsunami alert was associated with this event.");
    }
    let near = Regex::new(r"(?i)^\d+\s*km\s+\w+\s+of\s+")
        .ok()?
        .replace(place, "near ");
    Some((
        when,
        json!({"title":format!("M {magnitude:.1} earthquake strikes {near}"),"description":description,"address":place,"latitude":lat,"longitude":lon,"sourceUrl":p["url"],"allDay":false,"utcStartDateTime":when.to_rfc3339(),"utcEndDateTime":null,"dateConfidence":"confirmed","dateConfidenceReasoning":"The origin time comes from the USGS seismic network and may be revised.","categories":["Disaster"]}),
    ))
}
async fn earthquakes(
    db: &Client,
    source: &Sources,
    f: &Flags,
    publi: &mut Publisher<'_>,
) -> Result<()> {
    let feed = f
        .get("feed")
        .map(String::as_str)
        .unwrap_or("significant_week");
    if !feed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
        || feed.contains("..")
    {
        return Err("Invalid feed".into());
    }
    let min = f
        .get("min-mag")
        .map(|v| v.parse::<f64>())
        .transpose()?
        .unwrap_or(5.5);
    if !min.is_finite() {
        return Err("Invalid magnitude".into());
    }
    let data = source
        .json(
            "earthquakes.json",
            &format!("https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/{feed}.geojson"),
        )
        .await?;
    let mut rows = data["features"]
        .as_array()
        .ok_or("Missing GeoJSON features")?
        .iter()
        .filter_map(|e| quake(e, min).map(|(d, p)| (d, p, e)))
        .collect::<Vec<_>>();
    rows.sort_by_key(|r| r.0);
    let num = |k: &str| -> Result<Option<i32>> { Ok(f.get(k).map(|v| v.parse()).transpose()?) };
    let mut chains = BTreeMap::new();
    for (when, mut pin, event) in rows.into_iter().take(limit(f, usize::MAX)?) {
        let found = existing(db, text(&pin, "sourceUrl")).await?;
        let add_media = f.contains_key("media");
        if add_media != found.is_some() {
            continue;
        }
        if let Some(id)=found&&db.query_opt(r#"SELECT 1 FROM "PinMedium" WHERE "pinId"=$1 AND "utcDeletedDateTime" IS NULL LIMIT 1"#,&[&id]).await?.is_some(){continue}
        let detail = text(&event["properties"], "detail");
        let key = text(event, "id");
        let mut pictures = json!([]);
        if valid_id(key)
            && link(detail, "earthquake.usgs.gov")
            && let Ok(extra) = source.json(&format!("quake-{key}.json"), detail).await
        {
            let links = &extra["properties"]["products"]["shakemap"][0]["contents"];
            pictures = media(
                &["intensity", "pga", "pgv"]
                    .iter()
                    .map(|name| text(&links[format!("download/{name}.jpg")], "url"))
                    .collect::<Vec<_>>(),
            );
        }
        if add_media {
            if pictures != json!([]) {
                publi.submit(found, "", json!({"media":pictures})).await?;
            }
            continue;
        }
        pin["media"] = pictures;
        let year = when.year();
        if let std::collections::btree_map::Entry::Vacant(slot) = chains.entry(year) {
            let ids=db.query(r#"SELECT id FROM "Pin" WHERE "sourceUrl" LIKE 'https://earthquake.usgs.gov/%' AND "utcDeletedDateTime" IS NULL AND extract(year from "utcStartDateTime" AT TIME ZONE 'UTC')::int=$1 ORDER BY "utcStartDateTime",id"#,&[&year]).await?;
            let mut head = ids.first().map(|r| r.get::<_, i32>(0));
            let mut tail = ids.last().map(|r| r.get::<_, i32>(0));
            if year == Utc::now().year()
                && let Some(h) = num("head")?
            {
                head = Some(h);
                tail = num("parent")?.or(head);
            }
            slot.insert((head, tail));
        }
        let (head, tail) = chains[&year];
        if let Some(parent) = tail {
            pin["parentId"] = parent.into();
            pin["subthread"] = json!(head == tail);
        } else {
            let previous=db.query_opt(r#"SELECT id FROM "Pin" WHERE "sourceUrl" LIKE 'https://earthquake.usgs.gov/%' AND "utcDeletedDateTime" IS NULL AND extract(year from "utcStartDateTime" AT TIME ZONE 'UTC')::int<$1 ORDER BY extract(year from "utcStartDateTime" AT TIME ZONE 'UTC') DESC,"utcStartDateTime",id LIMIT 1"#,&[&year]).await?;
            pin["parentId"] =
                json!(num("prev-head")?.or_else(|| previous.map(|r| r.get::<_, i32>(0))));
        }
        if let Some(id) = publi.submit(None, "", pin).await? {
            chains.insert(year, (head.or(Some(id)), Some(id)));
        }
    }
    Ok(())
}
fn flight(lat: f64, lon: f64, mission: &str, orbit: &str, url: &str) -> Option<Value> {
    static STATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(crew-\d+|ax-\d+|axiom|crs-?\d*|cygnus|dragon|nasa.*iss|progress ms-\d+|soyuz ms-\d+|htv|h-?ii ?tv)\b").unwrap()
    });
    let name = mission.to_lowercase();
    let orbit = orbit.to_lowercase();
    let south = lat > 33. && lat < 36.;
    let degrees: f64 = if lat > 25. && lat < 27. {
        26.
    } else if STATION.is_match(&name) {
        51.6
    } else if name.contains("shenzhou") || name.contains("tianzhou") {
        41.5
    } else if orbit.contains("sun-synchronous") {
        97.5
    } else if name.contains("starlink") {
        if south && name.contains("group 15-") {
            70.
        } else {
            53.
        }
    } else if name.contains("bandwagon") {
        45.
    } else if orbit.contains("polar") {
        90.
    } else if !south && orbit.contains("low earth") {
        53.
    } else {
        return None;
    };
    if degrees < lat.abs() {
        return None;
    }
    // Estimate only. A circular first revolution, a slower 9 minute ascent,
    // Earth rotation and unwrapped longitude through the date line.
    let inc = degrees.to_radians();
    let start = (lat.to_radians().sin() / inc.sin()).clamp(-1., 1.).asin();
    let start = if south {
        std::f64::consts::PI - start
    } else {
        start
    };
    let rate = (398600.4418 / 6921f64.powi(3)).sqrt();
    let arg = |u: f64| (inc.cos() * u.sin()).atan2(u.cos());
    let mut last = lon;
    let round = |x: f64| (x * 10000.).round() / 10000.;
    let mut points = vec![];
    for step in 0..=180 {
        let t = step as f64 * 30.;
        let u = start + rate * (t - 0.55 * t.min(540.));
        let y = (inc.sin() * u.sin()).clamp(-1., 1.).asin().to_degrees();
        let x = (arg(u) - arg(start) - std::f64::consts::TAU * t / 86164.1).to_degrees() + lon;
        last += (x - last + 180.).rem_euclid(360.) - 180.;
        points.push([round(if step == 0 { lat } else { y }), round(last)]);
    }
    Some(
        json!({"estimated":true,"points":points,"label":format!("{degrees}° orbit, first revolution"),"sourceUrl":url.starts_with("https://").then_some(url)}),
    )
}
fn launch(l: &Value) -> Option<Value> {
    let precision = l["net_precision"]["id"].as_u64()?;
    if precision > 3 || !valid_id(text(l, "id")) {
        return None;
    }
    let mission = l["mission"]["name"]
        .as_str()
        .unwrap_or_else(|| text(l, "name").rsplit('|').next().unwrap_or_default())
        .trim();
    if mission.is_empty()
        || matches!(
            mission.split_whitespace().next()?.to_lowercase().as_str(),
            "unknown" | "classified" | "undisclosed" | "tbd"
        )
    {
        return None;
    }
    let vehicle = text(&l["rocket"]["configuration"], "name");
    let pad = &l["pad"];
    let (lat, lon) = (
        coordinate(&pad["latitude"], 90.)?,
        coordinate(&pad["longitude"], 180.)?,
    );
    let at = DateTime::parse_from_rfc3339(text(l, "net")).ok()?.to_utc();
    let all = precision == 3;
    let end = if all {
        end_day(at.date_naive())
    } else {
        DateTime::parse_from_rfc3339(text(l, "window_end"))
            .ok()
            .map(|d| d.to_utc())
            .filter(|d| d > &at)
            .map(|d| d.to_rfc3339())
    };
    let source = list(l, "info_urls")
        .iter()
        .map(|v| text(v, "url"))
        .find(|u| {
            link(u, "spacex.com") && u.contains("/launches/")
                || link(u, "rocketlabcorp.com") && u.contains("/missions/launches/")
        })
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "https://ll.thespacedevs.com/2.3.0/launches/{}/",
                text(l, "id")
            )
        });
    let address = format!("{}, {}", text(pad, "name"), text(&pad["location"], "name"));
    let orbit = text(&l["mission"]["orbit"], "name");
    let mut description = format!(
        "{} Lifts off from {address}",
        text(&l["mission"], "description")
    );
    if !orbit.is_empty() {
        description.push_str(&format!(" to {orbit}"))
    }
    description.push('.');
    if let Some(landing) = list(&l["rocket"], "launcher_stage")
        .iter()
        .find_map(|stage| stage["landing"]["landing_location"]["name"].as_str())
    {
        description.push_str(&format!(" The booster is due to land at {landing}."));
    }
    let mut pin = json!({"title":format!("{vehicle} launches {mission}"),"description":description.trim(),"sourceUrl":source,"address":address,"latitude":lat,"longitude":lon,"allDay":all,"utcStartDateTime":if all{midnight(at.date_naive())}else{at.to_rfc3339()},"utcEndDateTime":end,"dateConfidence":"scheduled","dateConfidenceReasoning":"Launch Library 2 lists this as the earliest scheduled launch time.","company":l["launch_service_provider"]["name"],"categories":["Space"],"media":media(&[text(&l["image"],"image_url")])});
    if let Some(path) = flight(lat, lon, mission, orbit, text(l, "flightclub_url")) {
        pin["flightPath"] = path
    }
    Some(pin)
}
async fn launches(
    db: &Client,
    source: &Sources,
    f: &Flags,
    publi: &mut Publisher<'_>,
) -> Result<()> {
    let providers = f
        .get("provider")
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let n = limit(f, 30)?;
    let mut url = url::Url::parse(
        "https://ll.thespacedevs.com/2.3.0/launches/upcoming/?mode=detailed&ordering=net",
    )?;
    url.query_pairs_mut().append_pair("limit", &n.to_string());
    if providers.len() == 1 {
        url.query_pairs_mut().append_pair("lsp__name", providers[0]);
    }
    let rows = source.json("launches.json", url.as_str()).await?;
    let mut groups = BTreeMap::<String, Vec<String>>::new();
    for item in rows["results"]
        .as_array()
        .ok_or("Missing launches")?
        .iter()
        .take(n)
    {
        let Some(pin) = launch(item) else { continue };
        let provider = text(&pin, "company");
        if !providers.is_empty() && !providers.iter().any(|s| s.eq_ignore_ascii_case(provider)) {
            continue;
        }
        let source_url = text(&pin, "sourceUrl");
        if !provider.is_empty() {
            groups
                .entry(provider.to_string())
                .or_default()
                .push(source_url.to_owned());
        }
        if let Some(id) = existing(db, source_url).await? {
            if let Some(path) = pin.get("flightPath") {
                publi
                    .submit(Some(id), "", json!({"flightPath":path}))
                    .await?;
            }
        } else {
            publi.submit(None, "", pin).await?;
        }
    }
    if !publi.dry {
        for urls in groups.values() {
            let mut parent = None::<i32>;
            for row in db.query(r#"SELECT id,"parentId" FROM "Pin" WHERE "sourceUrl"=ANY($1::text[]) AND "utcDeletedDateTime" IS NULL ORDER BY "utcStartDateTime" DESC,id DESC"#,&[urls]).await?{
 let id:i32=row.get(0);
 if row.get::<_,Option<i32>>(1)!=parent{publi.submit(Some(id),"",json!({"parentId":parent})).await?;}
 parent=Some(id);
 }
        }
    }
    Ok(())
}
fn episode_count(list: &Value, season: i64) -> Option<usize> {
    let mut counts = BTreeMap::new();
    for ep in list.as_array()?.iter().filter(|e| e["number"].is_number()) {
        let s = ep["season"].as_i64()?;
        if s <= season {
            *counts.entry(s).or_insert(0usize) += 1;
        }
    }
    let count = counts.remove(&season)?;
    let mut previous = counts.into_values().collect::<Vec<_>>();
    previous.sort_unstable();
    let threshold = if previous.is_empty() {
        6
    } else {
        (previous[previous.len() / 2] * 4).div_ceil(5)
    };
    (count >= threshold).then_some(count)
}
fn title(name: &str, n: i64) -> String {
    if n <= 1 {
        format!("{name} Premieres")
    } else {
        format!("{name} Season {n} Premieres")
    }
}
fn clean(html: &str) -> String {
    let parsed = scraper::Html::parse_fragment(html);
    parsed
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn window(f: &Flags, from: &str, to: &str) -> Result<(NaiveDate, NaiveDate)> {
    let a = date(f.get("from").map(String::as_str).unwrap_or(from))?;
    let b = date(f.get("to").map(String::as_str).unwrap_or(to))?;
    if b < a {
        return Err("Reversed date range".into());
    }
    Ok((a, b))
}
async fn premieres(
    db: &Client,
    source: &Sources,
    f: &Flags,
    publi: &mut Publisher<'_>,
) -> Result<()> {
    let channels: Value = serde_json::from_str(include_str!("channels.json"))?;
    let weight = f
        .get("min-weight")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(95i64);
    let (from, to) = window(f, "0001-01-01", "9999-12-31")?;
    let data = source
        .json("tv.json", "https://api.tvmaze.com/schedule/full")
        .await?;
    let mut items = vec![];
    for e in data.as_array().ok_or("Expected TV schedule")? {
        let show = &e["_embedded"]["show"];
        let Ok(day) = date(text(e, "airdate")) else {
            continue;
        };
        let Some(season) = e["season"].as_i64().filter(|s| *s > 0) else {
            continue;
        };
        let w = show["weight"].as_i64().unwrap_or_default();
        if e["number"] != 1
            || day < from
            || day > to
            || w < weight
            || show["language"] != "English"
            || !matches!(text(show, "type"), "Scripted" | "Animation" | "Documentary")
            || !link(text(e, "url"), "tvmaze.com")
        {
            continue;
        }
        items.push((std::cmp::Reverse(w), day, season, e, show));
    }
    items.sort_by_key(|r| (r.0, r.1));
    for (_, day, season, e, show) in items.into_iter().take(limit(f, 40)?) {
        if existing(db, text(e, "url")).await?.is_some() {
            continue;
        }
        let name = text(show, "name");
        let id = show["id"].as_i64().ok_or("Missing TV show id")?;
        let channel = show["webChannel"]["name"]
            .as_str()
            .or_else(|| show["network"]["name"].as_str());
        let all = text(e, "airtime").is_empty();
        let at = if all {
            midnight(day)
        } else {
            DateTime::parse_from_rfc3339(text(e, "airstamp"))?
                .to_utc()
                .to_rfc3339()
        };
        let mut summary = clean(text(show, "summary"));
        let opener = clean(text(e, "summary"));
        if !opener.is_empty() && opener != summary {
            summary.push_str(&format!(" The premiere, “{}” — {opener}", text(e, "name")));
        }
        if let Some(network) = channel {
            summary.push_str(&format!(" Season {season} starts on {network}."));
        }
        let parent = if season > 1 {
            db.query_opt(r#"SELECT id FROM "Pin" WHERE title=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id LIMIT 1"#,&[&title(name,season-1)]).await?.map(|r|r.get::<_,i32>(0))
        } else {
            None
        };
        let count = if publi.dry && source.dir.is_none() {
            None
        } else {
            source
                .json(
                    &format!("episodes-{id}.json"),
                    &format!("https://api.tvmaze.com/shows/{id}/episodes"),
                )
                .await
                .ok()
                .and_then(|v| episode_count(&v, season))
        };
        let mut seen = BTreeSet::new();
        let tags = list(show, "genres")
            .iter()
            .filter_map(Value::as_str)
            .chain(channel)
            .filter(|s| seen.insert(*s))
            .take(8)
            .collect::<Vec<_>>();
        let wiki = channel
            .and_then(|c| channels[c].as_str())
            .map(|slug| format!("https://en.wikipedia.org/wiki/{slug}"));
        let mut pin = json!({"title":title(name,season),"description":summary.trim().chars().take(3900).collect::<String>(),"sourceUrl":e["url"],"allDay":all,"utcStartDateTime":at,"utcEndDateTime":if all{end_day(day)}else{None},"dateConfidence":"scheduled","dateConfidenceReasoning":format!("TVmaze lists the opening episode on {day}."),"company":channel,"companyWikiUrl":wiki,"categories":["TV"],"tags":tags,"episodeCount":count,"episodeStatus":count.map(|_|"planned"),"parentId":parent,"media":media(&[text(&e["image"],"original"),text(&show["image"],"original")])});
        if link(text(show, "url"), "tvmaze.com") {
            pin["references"] = json!([{"url":show["url"],"title":format!("{name} - TVmaze"),"confidence":85,"reasoning":"The series page lists episodes and seasons."}]);
        }
        publi.submit(None, "", pin).await?;
    }
    Ok(())
}
// Import only public registry calendar metadata. Completion is an estimate,
// not a publication date or an indication of study results.
fn trial(p: &Value, sponsors: &Value, min: u64) -> Option<(Value, Value)> {
    let id = text(&p["identificationModule"], "nctId");
    if !id
        .strip_prefix("NCT")
        .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let enrollment = p["designModule"]["enrollmentInfo"]["count"].as_u64()?;
    if enrollment < min {
        return None;
    }
    let sponsor = sponsors.get(text(
        &p["sponsorCollaboratorsModule"]["leadSponsor"],
        "name",
    ))?;
    let raw = text(&p["statusModule"]["primaryCompletionDateStruct"], "date");
    let day = if raw.len() == 7 {
        date(&format!("{raw}-01")).ok()?
    } else {
        date(raw).ok()?
    };
    let condition = list(&p["conditionsModule"], "conditions")
        .iter()
        .filter_map(Value::as_str)
        .map(|s| s.split('(').next().unwrap_or_default().trim())
        .find(|s| !s.is_empty() && !s.to_lowercase().starts_with("healthy"))?;
    let name = text(&p["identificationModule"], "briefTitle");
    if name.is_empty() {
        return None;
    }
    let company = text(sponsor, "name");
    let title =
        format!("{company} Phase 3 Study in {condition} Reaches Estimated Primary Completion");
    let reason = if raw.len() == 7 {
        format!(
            "The registry lists only the month, {raw}. The calendar places it on the first day of that month."
        )
    } else {
        format!("The sponsor estimates primary completion on {raw}. The date may change.")
    };
    let pin = json!({"title":title.chars().take(120).collect::<String>(),"description":format!("{name}. The registry lists {enrollment} participants. The primary completion date concerns collection of the primary outcome. Results may be released later."),"sourceUrl":format!("https://clinicaltrials.gov/study/{id}"),"allDay":true,"utcStartDateTime":midnight(day),"utcEndDateTime":end_day(day),"dateConfidence":"estimated","dateConfidenceReasoning":reason,"company":company,"companyWikiUrl":format!("https://en.wikipedia.org/wiki/{}",text(sponsor,"wiki")),"categories":["Health"],"tags":[condition,"Phase 3","Clinical trial"]});
    Some((pin, sponsor.clone()))
}
async fn trials(db: &Client, source: &Sources, f: &Flags, publi: &mut Publisher<'_>) -> Result<()> {
    let (from, to) = window(f, "2026-11-01", "2028-12-31")?;
    let min = f
        .get("min-enrollment")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(2000u64);
    let sponsors: Value = serde_json::from_str(include_str!("sponsors.json"))?;
    let mut url = url::Url::parse("https://clinicaltrials.gov/api/v2/studies")?;
    url.query_pairs_mut().append_pair("filter.advanced",&format!("AREA[Phase]PHASE3 AND AREA[PrimaryCompletionDate]RANGE[{from},{to}] AND AREA[LeadSponsorClass]INDUSTRY AND AREA[OverallStatus]RECRUITING"))
 .append_pair("fields","NCTId,BriefTitle,PrimaryCompletionDate,LeadSponsorName,EnrollmentCount,Condition")
 .append_pair("sort","EnrollmentCount:desc").append_pair("pageSize","100");
    let data = source.json("trials.json", url.as_str()).await?;
    for (pin, sponsor) in data["studies"]
        .as_array()
        .ok_or("Missing study schedule")?
        .iter()
        .filter_map(|row| trial(&row["protocolSection"], &sponsors, min))
        .take(limit(f, 25)?)
    {
        let start = text(&pin, "utcStartDateTime");
        let day = date(&start[..10])?;
        if day < from || day > to || existing(db, text(&pin, "sourceUrl")).await?.is_some() {
            continue;
        }
        let id = publi.submit(None, "", pin).await?;
        if let (Some(id), Some(symbol)) = (id, sponsor["symbol"].as_str()) {
            publi
                .submit(
                    Some(id),
                    "/stocks",
                    json!({"add":symbol,"relation":"company","note":sponsor["note"]}),
                )
                .await?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_and_magnitude() {
        let q = json!({"properties":{"time":0,"type":"earthquake","url":"https://earthquake.usgs.gov/123","mag":6.1,"place":"22 km NW of Coast"},"geometry":{"coordinates":[-60.1,30.2,4.3]}});
        assert!(quake(&q, 6.2).is_none());
        let (_, p) = quake(&q, 5.5).unwrap();
        assert_eq!(p["latitude"], 30.2);
        assert_eq!(p["title"], "M 6.1 earthquake strikes near Coast");
    }
    #[test]
    fn estimated_revolution() {
        assert!(flight(56., 0., "Starlink", "low earth", "").is_none());
        let track = flight(34., -120., "Starlink Group 15-4", "", "").unwrap();
        let points = track["points"].as_array().unwrap();
        assert_eq!(points.len(), 181);
        assert!(points[1][0].as_f64().unwrap() < 34.);
        assert!(
            points
                .windows(2)
                .all(|a| (a[0][1].as_f64().unwrap() - a[1][1].as_f64().unwrap()).abs() < 10.)
        );
    }
    #[test]
    fn schedule_precision() {
        let mut launch_data = json!({"id":"example-id","net":"2030-04-08T05:30:00Z","net_precision":{"id":3},"pad":{"latitude":"28.5","longitude":"-80.3"},"name":"Rocket | Starlink","rocket":{"configuration":{"name":"Rocket"}}});
        assert_eq!(
            launch(&launch_data).unwrap()["utcEndDateTime"],
            "2030-04-09T00:00:00Z"
        );
        launch_data["net_precision"]["id"] = 4.into();
        assert!(launch(&launch_data).is_none());
    }
    #[test]
    fn suppress_partial_order() {
        let eps = Value::Array(
            (1..=10)
                .map(|i| json!({"season":1,"number":i}))
                .chain((1..=2).map(|i| json!({"season":2,"number":i})))
                .collect(),
        );
        assert_eq!(episode_count(&eps, 1), Some(10));
        assert_eq!(episode_count(&eps, 2), None);
    }
    #[test]
    fn registry_month() {
        let p = json!({"identificationModule":{"nctId":"NCT12345678","briefTitle":"Example"},"sponsorCollaboratorsModule":{"leadSponsor":{"name":"Example"}},"conditionsModule":{"conditions":["Healthy","Example"]},"designModule":{"enrollmentInfo":{"count":2500}},"statusModule":{"primaryCompletionDateStruct":{"date":"2028-02"}}});
        let companies = json!({"Example":{"name":"Example","wiki":"Example"}});
        let (pin, _) = trial(&p, &companies, 2000).unwrap();
        assert_eq!(pin["utcStartDateTime"], "2028-02-01T00:00:00Z");
        assert!(trial(&p, &companies, 3000).is_none());
    }
}
