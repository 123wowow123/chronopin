mod company;
mod filings;
mod manage;
mod markets;
pub(crate) mod push;
mod table;
mod traders;
use crate::{App, db_error, social::actor, timeline};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode as S, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value as V, json};
type Result<T> = std::result::Result<T, S>;
const SETTINGS: &[(&str, &str)] = &[
    ("timeline-confidence", "timelineConfidence"),
    ("timeline-video", "timelineVideo"),
    ("slider-typing", "sliderTyping"),
    ("auto-translate", "autoTranslate"),
    ("personal-bag", "personalBag"),
    ("hide-thin-pins", "hideThinPins"),
    ("weekly-digest", "weeklyDigest"),
    ("ad-placements", "adPlacements"),
    ("adsense-slots", "adsenseSlots"),
    ("site-verification", "siteVerification"),
    ("multilingual", "multilingual"),
];
const SLOTS: &[&str] = &[
    "timeline-row",
    "timeline-side",
    "pin-strip",
    "pin-side",
    "drawer",
    "map-strip",
    "card-grid",
];
const LANGS: &[&str] = &[
    "es", "fr", "de", "ja", "zh", "ko", "hi", "ar", "th", "it", "ru", "pt", "ms", "vi", "id",
];
pub fn routes() -> Router<App> {
    let mut r = table::routes()
        .merge(manage::routes())
        .merge(traders::routes())
        .merge(filings::routes())
        .merge(company::routes())
        .merge(markets::routes());
    for (path, _) in SETTINGS {
        r = r.route(&format!("/api/admin/{path}"), get(setting).put(setting))
    }
    r
}
fn fallback(key: &str) -> V {
    match key {
        "timelineConfidence" => json!({"enabled":true,"threshold":70}),
        "timelineVideo" => json!({"mobile":false,"desktop":false}),
        "adPlacements" => V::Object(
            SLOTS
                .iter()
                .map(|&s| (s.into(), (s != "timeline-row").into()))
                .collect(),
        ),
        "adsenseSlots" => json!({}),
        "siteVerification" => {
            json!({"name":"impact-site-verification","value":"3a0c6dad-91ba-4058-81b4-2edaa4e1283d"})
        }
        "multilingual" => json!({"locales":[]}),
        _ => json!({"enabled":matches!(key,"personalBag"|"hideThinPins")}),
    }
}
fn parse(key: &str, v: &V) -> Option<V> {
    let fields = v.as_object()?;
    Some(match key {
        "timelineConfidence" => {
            json!({"enabled":v["enabled"].as_bool()?,"threshold":v["threshold"].as_u64().filter(|&n|n<=100)?})
        }
        "timelineVideo" => {
            json!({"mobile":v["mobile"].as_bool()?,"desktop":fields.get("desktop").unwrap_or(&V::Bool(false)).as_bool()?})
        }
        "multilingual" => {
            let mut out: Vec<&str> = vec![];
            if let Some(locales) = fields.get("locales") {
                let list = locales.as_array()?;
                for val in list {
                    if !LANGS.contains(&val.as_str()?) {
                        return None;
                    }
                }
                out.extend(LANGS.iter().filter(|&&s| list.contains(&V::from(s))));
            } else if v["enabled"].as_bool()? {
                out.extend(LANGS)
            }
            json!({"locales":out})
        }
        "siteVerification" => {
            let mut out = json!({"name":null,"value":null});
            for field in ["name", "value"] {
                if v[field].is_null() {
                    continue;
                }
                let s = v[field].as_str()?.trim();
                if s.encode_utf16().count() > 200
                    || (field == "name"
                        && !s
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
                {
                    return None;
                }
                if !s.is_empty() {
                    out[field] = s.into()
                }
            }
            out
        }
        "adPlacements" | "adsenseSlots" => {
            let mut out = fallback(key);
            for s in SLOTS.iter().copied().chain(["pin-bottom"]) {
                let Some(input) = fields.get(s) else { continue };
                if key == "adPlacements" {
                    if s != "pin-bottom" {
                        out[s] = input.as_bool()?.into()
                    }
                } else {
                    let raw = input.as_str()?;
                    if raw.is_empty() {
                        continue;
                    }
                    let id = raw.trim();
                    if !(6..=20).contains(&id.len()) || !id.bytes().all(|n| n.is_ascii_digit()) {
                        return None;
                    }
                    out[s] = id.into()
                }
            }
            out
        }
        _ => json!({"enabled":v["enabled"].as_bool()?}),
    })
}
async fn setting(
    State(app): State<App>,
    uri: Uri,
    method: Method,
    h: HeaderMap,
    data: Option<Json<V>>,
) -> Result<Response> {
    let write = method == Method::PUT;
    let id = actor(&app, &h, write).await?;
    let (_, key) = SETTINGS
        .iter()
        .find(|(p, _)| uri.path().rsplit('/').next() == Some(p))
        .ok_or(S::NOT_FOUND)?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if tx.query_opt(r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&id]).await.map_err(db_error)?.is_none(){return Err(S::FORBIDDEN)}
    let value = if write {
        let Json(input) = data.ok_or(S::BAD_REQUEST)?;
        let parsed = parse(key, &input).ok_or(S::BAD_REQUEST)?;
        tx.execute(r#"INSERT INTO "AppSetting" (key,value,"userId","utcUpdatedDateTime") VALUES($1,$2::jsonb,$3,now()) ON CONFLICT (key) DO UPDATE SET value=excluded.value,"userId"=$3,"utcUpdatedDateTime"=now()"#,&[&key,&parsed,&id]).await.map_err(db_error)?;
        parsed
    } else {
        tx.query_opt(r#"SELECT value FROM "AppSetting" WHERE key=$1"#, &[&key])
            .await
            .map_err(db_error)?
            .and_then(|r| parse(key, &r.get(0)))
            .unwrap_or_else(|| fallback(key))
    };
    tx.commit().await.map_err(db_error)?;
    if write {
        timeline::invalidate(&app).await
    }
    Ok(([("cache-control", "private, no-store")], Json(value)).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults() {
        for (_, key) in SETTINGS {
            assert_eq!(parse(key, &fallback(key)), Some(fallback(key)))
        }
    }
    #[test]
    fn malformed() {
        for key in [
            "timelineConfidence",
            "adPlacements",
            "siteVerification",
            "multilingual",
            "adsenseSlots",
        ] {
            assert!(parse(key, &V::Null).is_none())
        }
        assert!(
            parse(
                "timelineConfidence",
                &json!({"enabled":true,"threshold":101})
            )
            .is_none()
        );
        assert!(parse("siteVerification", &json!({"name":"<script>"})).is_none());
    }
}
