// Live occupancy is short-lived and branch-specific. A web request never
// launches a browser. Read only a recent record emitted by places:refresh.
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};

pub(super) fn path(dir: &Path, place: &str) -> PathBuf {
    dir.join(format!(
        "place-{}.json",
        hex::encode(Sha1::digest(place.as_bytes()))
    ))
}
fn current(record: &Value, place: &str, now: DateTime<Utc>) -> Option<Value> {
    if record["place"] != place {
        return None;
    }
    let fetched = record["observedAt"]
        .as_str()?
        .parse::<DateTime<Utc>>()
        .ok()?;
    if !(0..600).contains(&(now - fetched).num_seconds()) {
        return None;
    }
    let data = &record["busy"];
    let int = |k: &str, max: u64| data[k].as_u64().filter(|n| *n <= max);
    let live = int("live", 100);
    let typical = int("typical", 100);
    let wait = int("waitMinutes", 999);
    let trend = data["trend"]
        .as_str()
        .filter(|s| matches!(*s, "much-less" | "less" | "usual" | "more" | "much-more"));
    (live.is_some() || typical.is_some() || wait.is_some() || trend.is_some())
        .then(|| json!({"live":live,"typical":typical,"waitMinutes":wait,"trend":trend}))
}

pub(super) async fn read(place: &str) -> Option<Value> {
    let dir = std::env::var_os("CHRONOPIN_PLACE_CACHE")?;
    if place.is_empty() || dir.is_empty() {
        return None;
    }
    let file = path(Path::new(&dir), place);
    let meta = tokio::fs::symlink_metadata(&file).await.ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let data = tokio::fs::read(file).await.ok()?;
    current(&serde_json::from_slice(&data).ok()?, place, Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_and_scope() {
        let now = Utc::now();
        let record = json!({"observedAt":now,"place":"Place1","busy":{"live":106,"typical":52,"trend":"unknown","waitMinutes":12}});
        let v = current(&record, "Place1", now).unwrap();
        assert_eq!(
            v,
            json!({"typical":52,"live":null,"trend":null,"waitMinutes":12})
        );
        assert!(current(&record, "Place1", now + chrono::Duration::minutes(10)).is_none());
        assert!(current(&record, "Place2", now).is_none());
        assert!(current(&record, "Place1", now - chrono::Duration::minutes(1)).is_none());
        assert_eq!(
            path(Path::new("places"), "../example").parent(),
            Some(Path::new("places"))
        );
    }
}
