//! Rubrics and validation shared between authenticated HTTP writes and the job importer.
use axum::http::StatusCode as S;
use serde_json::{Value as V, json};
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
use std::collections::HashSet;
pub(crate) type Spec = (&'static str, &'static str, &'static str);
// The only identifiers used in writes come from these static schema entries.
pub(crate) const SPECS: &[Spec] = &[
    (
        "aircraft-performance",
        "PinAircraftPerf",
        "range capacity efficiency speed runway comfort",
    ),
    (
        "car-performance",
        "PinCarPerf",
        "range charging acceleration assistance space value kidsFriendly",
    ),
    (
        "gas-car-performance",
        "PinGasCarPerf",
        "power acceleration economy handling space value kidsFriendly",
    ),
    (
        "game-performance",
        "PinGamePerf",
        "gameplay story visuals audio content polish acclaim",
    ),
    (
        "video-performance",
        "PinVideoPerf",
        "resolution duration audio control speed realism",
    ),
    (
        "llm-performance",
        "PinLlmPerf",
        "reasoning coding context price speed modalities",
    ),
    ("dining", "PinDining", "food service ambience value acclaim"),
    (
        "hotel",
        "PinHotel",
        "rooms service location cleanliness value acclaim",
    ),
    (
        "taste",
        "PinTaste",
        "aroma bitterness sweetness astringency umami pungent coolness",
    ),
    ("critic-reviews", "PinCriticReview", ""),
];
pub(crate) fn http(s: &str) -> bool {
    s.len() <= 4000
        && !s.chars().any(char::is_control)
        && url::Url::parse(s).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
pub(crate) fn field(v: &V, max: usize) -> Result<V> {
    if v.is_null() {
        return Ok(V::Null);
    }
    let s = v.as_str().ok_or(BAD)?.trim();
    if s.encode_utf16().count() > max {
        return Err(BAD);
    }
    Ok(if s.is_empty() { V::Null } else { json!(s) })
}
pub(crate) fn url(v: &V) -> Result<V> {
    let v = field(v, 4000)?;
    if v.as_str()
        .is_some_and(|s| !http(s) || s.chars().any(char::is_whitespace))
    {
        return Err(BAD);
    }
    Ok(v)
}
pub(crate) fn reviews(v: &V, old: &V, critic: bool) -> Result<V> {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let list = v.as_array().ok_or(BAD)?;
    if list.len() > (if critic { 8 } else { 6 }) || critic && list.is_empty() {
        return Err(BAD);
    }
    for item in list {
        let link = url(&item["url"])?;
        if !seen.insert(link.as_str().ok_or(BAD)?.to_string()) {
            continue;
        }
        let day = field(&item["publishedDate"], 10)?;
        if let Some(s) = day.as_str() {
            if s.len() != 10 || s.parse::<chrono::NaiveDate>().is_err() {
                return Err(BAD);
            }
        }
        let mut sentiment = item["sentiment"].clone();
        if !sentiment.is_null()
            && !sentiment
                .as_f64()
                .is_some_and(|s| (-1.0..=1.0).contains(&s))
        {
            return Err(BAD);
        }
        if let Some(prev) = old.as_array().and_then(|a| {
            a.iter()
                .find(|p| p["url"] == link && !p["sentiment"].is_null())
        }) {
            sentiment = prev["sentiment"].clone()
        }
        rows.push(json!({"url":link,"title":field(&item["title"],300)?,"quote":field(&item["quote"],300)?,"publishedDate":day,"sentiment":sentiment}));
    }
    Ok(json!(rows))
}
pub(crate) fn validate((kind, _, axes): Spec, b: &V, old: &V) -> Result<V> {
    let critic = kind == "critic-reviews";
    let source = if b["source"].is_null() {
        if critic { "session" } else { "hand" }
    } else {
        b["source"].as_str().ok_or(BAD)?
    };
    if !matches!(source, "session" | "hand") {
        return Err(BAD);
    }
    if old["source"] == "hand" && source != "hand" {
        return Err(S::CONFLICT);
    }
    let mut v =
        json!({"source":source,"basis":field(&b["basis"],1000)?,"sourceUrl":url(&b["sourceUrl"])?});
    let mut scored = false;
    for key in axes.split_whitespace() {
        if key != "kidsFriendly" && kind != "game-performance" && b.get(key).is_none() {
            return Err(BAD);
        }
        let x = &b[key];
        if !x.is_null() || kind == "taste" {
            let n = x
                .as_f64()
                .filter(|n| (0.0..=5.).contains(n) && (n * 2.).fract() == 0.)
                .ok_or(BAD)?;
            v[key] = json!(n);
            scored = true;
        } else {
            v[key] = V::Null
        }
    }
    if !scored && !critic {
        return Err(BAD);
    }
    if kind.ends_with("-performance") {
        let year = b
            .get("rubricYear")
            .or_else(|| old.get("rubricYear"))
            .unwrap_or(&V::Null);
        v["rubricYear"] = if year.is_null() {
            json!(2026)
        } else {
            json!(
                year.as_i64()
                    .filter(|y| (2020..=2100).contains(y))
                    .ok_or(BAD)?
            )
        };
    }
    if kind != "game-performance" {
        v["reviews"] = if b.get("reviews").is_none() && !critic {
            old.get("reviews").cloned().unwrap_or(json!([]))
        } else {
            reviews(&b["reviews"], &old["reviews"], critic)?
        };
    }
    if kind == "taste" {
        v["abv"] = b["abv"].clone();
        v["abvSourceUrl"] = V::Null;
        if !b["abv"].is_null() {
            let n = b["abv"]
                .as_f64()
                .filter(|n| (0.0..=100.).contains(n))
                .ok_or(BAD)?;
            if (n * 100. - (n * 100.).round()).abs() > 1e-8 {
                return Err(BAD);
            }
            v["abvSourceUrl"] = url(&b["abvSourceUrl"])?;
        }
    }
    Ok(v)
}
