use super::*;
fn observation(raw: &str) -> bool {
    if !raw.is_ascii() || raw.starts_with("0000") {
        return false;
    }
    let date = match raw.len() {
        4 => format!("{raw}-01-01"),
        7 => format!("{raw}-01"),
        10 => raw.into(),
        20 | 24 if raw.ends_with('Z') && raw.as_bytes()[10] == b'T' => {
            return chrono::DateTime::parse_from_rfc3339(raw).is_ok();
        }
        _ => return false,
    };
    date.parse::<chrono::NaiveDate>()
        .is_ok_and(|d| d.to_string() == date)
}
fn ring(v: &Value) -> Result<()> {
    let pts = points(v)?;
    let mut unique = Vec::new();
    for p in &pts {
        if !unique.contains(p) {
            unique.push(*p)
        }
        if unique.len() == 3 {
            break;
        }
    }
    if pts.len() < 4 || pts.first() != pts.last() || unique.len() < 3 {
        return Err("Expected a closed polygon with three distinct vertices".into());
    }
    Ok(())
}
fn nonempty(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .filter(|a| !a.is_empty())
        .map(Vec::as_slice)
        .ok_or_else(|| "Empty polygon or feature set".into())
}
fn polygon(v: &Value) -> Result<()> {
    for item in nonempty(v)? {
        ring(item)?
    }
    Ok(())
}
pub(super) fn validate(g: &Value) -> Result<()> {
    match text(g, "type") {
        "Polygon" => polygon(&g["coordinates"]),
        "MultiPolygon" => {
            for item in nonempty(&g["coordinates"])? {
                polygon(item)?
            }
            Ok(())
        }
        _ => Err("Expected Polygon or MultiPolygon".into()),
    }
}
fn credit(kind: &str, row: &Value) -> Result<Value> {
    let source = required(row, "source")?;
    let url = required(row, "sourceUrl")?;
    https(url)?;
    let name = required(row, "name")?;
    let mut props = json!({"kind":kind,"name":name,"source":source,"sourceUrl":url});
    match kind {
        "wildfire" => {
            let date = required(row, "observedAt")?;
            if !observation(date) {
                return Err("Expected ISO observation date or UTC timestamp".into());
            }
            props["observedAt"] = json!(date);
        }
        "district" => props["vintage"] = json!(required(row, "vintage")?),
        _ => return Err("Expected wildfire or district".into()),
    }
    Ok(props)
}
fn prepare(data: &Value, entry: &Value) -> Result<Value> {
    let kind = required(entry, "kind")?;
    let default = credit(kind, entry)?;
    if data["exceededTransferLimit"] == true
        || (!data["crs"].is_null()
            && (data["crs"]["type"] != "name"
                || !matches!(
                    text(&data["crs"]["properties"], "name"),
                    "EPSG:4326" | "urn:ogc:def:crs:OGC:1.3:CRS84" | "urn:ogc:def:crs:EPSG::4326"
                )))
    {
        return Err("Expected complete WGS84 data".into());
    }
    let raw = match text(data, "type") {
        "FeatureCollection" => nonempty(&data["features"])?,
        "Feature" if entry["match"].is_null() => std::slice::from_ref(data),
        _ => return Err("Expected FeatureCollection or Feature".into()),
    };
    let mut features = vec![];
    for row in raw {
        if !entry["match"].is_null() {
            let key = required(&entry["match"], "field")?;
            let value = &entry["match"]["value"];
            if !value.is_number() && !value.is_string() {
                return Err("Invalid match value".into());
            }
            if &row["properties"][key] != value {
                continue;
            }
        }
        if row["type"] != "Feature" {
            return Err("Expected Feature".into());
        }
        let g = &row["geometry"];
        validate(g)?;
        let props = if entry["preserveFeatureCredits"] == true {
            credit(kind, &row["properties"])?
        } else {
            default.clone()
        };
        features.push(feature(
            json!({"type":g["type"],"coordinates":g["coordinates"]}),
            props,
        ));
    }
    if features.is_empty() {
        return Err("No matching polygons".into());
    }
    Ok(shape(
        features,
        text(&default, "source"),
        default["sourceUrl"].as_str(),
    ))
}
fn redraws(v: &Value) -> Result<Value> {
    let mut ids = BTreeSet::new();
    let mut out = vec![];
    for row in v.as_array().ok_or("Expected redraw list")? {
        let id = required(row, "id")?;
        if id.len() > 80
            || !id
                .bytes()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-')
            || !ids.insert(id)
        {
            return Err("Duplicate or invalid redraw id".into());
        }
        let mut redraw = json!({"id":id,"name":required(row,"name")?});
        for key in ["before", "after"] {
            let plan = &row[key];
            let status = required(plan, "status")?;
            if !matches!(status, "inEffect" | "superseded" | "proposed" | "blocked") {
                return Err("Invalid redraw status".into());
            }
            let mut entry = plan.clone();
            entry["kind"] = json!("district");
            entry["name"] = json!(required(plan, "label")?);
            let mut doc = prepare(
                &json!({"type":"FeatureCollection","features":plan["features"]}),
                &entry,
            )?;
            redraw[key] = json!({"label":entry["name"],"status":status,"vintage":required(plan,"vintage")?,"source":doc["source"],"sourceUrl":doc["sourceUrl"],"features":doc["geojson"]["features"].take()});
        }
        out.push(redraw);
    }
    Ok(Value::Array(out))
}
pub(super) async fn load(f: &Flags) -> Result<Vec<Change>> {
    let manifest = read(arg(f, "manifest")?)?;
    let mut seen = BTreeSet::new();
    let mut changes = vec![];
    for entry in nonempty(&manifest)? {
        let id = entry["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or("Missing pin id")?;
        required(entry, "pinTitle")?;
        let kind = required(entry, "kind")?;
        if !matches!(kind, "district" | "wildfire") || !seen.insert((id, kind)) {
            return Err("Duplicate or invalid boundary target".into());
        }
        let data = match (entry["file"].as_str(), entry["url"].as_str()) {
            (Some(path), None) => read(path)?,
            (None, Some(url)) => {
                if let Some(dir) = f.get("fixtures") {
                    read(Path::new(dir).join(format!("{id}-{kind}.json")))?
                } else {
                    fetch(url).await?
                }
            }
            _ => return Err("Choose one of file and url".into()),
        };
        let mut shape = prepare(&data, entry)?;
        if let Some(path) = entry["redrawFile"].as_str() {
            if kind != "district" {
                return Err("Only district plans support redraws".into());
            }
            shape["geojson"]["districtRedraws"] = redraws(&read(path)?)?
        }
        changes.push(Change {
            id,
            title: entry["pinTitle"].as_str().map(String::from),
            shape,
            merge: true,
        });
    }
    Ok(changes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        for s in ["2026", "2028-02", "2028-02-29", "2028-02-29T10:00:30.000Z"] {
            assert!(observation(s))
        }
        for s in ["2026-02-29", "2028-13", "0000", "2028-02-29T10:00:30+02:00"] {
            assert!(!observation(s))
        }
    }
    #[test]
    fn polygons() {
        let feature = json!({"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[1,2],[3,4],[2,4],[1,2]]]},"properties":{"id":1}});
        let mut data = json!({"type":"FeatureCollection","features":[feature]});
        let mut entry = json!({"kind":"district","source":"Registrar","sourceUrl":"https://example.org/report","name":"Example","vintage":"2025","match":{"field":"id","value":1}});
        let result = prepare(&data, &entry).unwrap();
        assert_eq!(
            result["geojson"]["features"][0]["properties"]["name"],
            "Example"
        );
        entry["match"]["value"] = json!("1");
        assert!(prepare(&data, &entry).is_err());
        entry["match"] = Value::Null;
        data["exceededTransferLimit"] = json!(true);
        assert!(prepare(&data, &entry).is_err());
        assert!(ring(&json!([[1, 2], [3, 4], [1, 2], [3, 4], [1, 2]])).is_err());
        assert!(ring(&json!([[1, 2], [3, 4], [2, 4], [1, 3]])).is_err());
        assert!(ring(&json!([[1, 92], [3, 4], [2, 4], [1, 92]])).is_err());
    }
}
