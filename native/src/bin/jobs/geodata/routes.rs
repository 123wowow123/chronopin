use super::super::remote_admin::Admin;
use super::*;
fn ids(f: &Flags, key: &str) -> Result<Vec<i64>> {
    let mut ids = vec![];
    if let Some(input) = f.get(key) {
        for raw in input.split(',') {
            let id = raw.trim().parse::<i64>()?;
            if id <= 0 || ids.contains(&id) {
                return Err(format!("Invalid or duplicate {key}").into());
            }
            ids.push(id);
        }
    }
    Ok(ids)
}
fn simplify(p: Vec<Point>, tol: f64) -> Vec<Point> {
    if p.len() < 3 {
        return p;
    }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut stack = vec![(0, p.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let [x, y] = p[a];
        let dx = p[b][0] - x;
        let dy = p[b][1] - y;
        let len = dx.hypot(dy);
        let mut worst = tol;
        let mut split = None;
        for (i, &[u, v]) in p.iter().enumerate().take(b).skip(a + 1) {
            let d = if len == 0. {
                (u - x).hypot(v - y)
            } else {
                (dx * (y - v) - (x - u) * dy).abs() / len
            };
            if d > worst {
                split = Some(i);
                worst = d
            }
        }
        if let Some(i) = split {
            keep[i] = true;
            stack.extend([(a, i), (i, b)])
        }
    }
    p.into_iter()
        .zip(keep)
        .filter_map(|(pt, yes)| yes.then_some(pt))
        .collect()
}
fn chain(mut ways: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let mut lines = vec![];
    ways.reverse();
    while let Some(mut path) = ways.pop() {
        loop {
            let Some(index) = ways.iter().rposition(|way| {
                path.first() == way.first()
                    || path.last() == way.first()
                    || path.first() == way.last()
                    || path.last() == way.last()
            }) else {
                break;
            };
            let mut other = ways.remove(index);
            if path.last() != other.first() && path.last() != other.last() {
                path.reverse()
            }
            if path.last() != other.first() {
                other.reverse()
            }
            path.extend(other.into_iter().skip(1));
        }
        lines.push(path)
    }
    lines
}
fn lines(
    mut data: Vec<Vec<Point>>,
    properties: Value,
    source: &str,
    url: Option<&str>,
) -> Result<Value> {
    if data.is_empty() {
        return Err("Missing geometry".into());
    }
    for line in &mut data {
        for coord in line.iter_mut().flatten() {
            *coord = (*coord * 1e6 + 0.5).floor() / 1e6
        }
    }
    let g = if data.len() == 1 {
        json!({"type":"LineString","coordinates":data.pop()})
    } else {
        json!({"type":"MultiLineString","coordinates":data})
    };
    Ok(shape(vec![feature(g, properties)], source, url))
}
fn course(file: &Value, profile: Option<Value>, source: &str, url: Option<&str>) -> Result<Value> {
    if let Some(value) = url {
        https(value)?;
    }
    let pts = points(file)?;
    let mut km = pts
        .windows(2)
        .map(|pair| {
            let [x, y] = pair[1];
            ((x - pair[0][0]) * y.to_radians().cos()).hypot(y - pair[0][1]) * 111.32
        })
        .sum::<f64>();
    let mut props = json!({"kind":"route"});
    if let Some(raw) = profile {
        let profile: Vec<Point> = serde_json::from_value(raw)?;
        if profile.is_empty() || profile[0][0] < 0. || profile.windows(2).any(|p| p[1][0] < p[0][0])
        {
            return Err("Supply an ordered elevation profile".into());
        }
        km = profile.last().unwrap()[0];
        props["profile"] = json!(profile)
    }
    if !(0.0..=1000000.).contains(&km) || km == 0. {
        return Err("Invalid route length".into());
    }
    props["lengthM"] = json!((km * 1000.).round() as u64);
    lines(vec![pts], props, source, url)
}
fn osm(data: &Value, kind: &str, tol: f64) -> Result<Value> {
    if !matches!(kind, "route" | "powerline" | "pipeline") || !tol.is_finite() || tol < 0. {
        return Err("Invalid line type or tolerance".into());
    }
    let elements = data["elements"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("No OSM elements")?;
    let first = &elements[0];
    let ty = required(first, "type")?;
    let id = first["id"].as_u64().ok_or("Missing OSM id")?;
    if !matches!(ty, "relation" | "way") {
        return Err("Invalid OSM type".into());
    }
    let mut ways = vec![];
    for el in elements {
        for m in std::iter::once(el).chain(el["members"].as_array().into_iter().flatten()) {
            if m["type"] != "way" || m["geometry"].is_null() {
                continue;
            }
            let raw = Value::Array(
                m["geometry"]
                    .as_array()
                    .ok_or("Invalid OSM geometry")?
                    .iter()
                    .map(|p| json!([p["lon"], p["lat"]]))
                    .collect(),
            );
            let pts = points(&raw)?;
            ways.push(if kind == "route" {
                pts
            } else {
                simplify(pts, tol)
            })
        }
    }
    if kind == "route" {
        ways = chain(ways)
    }
    lines(
        ways,
        json!({"kind":kind}),
        "OpenStreetMap",
        Some(&format!("https://www.openstreetmap.org/{ty}/{id}")),
    )
}
async fn overpass(query: &str) -> Result<Value> {
    online()?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(200))
        .user_agent("chronopin-routes/1.0")
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let query = format!("[out:json][timeout:180];({query});out geom;");
    for n in 1..=3 {
        let res = client
            .post("https://overpass-api.de/api/interpreter")
            .form(&[("data", &query)])
            .send()
            .await
            .and_then(|r| r.error_for_status());
        match res {
            Ok(mut response) => {
                let mut data = vec![];
                while let Some(bytes) = response.chunk().await? {
                    if data.len() + bytes.len() > 64 * 1024 * 1024 {
                        return Err("Overpass response too large".into());
                    }
                    data.extend_from_slice(&bytes)
                }
                return Ok(serde_json::from_slice(&data)?);
            }
            Err(e) if n == 3 => return Err(e.into()),
            Err(_) => tokio::time::sleep(std::time::Duration::from_secs(n * 5)).await,
        }
    }
    Err("Overpass failed".into())
}
fn distance([a, b]: Point, [x, y]: Point) -> f64 {
    let h = ((b - y).to_radians() / 2.).sin().powi(2)
        + b.to_radians().cos() * y.to_radians().cos() * ((a - x).to_radians() / 2.).sin().powi(2);
    12742. * h.sqrt().min(1.).asin()
}
pub(super) const RACES: &str = r#"SELECT DISTINCT p.id,p.title::text,ST_X(p.location::geometry),ST_Y(p.location::geometry)
 FROM "Pin" p JOIN "PinTag" t ON t."pinId"=p.id AND t.name IN ('Formula 1','Grand Prix')
 WHERE p."utcDeletedDateTime" IS NULL AND p.location IS NOT NULL AND p.title ~* '(grand prix|\mf1\M|formula|sprint)'
 AND NOT EXISTS(SELECT FROM "PinSiteShape" s WHERE s."pinId"=p.id AND (NOT $1::boolean OR s.source<>'f1-circuits (OpenStreetMap)')) ORDER BY p.id"#;
async fn circuits(db: &Client, root: &Path, f: &Flags) -> Result<Vec<Change>> {
    let path = root.join(".scrape/routes/f1-circuits.geojson");
    let data = if let Some(file) = f.get("file") {
        read(file)?
    } else if path.exists() {
        read(path)?
    } else {
        fetch("https://raw.githubusercontent.com/bacinger/f1-circuits/master/f1-circuits.geojson")
            .await?
    };
    let mut tracks = vec![];
    for row in data["features"].as_array().ok_or("Missing circuits")? {
        let p = &row["properties"];
        let mut props = json!({"kind":"route"});
        for (from, to) in [
            ("length", "lengthM"),
            ("altitude", "altitudeM"),
            ("opened", "opened"),
            ("firstgp", "firstGp"),
        ] {
            if !p[from].is_null() {
                props[to] = p[from].clone()
            }
        }
        tracks.push((points(&row["geometry"]["coordinates"])?, props));
    }
    if tracks.is_empty() {
        return Err("No circuits found".into());
    }
    let mut changes = vec![];
    for row in db.query(RACES, &[&f.contains_key("refresh")]).await? {
        let id = row.get(0);
        let pin = [row.get(2), row.get(3)];
        let best = tracks
            .iter()
            .map(|(pts, p)| {
                (
                    pts,
                    p,
                    pts.iter()
                        .map(|q| distance(pin, *q))
                        .fold(f64::INFINITY, f64::min),
                )
            })
            .filter(|(_, _, d)| *d <= 1.5)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((pts, p, _)) = best {
            changes.push(Change {
                id,
                title: Some(row.get(1)),
                shape: lines(
                    vec![pts.clone()],
                    p.clone(),
                    "f1-circuits (OpenStreetMap)",
                    Some("https://github.com/bacinger/f1-circuits"),
                )?,
                merge: false,
            })
        } else {
            eprintln!("Unmatched circuit for pin {id}")
        }
    }
    Ok(changes)
}
pub(super) async fn load(db: &Client, root: &Path, cmd: &str, f: &Flags) -> Result<Vec<Change>> {
    if cmd == "routes:race-circuits" {
        return circuits(db, root, f).await;
    }
    let pins = ids(f, "pins")?;
    if pins.is_empty() {
        return Err("Provide --pins".into());
    }
    let shape = if cmd == "routes:course-line" {
        course(
            &read(arg(f, "file")?)?,
            f.get("profile").map(read).transpose()?,
            arg(f, "source")?,
            f.get("url").map(String::as_str),
        )?
    } else {
        let route = cmd == "routes:osm-route";
        let kind = if route { "route" } else { arg(f, "kind")? };
        if !route && !matches!(kind, "pipeline" | "powerline") {
            return Err("Use --kind pipeline or powerline".into());
        }
        let data = if let Some(file) = f.get("file") {
            read(file)?
        } else {
            let mut query = String::new();
            for key in ["relation", "way"] {
                for id in ids(f, key)? {
                    query.push_str(&format!("{key}({id});"))
                }
            }
            if query.is_empty() {
                return Err("Provide --relation, --way or --file".into());
            }
            overpass(&query).await?
        };
        osm(
            &data,
            kind,
            f.get("tol")
                .map(|s| s.parse())
                .transpose()?
                .unwrap_or(0.0005),
        )?
    };
    pins.into_iter()
        .map(|id| {
            Ok(Change {
                id: i32::try_from(id)?,
                title: None,
                shape: shape.clone(),
                merge: cmd == "routes:osm-line",
            })
        })
        .collect()
}
pub(super) const EXPORT: &str = r#"SELECT p.id,p."sourceUrl"::text,jsonb_build_object('geojson',s.geojson,'source',s.source,'sourceUrl',s."sourceUrl")
 FROM "PinSiteShape" s JOIN "Pin" p ON p.id=s."pinId" WHERE p."utcDeletedDateTime" IS NULL AND jsonb_path_exists(s.geojson,'$.features[*] ? (@.properties.kind == "route")') ORDER BY p.id"#;
pub(super) async fn transfer(db: &Client, f: &Flags, write: bool) -> Result<()> {
    let admin = if write {
        Some(Admin::new(
            arg(f, "base")?,
            f.get("token-file").map(fs::read_to_string).transpose()?,
        )?)
    } else {
        None
    };
    let mut out = vec![];
    let mut issues = vec![];
    let mut seen = BTreeSet::new();
    for row in db.query(EXPORT, &[]).await? {
        let id: i32 = row.get(0);
        let Some(url) = row.get::<_, Option<String>>(1).filter(|s| !s.is_empty()) else {
            issues.push(id);
            continue;
        };
        let mut shape: Value = row.get(2);
        if let Some(admin) = &admin {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("sourceUrl", &url)
                .finish();
            let result = admin
                .call(
                    "GET",
                    &format!("/api/admin/db/Pin?{query}&utcDeletedDateTime.null=true&limit=2"),
                    None,
                )
                .await?;
            let rows = result["rows"].as_array().ok_or("Missing rows")?;
            if rows.len() != 1 {
                issues.push(id);
                continue;
            }
            let remote = rows[0]["id"].as_i64().ok_or("Missing remote id")?;
            if !seen.insert(remote) {
                return Err("Ambiguous local pin mapping".into());
            }
            shape["pinId"] = json!(remote);
        } else {
            shape["localPinId"] = json!(id);
            shape["pinSourceUrl"] = json!(url);
        }
        out.push(shape);
    }
    if let Some(file) = f.get("out") {
        save(file, &json!(out))?
    }
    if let Some(admin) = admin {
        for batch in out.chunks(25) {
            admin
                .call(
                    "POST",
                    "/api/admin/db/PinSiteShape?upsert=1",
                    Some(&json!(batch)),
                )
                .await?;
        }
    }
    println!("{} routes; skipped pins {issues:?}", out.len());
    if !issues.is_empty() {
        return Err("Some routes lacked an unambiguous source URL".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ways_and_gaps() {
        let pts = chain(vec![
            vec![[0., 0.], [1., 0.]],
            vec![[2., 0.], [1., 0.]],
            vec![[3., 0.], [4., 0.]],
        ]);
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].len(), 3);
        assert_eq!(pts[0][2], [2., 0.]);
        assert_eq!(simplify(pts[0].clone(), 0.01).len(), 2);
        assert!(distance([0., 0.], [0.01, 0.]) < 1.5);
        assert!(distance([0., 0.], [0.02, 0.]) > 1.5);
    }
    #[test]
    fn course_profile() {
        let pts = json!([[1, 2], [2, 3]]);
        let shape = course(&pts, Some(json!([[0, 22], [42.195, 30]])), "Marathon", None).unwrap();
        assert_eq!(
            shape["geojson"]["features"][0]["properties"]["lengthM"],
            42195
        );
        assert!(course(&pts, Some(json!([[1, 0], [0, 2]])), "Marathon", None).is_err());
        assert!(points(&json!([[0, 0], [1, 95]])).is_err());
    }
}
