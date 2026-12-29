use crate::{App, db_error, social, timeline};
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode as S},
    response::{IntoResponse, Response},
    routing::put,
};
use serde_json::{Value as V, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub fn routes() -> Router<App> {
    Router::new().route("/api/users/{id}/preferences", put(save))
}

fn normalize(mut body: V) -> Result<V, String> {
    let obj = body
        .as_object_mut()
        .ok_or("Expected an object of preferences")?;
    if let Some(v) = obj.get_mut("defaultFilterSpanPreference") {
        let s = if v.is_null() {
            ""
        } else {
            v.as_str()
                .ok_or("defaultFilterSpanPreference must be a span string or null")?
        };
        let span = s
            .split_whitespace()
            .collect::<String>()
            .to_ascii_lowercase();
        static VALID: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(r"^[0-9]+(?:\.[0-9]+)?(?:mo|m|h|d|w|y)$").unwrap());
        if span.is_empty() {
            *v = V::Null;
        } else if span.len() > 20
            || !VALID.is_match(&span)
            || timeline::cutoff(
                &HashMap::from([("created_within".into(), span.clone())]),
                chrono::Utc::now(),
            )
            .is_err()
        {
            return Err(format!(
                "defaultFilterSpanPreference is not a span the filter accepts: '{span}'"
            ));
        } else {
            *v = V::String(span);
        }
    }
    if obj.get("themePreference").is_some_and(|v| {
        !v.is_null() && !matches!(v.as_str(), Some("dark" | "light" | "cream" | "system"))
    }) {
        return Err("themePreference must be 'dark', 'light', 'cream', 'system' or null".into());
    }
    if obj.get("localePreference").is_some_and(|v| {
        !v.is_null()
            && !matches!(
                v.as_str(),
                Some(
                    "en" | "es"
                        | "fr"
                        | "de"
                        | "ja"
                        | "zh"
                        | "ko"
                        | "hi"
                        | "ar"
                        | "th"
                        | "it"
                        | "ru"
                        | "pt"
                        | "ms"
                        | "vi"
                        | "id"
                )
            )
    }) {
        return Err("localePreference must be a supported language code or null".into());
    }
    for key in [
        "showCardStockPrices",
        "remindBeforeStart",
        "weeklyDigest",
        "locationFromDevice",
    ] {
        if obj.get(key).is_some_and(|v| !v.is_boolean()) {
            return Err(format!("{key} must be true or false"));
        }
    }
    if let Some(loc) = obj.get_mut("location") {
        let mut device = false;
        if !loc.is_null() {
            if !loc.is_object() {
                return Err("location must be an object or null".into());
            }
            for (key, limit) in [("latitude", 90.), ("longitude", 180.)] {
                let n=loc[key].as_f64().filter(|n|n.abs()<=limit).ok_or_else(||format!("location.{key} must be a number in range (latitude -90 to 90, longitude -180 to 180)."))?;
                loc[key] = json!((n * 100. + 0.5).floor() / 100.);
            }
            let name = if loc["name"].is_null() {
                ""
            } else {
                loc["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| s.encode_utf16().count() <= 200 && !s.contains('\0'))
                    .ok_or("location.name must be a string of at most 200 characters.")?
            };
            if let Some(v) = loc.get("fromDevice") {
                device = v
                    .as_bool()
                    .ok_or("location.fromDevice must be true or false")?;
            }
            loc["name"] = if device || name.is_empty() {
                V::Null
            } else {
                json!(name)
            };
        }
        obj.entry("locationFromDevice").or_insert(json!(device));
    }
    Ok(body)
}

fn place_name(body: &V) -> Option<String> {
    let a = &body["address"];
    let first = |keys: &[&str]| keys.iter().find_map(|k| a[*k].as_str());
    let place = first(&[
        "city",
        "town",
        "village",
        "municipality",
        "suburb",
        "county",
    ])
    .or(body["name"].as_str());
    let region = first(&["state", "region", "province"]).filter(|r| Some(*r) != place);
    let parts = [place, region, a["country"].as_str()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(", ").chars().take(200).collect())
}

#[derive(Default)]
struct Geocoder {
    last: Option<Instant>,
    cache: VecDeque<(String, Instant, Option<String>)>,
}
async fn reverse(loc: &V, lang: &str) -> Option<String> {
    static GEO: Mutex<Geocoder> = Mutex::const_new(Geocoder {
        last: None,
        cache: VecDeque::new(),
    });
    let (lat, lon) = (loc["latitude"].as_f64()?, loc["longitude"].as_f64()?);
    let key = format!("{lang}|{lat:.2}|{lon:.2}");
    // Serialize lookups per process, including the delay required by Nominatim.
    let mut geo = GEO.lock().await;
    if let Some((_, _, name)) = geo
        .cache
        .iter()
        .find(|(k, t, _)| k == &key && t.elapsed() < Duration::from_secs(30 * 86400))
    {
        return name.clone();
    }
    if let Some(last) = geo.last {
        tokio::time::sleep(Duration::from_millis(1100).saturating_sub(last.elapsed())).await;
    }
    geo.last = Some(Instant::now());
    let res=reqwest::Client::new().get(format!("https://nominatim.openstreetmap.org/reverse?format=jsonv2&addressdetails=1&zoom=10&accept-language={lang}&lat={lat}&lon={lon}"))
        .header("User-Agent","chronopin (default location; contact via chronopin.app)")
        .timeout(Duration::from_secs(8)).send().await.ok()?.error_for_status().ok()?.json::<V>().await.ok()?;
    let name = place_name(&res);
    if geo.cache.len() >= 5000 {
        geo.cache.pop_front();
    }
    geo.cache.push_back((key, Instant::now(), name.clone()));
    name
}

// Only named columns can change. A missing property preserves the current
// value even if another request updates the same row concurrently.
const SAVE: &str = r#"
WITH updated AS (
UPDATE "User" SET
 "defaultFilterSpanPreference"=CASE WHEN $2::jsonb ? 'defaultFilterSpanPreference' THEN $2->>'defaultFilterSpanPreference' ELSE "defaultFilterSpanPreference" END,
 "themePreference"=CASE WHEN $2 ? 'themePreference' THEN $2->>'themePreference' ELSE "themePreference" END,
 "localePreference"=CASE WHEN $2 ? 'localePreference' THEN $2->>'localePreference' ELSE "localePreference" END,
 "showCardStockPrices"=coalesce(($2->>'showCardStockPrices')::boolean,"showCardStockPrices"),
 "remindBeforeStart"=coalesce(($2->>'remindBeforeStart')::boolean,"remindBeforeStart"),
 "locationLatitude"=CASE WHEN $2 ? 'location' THEN ($2->'location'->>'latitude')::float8 ELSE "locationLatitude" END,
 "locationLongitude"=CASE WHEN $2 ? 'location' THEN ($2->'location'->>'longitude')::float8 ELSE "locationLongitude" END,
 "locationName"=CASE WHEN $2 ? 'location' THEN $2->'location'->>'name' ELSE "locationName" END,
 "locationFromDevice"=coalesce(($2->>'locationFromDevice')::boolean,"locationFromDevice"),
 "utcUpdatedDateTime"=now()
WHERE id=$1 AND "utcDeletedDateTime" IS NULL RETURNING id,"locationFromDevice"
), digest AS (
 INSERT INTO "DigestSubscription" ("userId",enabled)
 SELECT id,($2->>'weeklyDigest')::boolean FROM updated WHERE $2 ? 'weeklyDigest'
 ON CONFLICT ("userId") DO UPDATE SET enabled=excluded.enabled,"utcUpdatedDateTime"=now()
)
SELECT "locationFromDevice" FROM updated"#;

async fn save(State(app): State<App>, headers: HeaderMap, bytes: Bytes) -> Result<Response, S> {
    // The URL id is decorative. Only the signed-in account can be changed.
    let id = social::actor(&app, &headers, true).await?;
    let raw = if bytes.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        let mime = headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if mime.contains("application/x-www-form-urlencoded")
            || mime.contains("multipart/form-data")
            || ((headers.contains_key("origin") || headers.contains_key("sec-fetch-site"))
                && !mime.is_empty()
                && !mime.contains("application/json")
                && !mime.contains("+json"))
        {
            return Err(S::UNSUPPORTED_MEDIA_TYPE);
        }
        serde_json::from_slice(&bytes).map_err(|_| S::BAD_REQUEST)?
    };
    let mut body = match normalize(raw) {
        Ok(v) => v,
        Err(message) => {
            return Ok((S::BAD_REQUEST, Json(json!({"message":message}))).into_response());
        }
    };
    if body["location"].is_object() && body["location"]["name"].is_null() {
        let lang = if let Some(v) = body.get("localePreference") {
            v.as_str().unwrap_or("en").to_owned()
        } else {
            let db = app.pool.get().await.map_err(db_error)?;
            db.query_one(
                r#"SELECT coalesce("localePreference",'en') FROM "User" WHERE id=$1"#,
                &[&id],
            )
            .await
            .map_err(db_error)?
            .get::<_, String>(0)
        };
        body["location"]["name"] = json!(reverse(&body["location"], &lang).await);
    }
    let row = app
        .pool
        .get()
        .await
        .map_err(db_error)?
        .query_opt(SAVE, &[&id, &body])
        .await
        .map_err(db_error)?
        .ok_or(S::UNAUTHORIZED)?;
    if body.get("defaultFilterSpanPreference").is_some() {
        timeline::invalidate(&app).await;
    }
    if let Some(loc) = body.get("location") {
        let location = if loc.is_null() {
            V::Null
        } else {
            json!({"latitude":loc["latitude"],"longitude":loc["longitude"],"name":loc["name"]})
        };
        return Ok(
            Json(json!({"location":location,"locationFromDevice":row.get::<_,bool>(0)}))
                .into_response(),
        );
    }
    Ok(S::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_and_clear() {
        let v=normalize(json!({"themePreference":"cream","defaultFilterSpanPreference":" 2 M O ","weeklyDigest":false})).unwrap();
        assert_eq!(v["defaultFilterSpanPreference"], "2mo");
        assert!(v.get("localePreference").is_none());
        assert_eq!(
            normalize(json!({"location":null,"defaultFilterSpanPreference":" "})).unwrap(),
            json!({"location":null,"locationFromDevice":false,"defaultFilterSpanPreference":null})
        );
    }
    #[test]
    fn invalid_preferences() {
        for v in [
            json!([]),
            json!({"themePreference":"auto"}),
            json!({"localePreference":"xx"}),
            json!({"weeklyDigest":1}),
            json!({"defaultFilterSpanPreference":"1.5mo"}),
            json!({"defaultFilterSpanPreference":"20y"}),
            json!({"location":{"latitude":91,"longitude":0}}),
            json!({"locationFromDevice":null}),
        ] {
            assert!(normalize(v).is_err());
        }
    }
    #[test]
    fn rounded_locations() {
        let mut v =
            normalize(json!({"location":{"latitude":10.126,"longitude":-1.125,"name":" Rome "}}))
                .unwrap();
        assert_eq!(
            v["location"],
            json!({"latitude":10.13,"longitude":-1.12,"name":"Rome"})
        );
        v["location"]["fromDevice"] = json!(true);
        let v = normalize(v).unwrap();
        assert!(v["location"]["name"].is_null());
        assert_eq!(v["locationFromDevice"], false);
        assert_eq!(
            place_name(&json!({"address":{"town":"Rome","state":"Rome","country":"Italy"}}))
                .as_deref(),
            Some("Rome, Italy")
        );
    }
}
