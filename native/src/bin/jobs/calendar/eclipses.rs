use super::*;
use chrono::{NaiveDateTime, NaiveTime, Utc};
use scraper::{Html, Selector};
const NASA: &str = "https://eclipse.gsfc.nasa.gov";
#[derive(Debug)]
struct Eclipse {
    date: NaiveDate,
    kind: String,
    saros: String,
    dur: String,
    visible: String,
    central: String,
}
impl Eclipse {
    fn tag(&self) -> String {
        format!("{}{}", self.date.format("%Y%b%d"), &self.kind[..1])
    }
    fn century(&self) -> i32 {
        (self.date.year() - 1) / 100 * 100 + 1
    }
    fn url(&self, kind: &str, suffix: &str) -> String {
        format!(
            "{NASA}/SE{kind}/SE{kind}{}/SE{}{suffix}",
            self.century(),
            self.tag()
        )
    }
    fn path(&self) -> String {
        self.url("path", "path.html")
    }
}
fn decade(page: &str) -> Result<Vec<Eclipse>> {
    let mut rows = vec![];
    let tr = Selector::parse("tr").unwrap();
    let td = Selector::parse("td").unwrap();
    let path = Regex::new(r"\[[^:]+:\s*([^\]]+)\]")?;
    let stamp = Regex::new(r"[0-9]{4} [A-Za-z]{3} [0-9]{2}")?;
    for row in Html::parse_document(page).select(&tr) {
        let cells = row
            .select(&td)
            .map(|n| {
                n.text()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>();
        if cells.len() < 7 || !matches!(cells[2].as_str(), "Total" | "Annular" | "Hybrid") {
            continue;
        }
        let Some(key) = stamp.find(&cells[0]) else {
            continue;
        };
        let date = NaiveDate::parse_from_str(key.as_str(), "%Y %b %d")?;
        if !cells[3].bytes().all(|c| c.is_ascii_digit()) || cells[3].is_empty() {
            continue;
        }
        let central = path
            .captures(&cells[6])
            .map(|m| m[1].trim().to_owned())
            .unwrap_or_default();
        rows.push(Eclipse {
            date,
            kind: cells[2].clone(),
            saros: cells[3].clone(),
            dur: cells[5].clone(),
            visible: path.replace(&cells[6], "").trim().to_owned(),
            central,
        });
    }
    if rows.is_empty() {
        return Err("No central eclipses in decade page".into());
    }
    Ok(rows)
}
#[derive(Debug)]
struct Point {
    lat: f64,
    lon: f64,
    instant: NaiveDateTime,
    width: String,
    duration: String,
    exact: bool,
}
fn plain(html: &str) -> String {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    html_escape::decode_html_entities(&TAGS.replace_all(html, " ")).replace('\u{a0}', " ")
}
fn path(e: &Eclipse, html: &str) -> Option<Point> {
    let text = plain(html);
    let m=Regex::new(r"Lat\s*=\s*(\d+)\D+?([\d.]+)[’'´′]?\s*([NS])\s*Long\s*=\s*(\d+)\D+?([\d.]+)[’'´′]?\s*([EW])").ok()?.captures(&text)?;
    let coordinate = |i: usize| -> Option<f64> {
        let minutes = m[i + 1].parse::<f64>().ok()?;
        if !(0.0..60.0).contains(&minutes) {
            return None;
        }
        let x = m[i].parse::<f64>().ok()? + minutes / 60.;
        Some(
            (x * 10000.).round() / 10000.
                * if matches!(&m[i + 2], "S" | "W") {
                    -1.
                } else {
                    1.
                },
        )
    };
    let read = |pattern: &str| {
        Regex::new(pattern)
            .ok()?
            .captures(&text)
            .map(|m| m[1].to_string())
    };
    let time = read(r"Greatest Eclipse\s*:\s*Time\s*=\s*(\d{2}:\d{2}:\d{2})")?;
    Some(Point {
        lat: coordinate(1)?,
        lon: coordinate(4)?,
        instant: e
            .date
            .and_time(NaiveTime::parse_from_str(&time, "%H:%M:%S").ok()?),
        width: read(r"Path Width\s*=\s*([\d.]+)\s*km").unwrap_or_default(),
        duration: read(r"Central Duration\s*=\s*(\d+m[\d.]+s)").unwrap_or_else(|| e.dur.clone()),
        exact: true,
    })
}
fn fallback(e: &Eclipse, catalog: &str) -> Option<Point> {
    let coord = |s: &str| -> Option<f64> {
        let end = s.chars().last()?;
        let n = s.strip_suffix(end)?.parse::<f64>().ok()?;
        match end {
            'N' | 'E' => Some(n),
            'S' | 'W' => Some(-n),
            _ => None,
        }
    };
    for row in plain(catalog).lines() {
        let v = row.split_whitespace().collect::<Vec<_>>();
        if v.len() < 14
            || v[0].len() != 5
            || v[1..4].join(" ") != e.date.format("%Y %b %d").to_string()
        {
            continue;
        }
        let td = e
            .date
            .and_time(NaiveTime::parse_from_str(v[4], "%H:%M:%S").ok()?);
        let delta = chrono::Duration::try_seconds(v[5].parse().ok()?)?;
        let instant = td.checked_sub_signed(delta)?;
        return Some(Point {
            lat: coord(v[12])?,
            lon: coord(v[13])?,
            instant,
            width: v
                .get(15)
                .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
                .copied()
                .unwrap_or("")
                .to_string(),
            duration: v
                .last()
                .filter(|s| s.ends_with('s'))
                .copied()
                .unwrap_or(&e.dur)
                .to_string(),
            exact: false,
        });
    }
    None
}
fn region(text: &str) -> String {
    let s = text
        .trim()
        .replace("N. America", "North America")
        .replace("C. America", "Central America")
        .replace("S. America", "South America")
        .replace("N.Z.", "New Zealand")
        .replace("Mid East", "Middle East")
        .replace("E. Indies", "East Indies");
    let mut words = s
        .split_whitespace()
        .map(|w| match w {
            "US" => "United States",
            "UK" => "United Kingdom",
            "n" => "northern",
            "s" => "southern",
            "e" => "eastern",
            "w" => "western",
            "nw" => "northwestern",
            "sw" => "southwestern",
            "ne" => "northeastern",
            "se" => "southeastern",
            "c" => "central",
            "&" => "and",
            _ => w,
        })
        .collect::<Vec<_>>();
    if words.len() == 2 && matches!(words[1], "Pacific" | "Atlantic") {
        words[0] = match words[0] {
            "northern" => "North",
            "southern" => "South",
            "western" => "West",
            "eastern" => "East",
            v => v,
        };
    }
    let text = words.join(" ");
    if matches!(
        text.as_str(),
        "United States" | "United Kingdom" | "Philippines" | "Netherlands" | "Middle East"
    ) || text.contains("Pacific")
        || text.contains("Atlantic")
    {
        format!("the {text}")
    } else {
        text
    }
}
fn body(e: &Eclipse, p: &Point, geo: &Value) -> Value {
    let a = &geo["address"];
    let place = ["state", "region", "province", "county"]
        .iter()
        .find_map(|k| a[*k].as_str());
    let country = a["country"].as_str();
    let listed = if e.central.is_empty() {
        &e.visible
    } else {
        &e.central
    };
    let area = region(country.unwrap_or_else(|| listed.split(',').next().unwrap_or_default()));
    let title = if area.is_empty() {
        format!("{} Solar Eclipse", e.kind)
    } else {
        format!("{} Solar Eclipse Crosses {area}", e.kind)
    };
    let mut address = place
        .into_iter()
        .chain(country)
        .collect::<Vec<_>>()
        .join(", ");
    if address.is_empty() {
        address = geo["display_name"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Point of greatest eclipse ({:.4}, {:.4})", p.lat, p.lon))
    }
    let date = p.instant.date();
    let mut description = format!(
        "Greatest eclipse occurs at {} UTC on {date}.",
        p.instant.time()
    );
    if !p.duration.is_empty() {
        description.push_str(&format!(" Central duration is {}.", p.duration));
    }
    if !p.width.is_empty() {
        description.push_str(&format!(" The path is {} km wide.", p.width));
    }
    if !e.central.is_empty() {
        description.push_str(&format!(
            " The central path crosses {}.",
            e.central
                .split(',')
                .map(region)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !e.visible.is_empty() {
        description.push_str(&format!(
            " Partial visibility includes {}.",
            e.visible
                .split(',')
                .map(region)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let accuracy = if p.exact {
        "Coordinates come from the NASA path table."
    } else {
        "NASA gives coordinates to the nearest degree. The time uses the catalog delta-T correction."
    };
    let saros = &e.saros;
    json!({"title":title.chars().take(90).collect::<String>(),"description":description,"sourceUrl":e.path(),"allDay":false,"utcStartDateTime":p.instant.and_utc().to_rfc3339(),"utcEndDateTime":null,
 "dateConfidence":"scheduled","dateConfidenceReasoning":format!("NASA solar eclipse predictions for Saros {saros}. {accuracy}"),
 "latitude":p.lat,"longitude":p.lon,"address":address,"categories":["Astronomy"],"tags":["Solar eclipse",e.kind,format!("Saros {saros}")],
 "media":[{"type":1,"originalUrl":e.url("plot",".GIF")}],"references":[
 {"url":e.url("google","google.html"),"title":format!("{} Solar Eclipse of {date}",e.kind),"confidence":90,"reasoning":"NASA map of the eclipse path."},
 {"url":format!("{NASA}/SEsaros/SEsaros{saros}.html"),"title":format!("Saros series {saros}"),"confidence":80,"reasoning":"NASA catalog of eclipses in the same Saros series."}]})
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["dry-run", "refresh"],
        &["decades", "limit", "from", "base", "fixtures", "out"],
    )?;
    let dry = f.contains_key("dry-run");
    let source = Sources::new(&f)?;
    if !dry && offline() {
        return Err("Offline mode requires --dry-run".into());
    }
    let from = f
        .get("from")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or_else(|| Utc::now().date_naive());
    let limit = f
        .get("limit")
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(60usize);
    let mut events = BTreeMap::new();
    for value in f
        .get("decades")
        .map(String::as_str)
        .unwrap_or("2021,2031,2041")
        .split(',')
    {
        let year = value.trim().parse::<i32>()?;
        if !(1001..=9991).contains(&year) || year % 10 != 1 {
            return Err("Expected a starting year such as 2021".into());
        }
        let html = source
            .load(
                &format!("decade-{year}.html"),
                &format!("{NASA}/SEdecade/SEdecade{year}.html"),
                0,
            )
            .await?;
        for e in decade(&html)? {
            if e.date >= from {
                events.insert(e.date, e);
            }
        }
    }
    let base = f
        .get("base")
        .map(String::as_str)
        .unwrap_or("http://localhost:3000")
        .trim_end_matches('/');
    let mut token = None;
    let mut catalogs = BTreeMap::new();
    let mut exported = vec![];
    for e in events.into_values().take(limit) {
        let existing=db.query_opt(r#"SELECT id,coalesce("sourceUrl"=$2,false) AS mine FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND title ~* '\meclipse\M' AND "utcStartDateTime">=$1::date AND "utcStartDateTime"<$1::date+1 ORDER BY mine,id LIMIT 1"#,&[&e.date,&e.path()]).await?;
        if let Some(row) = &existing
            && (!f.contains_key("refresh") || !row.get::<_, bool>(1))
        {
            println!("Skipping existing eclipse {}", e.date);
            continue;
        }
        let html = source
            .load(&format!("path-{}.html", e.date), &e.path(), 0)
            .await
            .unwrap_or_default();
        let point = if let Some(p) = path(&e, &html) {
            p
        } else {
            let year = e.century();
            if let std::collections::btree_map::Entry::Vacant(slot) = catalogs.entry(year) {
                let text = source
                    .load(
                        &format!("catalog-{year}.html"),
                        &format!("{NASA}/SEcat5/SE{year}-{}.html", year + 99),
                        0,
                    )
                    .await?;
                slot.insert(text);
            }
            fallback(&e, &catalogs[&year])
                .ok_or_else(|| format!("Missing coordinates for {}", e.date))?
        };
        if point.lat.abs() > 90. || point.lon.abs() > 180. {
            return Err("Invalid eclipse position".into());
        }
        let url = format!(
            "https://nominatim.openstreetmap.org/reverse?format=jsonv2&addressdetails=1&accept-language=en&lat={}&lon={}&zoom=5",
            point.lat, point.lon
        );
        let place = source
            .load(&format!("place-{}.json", e.date), &url, 1100)
            .await
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
        let pin = body(&e, &point, &place);
        println!("{} {}", e.date, pin["title"]);
        if !dry {
            if token.is_none() {
                let site = url::Url::parse(base)?;
                if site.origin().ascii_serialization() != base
                    || !(site.scheme() == "https"
                        || site.scheme() == "http"
                            && matches!(site.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
                {
                    return Err("Use an HTTPS origin or loopback --base".into());
                }
                let login:Value=source.http.post(format!("{base}/auth/local")).json(&json!({"email":env::var("CURATOR_EMAIL")?,"password":env::var("CURATOR_PASSWORD")?})).send().await?.error_for_status()?.json().await?;
                token = Some(
                    login["token"]
                        .as_str()
                        .ok_or("No session token")?
                        .to_string(),
                );
            }
            let req = if let Some(row) = existing {
                source
                    .http
                    .put(format!("{base}/api/pins/{}", row.get::<_, i32>(0)))
            } else {
                source.http.post(format!("{base}/api/pins"))
            };
            req.bearer_auth(token.as_deref().ok_or("Missing token")?)
                .json(&pin)
                .send()
                .await?
                .error_for_status()?;
        }
        exported.push(pin);
    }
    if let Some(out) = f.get("out") {
        save_json(Path::new(out), &Value::Array(exported))?
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nasa_points() {
        let table = "<table><tr><td>2027 Aug 02</td><td>10:07:00</td><td>Total</td><td>136</td><td>1.1</td><td>6m23s</td><td>N. America <strong>[Total: Egypt, Spain]</strong></td></tr></table>";
        let e = decade(table).unwrap().remove(0);
        assert!(e.path().ends_with("SE2027Aug02Tpath.html"));
        let p=path(&e,"Greatest Eclipse: Time = 10:05:00 Lat = 25 30.3'N Long = 033 11.0'E Path Width = 120 km").unwrap();
        assert_eq!((p.lat, p.lon), (25.505, 33.1833));
        assert_eq!(
            body(&e, &p, &json!({}))["title"],
            "Total Solar Eclipse Crosses Egypt"
        );
        let p = fallback(
            &e,
            "09603 2027 Aug 02 10:07:00 72 535 136 T+ t- 1.0031 1.0095 61S 152W 0",
        )
        .unwrap();
        assert_eq!(p.instant.time().to_string(), "10:05:48");
        assert_eq!(p.lon, -152.);
    }
}
