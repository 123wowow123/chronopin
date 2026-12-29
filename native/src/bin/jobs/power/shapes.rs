use super::*;
use unicode_normalization::UnicodeNormalization;
pub(super) type Point = [f64; 2];
pub(super) fn point(v: &V) -> Option<Point> {
    let [x, y] = if v.is_array() {
        [number(&v[0])?, number(&v[1])?]
    } else {
        [number(&v["lon"])?, number(&v["lat"])?]
    };
    (x.abs() <= 180. && y.abs() <= 90.).then_some([x, y])
}
fn words(s: &str) -> Vec<String> {
    s.nfkd()
        .collect::<String>()
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub(super) fn km([x, y]: Point, [a, b]: Point) -> f64 {
    let h = ((y - b).to_radians() / 2.).sin().powi(2)
        + y.to_radians().cos() * b.to_radians().cos() * ((x - a).to_radians() / 2.).sin().powi(2);
    12742. * h.sqrt().min(1.).asin()
}
fn plausible(title: &str, name: &str, d: f64, epoch: bool) -> bool {
    if d <= 0.5 {
        return true;
    }
    let t = words(title);
    let w = words(name)
        .into_iter()
        .filter(|s| {
            !matches!(
                s.as_str(),
                "data" | "center" | "centre" | "campus" | "the" | "and" | "of" | "in"
            )
        })
        .collect::<Vec<_>>();
    if w.is_empty() || epoch && !t.contains(&w[0]) {
        return false;
    }
    let numeric = |s: &String| s.bytes().all(|b| b.is_ascii_digit());
    if w.iter().any(|s| numeric(s) && !t.contains(s))
        && t.iter().any(|s| numeric(s) && !w.contains(s))
    {
        return false;
    }
    w.iter().filter(|s| t.contains(s)).count() * 2 >= w.len()
}
pub(super) fn assign(pins: &[V], sources: &[V], epoch: bool) -> BTreeMap<usize, usize> {
    let mut pairs = vec![];
    for (i, p) in pins.iter().enumerate() {
        let url = txt(p, "sourceUrl");
        let note = txt(p, "note");
        for (j, s) in sources.iter().enumerate() {
            let id = s["id"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| s["id"].to_string());
            let exact = !s["id"].is_null()
                && !id.is_empty()
                && if epoch {
                    url == format!("{EPOCH}#{}", slug(&id))
                        || note.contains(&format!("({id})"))
                        || note.ends_with(&format!(": {id}"))
                } else {
                    note.split_once("Tracker #").is_some_and(|(_, rest)| {
                        rest.split(|c: char| !c.is_ascii_digit()).next() == Some(&id)
                    })
                };
            if exact {
                pairs.push((-1., i, j));
                continue;
            }
            let Some(a) = point(p) else { continue };
            let Some(b) = point(if epoch { &s["lngLat"] } else { s }) else {
                continue;
            };
            let d = km(a, b);
            let name = if epoch {
                s["title"].as_str().unwrap_or(&id)
            } else {
                txt(s, "name")
            };
            if d <= 3. && plausible(txt(p, "title"), name, d, epoch) {
                pairs.push((d, i, j))
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = HashSet::new();
    let mut out = BTreeMap::new();
    for (_, i, j) in pairs {
        if !out.contains_key(&i) && used.insert(j) {
            out.insert(i, j);
        }
    }
    out
}
fn same(title: &str, name: &str) -> bool {
    let w=words(name).into_iter().filter(|s|!"power plant station solar farm park nuclear generating generation hydro hydroelectric dam energy project the of and unit units phase facility center centre llc inc csg lp".split_whitespace().any(|a|a==s)).collect::<Vec<_>>();
    let t = words(title);
    !w.is_empty()
        && 5 * w.iter().filter(|s| t.contains(s)).count() >= 3 * w.len()
        && w.iter()
            .all(|s| s.len() > 1 && !s.bytes().all(|b| b.is_ascii_digit()) || t.contains(s))
}
fn line(coords: &V, ring: bool) -> Option<V> {
    let rows = coords.as_array()?;
    let pts = rows
        .iter()
        .map(|p| Some(point(p)?.map(|n| (n * 1e6).round() / 1e6)))
        .collect::<Option<Vec<_>>>()?;
    (if ring {
        pts.len() >= 4 && pts.first() == pts.last()
    } else {
        pts.len() >= 2
    })
    .then(|| json!(pts))
}
fn polygon(v: &V) -> Option<V> {
    let a = v.as_array()?;
    if a.is_empty() {
        return None;
    }
    Some(V::Array(
        a.iter()
            .map(|r| line(r, true))
            .collect::<Option<Vec<_>>>()?,
    ))
}
fn feature(kind: &str, g: &V) -> Option<V> {
    let points = &g["coordinates"];
    let c = match txt(g, "type") {
        "Polygon" => polygon(points)?,
        "MultiPolygon" if !items(points).is_empty() => V::Array(
            items(points)
                .iter()
                .map(polygon)
                .collect::<Option<Vec<_>>>()?,
        ),
        "LineString" => line(points, false)?,
        _ => return None,
    };
    Some(
        json!({"type":"Feature","geometry":{"type":g["type"],"coordinates":c},"properties":{"kind":kind}}),
    )
}
fn inside([x, y]: Point, ring: &[Point]) -> bool {
    ring.windows(2)
        .filter(|p| {
            let [[ax, ay], [bx, by]] = [p[0], p[1]];
            (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax
        })
        .count()
        % 2
        == 1
}
fn rings(el: &V) -> Vec<Vec<Point>> {
    std::iter::once(el)
        .chain(
            items(&el["members"])
                .iter()
                .filter(|m| m["role"] == "outer"),
        )
        .filter_map(|m| {
            items(&m["geometry"])
                .iter()
                .map(point)
                .collect::<Option<Vec<_>>>()
        })
        .filter(|r| r.len() >= 4 && r.first() == r.last())
        .collect()
}
fn plant(p: &V, data: &V) -> Option<V> {
    let fuel = match txt(p, "tag").to_lowercase().as_str() {
        "solar" => "solar",
        "nuclear" => "nuclear",
        "hydropower" => "hydro",
        _ => return None,
    };
    let loc = point(p)?;
    let mut candidates = vec![];
    for e in items(&data["elements"]) {
        let tags = &e["tags"];
        let power = txt(tags, "power");
        if !matches!(power, "plant" | "generator")
            || !txt(tags, &format!("{power}:source"))
                .split(';')
                .any(|s| s == fuel)
            || !same(txt(p, "title"), txt(tags, "name"))
        {
            continue;
        }
        let rs = rings(e);
        let d = if rs.iter().any(|r| inside(loc, r)) {
            0.
        } else {
            rs.iter()
                .flatten()
                .map(|pt| km(*pt, loc))
                .fold(f64::INFINITY, f64::min)
        };
        if d <= 1. {
            candidates.push((e, rs, d))
        }
    }
    let chosen = candidates
        .iter()
        .filter(|(e, _, _)| e["tags"]["power"] == "plant")
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    let mut features = vec![];
    for (e, r, _) in std::iter::once(chosen).chain(candidates.iter().filter(|(e, r, _)| {
        e["tags"]["power"] == "generator"
            && r.iter()
                .flatten()
                .any(|p| chosen.1.iter().any(|outline| inside(*p, outline)))
    })) {
        let g = if r.len() == 1 {
            json!({"type":"Polygon","coordinates":r})
        } else {
            json!({"type":"MultiPolygon","coordinates":r.iter().map(|a|[a]).collect::<Vec<_>>()})
        };
        features.push(feature(
            if e["tags"]["power"] == "plant" {
                "site"
            } else {
                "power"
            },
            &g,
        )?);
    }
    let kind = txt(chosen.0, "type");
    if !matches!(kind, "way" | "relation") {
        return None;
    }
    let id = chosen.0["id"].as_u64()?;
    Some(
        json!({"geojson":{"type":"FeatureCollection","features":features},"source":"OpenStreetMap","sourceUrl":format!("https://www.openstreetmap.org/{kind}/{id}")}),
    )
}
fn epoch_features(s: &V) -> Vec<V> {
    items(&s["shapes"]["features"])
        .iter()
        .filter_map(|f| {
            feature(
                match txt(&f["properties"], "type").to_ascii_lowercase().as_str() {
                    "building" => "building",
                    "cooling" => "cooling",
                    "backup generator" => "generator",
                    "power substation" => "substation",
                    "power generator" => "power",
                    _ => return None,
                },
                &f["geometry"],
            )
        })
        .collect()
}
fn tracker_features(s: &V) -> Vec<V> {
    let mut f = items(&s["sites"])
        .iter()
        .filter_map(|t| feature("site", &t["geojson"]))
        .collect::<Vec<_>>();
    if f.is_empty()
        && let Some(g) = feature("site", &s["geojson"])
    {
        f.push(g)
    }
    f
}
const SHAPE: &str = r#"INSERT INTO "PinSiteShape"("pinId",geojson,source,"sourceUrl","checkedAt") VALUES($1,$2,$3,$4,now())
 ON CONFLICT("pinId") DO UPDATE SET geojson=excluded.geojson,source=excluded.source,"sourceUrl"=excluded."sourceUrl","checkedAt"=now()
 WHERE "PinSiteShape".geojson=$5::jsonb"#;
async fn save(tx: &Transaction<'_>, id: i32, mut shape: V, apply: bool) -> Result<Option<V>> {
    let old = tx
        .query_opt(
            r#"SELECT geojson,source,"sourceUrl" FROM "PinSiteShape" WHERE "pinId"=$1"#,
            &[&id],
        )
        .await?;
    let prior = old.as_ref().map(|r| r.get::<_, V>(0));
    if let (Some(row), Some(geo)) = (&old, &prior) {
        let name = row.get::<_, &str>(1);
        if shape["source"] == "OpenStreetMap" || name == "OpenStreetMap" {
            return Ok(None);
        }
        let keep = items(&geo["features"])
            .iter()
            .filter(|f| {
                matches!(
                    txt(&f["properties"], "kind"),
                    "route" | "pipeline" | "powerline" | "wildfire" | "district"
                )
            })
            .cloned()
            .collect::<Vec<_>>();
        if !keep.is_empty() {
            shape["geojson"]["features"]
                .as_array_mut()
                .unwrap()
                .extend(keep);
            if !name.contains(txt(&shape, "source")) {
                shape["source"] = format!("{name} + {}", txt(&shape, "source")).into()
            } else {
                shape["source"] = name.into()
            }
            if let Some(url) = row.get::<_, Option<&str>>(2) {
                shape["sourceUrl"] = url.into()
            }
        } else if !matches!(
            name,
            "Epoch AI" | "Data Center Tracker" | "Data Center Tracker + Epoch AI"
        ) {
            return Ok(None);
        }
        if shape["geojson"] == *geo {
            return Ok(None);
        }
    }
    if apply
        && tx
            .execute(
                SHAPE,
                &[
                    &id,
                    &shape["geojson"],
                    &txt(&shape, "source"),
                    &shape["sourceUrl"].as_str(),
                    &prior,
                ],
            )
            .await?
            != 1
    {
        return Err("Concurrent shape edit".into());
    }
    Ok(Some(json!({"id":id,"value":shape})))
}
pub(super) async fn run(
    tx: &Transaction<'_>,
    dir: &Path,
    cmd: &str,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let mut results = vec![];
    if cmd == "power:plant-shapes" {
        if !dir.is_dir() {
            return Err("Missing plant shape directory".into());
        }
        let tags = f
            .get("tags")
            .map_or("solar,nuclear,hydropower", String::as_str)
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .collect::<Vec<_>>();
        if !tags
            .iter()
            .all(|s| matches!(s.as_str(), "solar" | "nuclear" | "hydropower"))
        {
            return Err("Unknown plant tag".into());
        }
        let limit = f
            .get("limit")
            .map(|n| n.parse::<u32>())
            .transpose()?
            .unwrap_or(u32::MAX) as i64;
        for r in tx.query(r#"SELECT DISTINCT ON(p.id) p.id,jsonb_build_object('title',p.title,'tag',t.name,'lat',ST_Y(p.location::geometry),'lon',ST_X(p.location::geometry))
 FROM "Pin" p JOIN "PinTag" t ON p.id=t."pinId" AND lower(t.name::text)=ANY($1::text[]) WHERE p."utcDeletedDateTime" IS NULL AND p.location IS NOT NULL AND (cardinality($2::int[])=0 OR p.id=ANY($2)) AND NOT EXISTS(SELECT FROM "PinSiteShape" WHERE "pinId"=p.id) ORDER BY p.id,t.name LIMIT $3"#,&[&tags,&selected,&limit]).await?{
 let id:i32=r.get(0);let path=dir.join(format!("{id}.json"));if !path.is_file(){continue}
 let data=read(&path)?;
 let shape=if data["source"]=="OpenStreetMap"{
 let features=items(&data["geojson"]["features"]);
 if data["geojson"]["type"]!="FeatureCollection"||features.is_empty()||features.iter().any(|v|!matches!(txt(&v["properties"],"kind"),"power"|"site")||feature("",&v["geometry"]).is_none()){return Err(format!("Invalid shape for {id}").into())}
 Some(data)
 }else if !f.contains_key("restore"){plant(&r.get::<_,V>(1),&data)}else{None};
 if let Some(v)=shape&&let Some(result)=save(tx,id,v,apply).await?{results.push(result)}
 }
    } else {
        let (mut epoch, mut tracker) = load_sites(dir)?;
        epoch.retain(|e| !epoch_features(e).is_empty());
        tracker.retain(|t| !tracker_features(t).is_empty());
        let pins = pins(tx, &[], true).await?;
        let e = assign(&pins, &epoch, true);
        let t = assign(&pins, &tracker, false);
        for (i, p) in pins.iter().enumerate() {
            let id = ident(&p["id"])?;
            if !selected.is_empty() && !selected.contains(&id) {
                continue;
            }
            let mut source = vec![];
            let mut features = vec![];
            let mut url = EPOCH.to_owned();
            if let Some(j) = t.get(&i) {
                source.push("Data Center Tracker");
                features.extend(tracker_features(&tracker[*j]));
                url = tracker_url(&tracker[*j]);
            }
            if let Some(j) = e.get(&i) {
                source.push("Epoch AI");
                features.extend(epoch_features(&epoch[*j]));
            }
            if features.is_empty() {
                continue;
            }
            let value = json!({"geojson":{"type":"FeatureCollection","features":features},"source":source.join(" + "),"sourceUrl":url});
            if let Some(change) = save(tx, id, value, apply).await? {
                results.push(change)
            }
        }
    }
    Ok(results)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn match_prefers_handle_then_proximity() {
        let pins =
            json!([{"lat":0,"lon":0,"sourceUrl":format!("{EPOCH}#beta")},{"lat":0,"lon":0.001}]);
        let rows = json!([{"id":"alpha","lngLat":[0,0]},{"id":"Beta","lngLat":[0.001,0]}]);
        assert_eq!(
            assign(items(&pins), items(&rows), true),
            BTreeMap::from([(0, 1), (1, 0)])
        );
        assert!(!plausible("Operator Site 2", "Operator Site 1", 1., true));
        assert!(!same("Sizewell B Nuclear", "Sizewell C"));
    }
    #[test]
    fn osm_geometry() {
        let p = json!({"tag":"Nuclear","title":"Sizewell B","lat":0,"lon":0});
        let ring = json!([{"lon":-1,"lat":-1},{"lon":1,"lat":-1},{"lon":1,"lat":1},{"lon":-1,"lat":1},{"lon":-1,"lat":-1}]);
        let data = json!({"elements":[{"type":"way","id":1,"tags":{"power":"plant","plant:source":"nuclear","name":"Sizewell B"},"geometry":ring},{"type":"way","id":2,"tags":{"power":"generator","generator:source":"nuclear","name":"Sizewell B"},"geometry":ring}]});
        assert_eq!(
            plant(&p, &data).unwrap()["sourceUrl"],
            "https://www.openstreetmap.org/way/1"
        );
        assert!(
            feature(
                "site",
                &json!({"type":"Polygon","coordinates":[[[0,0],[2,2],[0,2],[190,2]]]})
            )
            .is_none()
        );
    }
}
