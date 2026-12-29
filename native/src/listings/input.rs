use super::*;
use chrono::Datelike;
use std::sync::LazyLock;
static FIELDS: LazyLock<V> =
    LazyLock::new(|| serde_json::from_str(include_str!("fields.json")).unwrap());
pub(super) fn check(kind: &str, body: &V, user: i32) -> std::result::Result<V, V> {
    let fail = |field: &str, code: &str| json!({"field":field,"code":code,"message":format!("{field} is {code}")});
    let fields = FIELDS[kind]
        .as_array()
        .ok_or_else(|| fail("kind", "invalid"))?;
    let mut title = body["title"].as_str().unwrap_or("").trim().to_owned();
    let desc = body["description"].as_str().unwrap_or("").trim();
    if matches!(kind, "item" | "job") && title.is_empty() {
        return Err(fail("title", "required"));
    }
    if title.encode_utf16().count() > 150 {
        return Err(fail("title", "tooLong"));
    }
    let price = body["price"]
        .as_f64()
        .or_else(|| body["price"].as_str()?.parse().ok())
        .filter(|n| (0.0..=1e9).contains(n))
        .ok_or_else(|| {
            fail(
                "price",
                if body["price"].is_null() {
                    "required"
                } else {
                    "invalid"
                },
            )
        })?;
    if kind == "job" && desc.is_empty() {
        return Err(fail("description", "required"));
    }
    if desc.encode_utf16().count() > 5000 {
        return Err(fail("description", "tooLong"));
    }
    let mut data = json!({});
    for rule in fields {
        let k = rule["name"].as_str().unwrap();
        let mut v = body["details"][k].clone();
        if let Some(s) = v.as_str() {
            v = json!(s.trim())
        }
        if v.is_null() || v == "" || v == false || v.as_array().is_some_and(Vec::is_empty) {
            if rule["required"] == true {
                return Err(fail(k, "required"));
            }
            continue;
        }
        let valid = match rule["type"].as_str().unwrap() {
            "text" => v.as_str().is_some_and(|s| {
                s.encode_utf16().count() <= rule["max"].as_u64().unwrap() as usize
                    && (!s.contains('\0'))
                    && (k != "vin"
                        || regex::Regex::new("(?i)^[A-HJ-NPR-Z0-9]{17}$")
                            .unwrap()
                            .is_match(s))
            }),
            "select" => rule["options"].as_array().unwrap().contains(&v),
            "multi" => v.as_array().is_some_and(|a| {
                a.iter()
                    .all(|e| rule["options"].as_array().unwrap().contains(e))
            }),
            "number" => v.as_f64().is_some_and(|n| {
                n >= rule["min"].as_f64().unwrap()
                    && n <= rule["max"]
                        .as_f64()
                        .unwrap_or((chrono::Utc::now().year() + 1) as f64)
                    && n % rule["step"].as_f64().unwrap_or(1.) == 0.
            }),
            "bool" => v.is_boolean(),
            _ => false,
        };
        if !valid {
            return Err(fail(k, "invalid"));
        }
        if k == "vin" {
            v = json!(v.as_str().unwrap().to_ascii_uppercase())
        }
        if let Some(items) = v.as_array_mut() {
            let mut seen = std::collections::HashSet::new();
            items.retain(|v| seen.insert(v.clone()));
        }
        data[k] = v;
    }
    if data["maxPay"].as_f64().is_some_and(|n| n < price) {
        return Err(fail("maxPay", "invalid"));
    }
    if kind == "vehicle" {
        title = format!(
            "{} {} {}",
            data["year"],
            data["make"].as_str().unwrap(),
            data["model"].as_str().unwrap()
        )
    }
    if kind == "home" {
        title = format!(
            "{} bed {} bath {}",
            data["bedrooms"],
            data["bathrooms"],
            data["propertyType"].as_str().unwrap()
        )
    }
    let mut photos = Vec::new();
    let prefix = format!("listing/{user}-");
    let own = |s: &str| {
        s.starts_with(&prefix)
            && !s.contains("..")
            && !s[prefix.len()..].contains(['/', '\\', '%', '?', '#'])
            && s.len() < 256
    };
    for name in body["photos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
    {
        if !own(name) {
            return Err(fail("photos", "invalid"));
        }
        if !photos.contains(&name) {
            photos.push(name)
        }
    }
    let video = body["video"].as_str().filter(|s| !s.is_empty());
    if video.is_some_and(|s| kind == "job" || !own(s)) {
        return Err(fail("video", "invalid"));
    }
    if kind != "job" && photos.is_empty() && video.is_none() {
        return Err(fail("photos", "required"));
    }
    if photos.len()
        > match kind {
            "item" => 10,
            "home" => 50,
            "job" => 1,
            _ => 20,
        }
    {
        return Err(fail("photos", "tooMany"));
    }
    let loc = &body["location"];
    if loc.is_null() {
        return Err(fail("location", "required"));
    }
    let coordinate = |k: &str, max: f64| {
        loc[k]
            .as_f64()
            .filter(|v| v.abs() <= max)
            .map(|n| (100. * n + 0.5).floor() / 100.)
            .ok_or_else(|| fail("location", "invalid"))
    };
    let (lat, lon) = (coordinate("latitude", 90.)?, coordinate("longitude", 180.)?);
    let name = loc["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if name.is_some_and(|s| s.encode_utf16().count() > 200 || s.contains('\0'))
        || (!loc["name"].is_null() && !loc["name"].is_string())
    {
        return Err(fail("location", "invalid"));
    }
    Ok(
        json!({"title":title,"description":desc,"price":(100.*price+0.5).floor()/100.,"details":data,"photos":photos,"video":video,"locationLatitude":lat,"locationLongitude":lon,"locationName":name}),
    )
}
#[test]
fn owner() {
    let mut b = json!({"title":"Table","price":24.42,"details":{"category":"furniture","condition":"good","ignored":true},"photos":["listing/55-abc.jpg"],"location":{"latitude":20.123,"longitude":-4.455}});
    assert!(check("item", &b, 22).is_err());
    let v = check("item", &b, 55).unwrap();
    assert_eq!(v["locationLatitude"], 20.12);
    assert!(v["details"].get("ignored").is_none());
    b["price"] = json!(-1);
    assert!(check("item", &b, 55).is_err());
}
