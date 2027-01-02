// Restrict maintenance to the exact generated key formats. Neither the
// source media prefix nor a caller-provided key is ever a deletion target.
use super::*;
use chrono::{NaiveDate, Utc};
use futures_util::StreamExt;
const GRACE: chrono::Duration = chrono::Duration::days(7);

#[derive(Debug, PartialEq)]
enum Candidate {
    Home,
    Pin(i32),
}
fn candidate(name: &str, today: NaiveDate) -> Option<Candidate> {
    let parts = name.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        ["share", "v2" | "v3", "site", file] => {
            let date = file.strip_suffix(".jpg")?.parse::<NaiveDate>().ok()?;
            (today - date > GRACE && date.to_string() == file.strip_suffix(".jpg")?)
                .then_some(Candidate::Home)
        }
        ["share", "v2", "pin", key, file] => {
            let id = key.parse::<i32>().ok()?;
            let digest = file
                .strip_prefix("collage-")
                .or_else(|| file.strip_prefix("map-"))?
                .strip_suffix(".jpg")?;
            (id > 0
                && id.to_string() == *key
                && digest.len() == 24
                && digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
            .then_some(Candidate::Pin(id))
        }
        _ => None,
    }
}

async fn sweep(app: &App) -> Result<(), S> {
    prune(media::store()?.as_ref(), Utc::now(), |id| {
        pin::active_layers(app, id)
    })
    .await
}
async fn prune<F: Future<Output = Result<Vec<String>, S>>>(
    store: &dyn object_store::ObjectStore,
    now: chrono::DateTime<Utc>,
    active: impl Fn(i32) -> F,
) -> Result<(), S> {
    let mut previous = None;
    for prefix in ["share/v2/site", "share/v3/site", "share/v2/pin"] {
        let root = media::key(prefix);
        let mut stream = store.list(Some(&root));
        while let Some(meta) = stream.next().await {
            let item = meta.map_err(db_error)?;
            if now - item.last_modified <= GRACE {
                continue;
            }
            let Some(suffix) = item.location.as_ref().strip_prefix(root.as_ref()) else {
                continue;
            };
            let name = format!("{prefix}{suffix}");
            match candidate(&name, now.date_naive()) {
                None => continue,
                Some(Candidate::Home) => {}
                Some(Candidate::Pin(id)) => {
                    if !matches!(&previous,Some((n,_)) if *n==id) {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        previous = Some((id, active(id).await?));
                    }
                    if previous
                        .as_ref()
                        .is_none_or(|(_, keys)| keys.contains(&name))
                    {
                        continue;
                    }
                }
            }
            // Skip an object overwritten while the bucket was being scanned.
            let current = store.head(&item.location).await.map_err(db_error)?;
            if current.last_modified == item.last_modified && current.e_tag == item.e_tag {
                store.delete(&item.location).await.map_err(db_error)?;
            }
        }
    }
    Ok(())
}

pub(super) fn start(app: App) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(600)).await;
        loop {
            if sweep(&app).await.is_err() {
                eprintln!("Sharing cache cleanup incomplete")
            }
            tokio::time::sleep(Duration::from_secs(86400)).await;
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_obsolete_generated_images_are_eligible() {
        let today = NaiveDate::from_ymd_opt(2027, 1, 9).unwrap();
        assert_eq!(
            candidate("share/v3/site/2027-01-01.jpg", today),
            Some(Candidate::Home)
        );
        assert_eq!(
            candidate("share/v2/pin/21/map-0123456789abcdef01234567.jpg", today),
            Some(Candidate::Pin(21))
        );
        for path in [
            "share/v3/site/2027-01-02.jpg",
            "share/v2/site/2027-01-09.jpg",
            "listing/x.jpg",
            "share/v2/pin/21/photo.jpg",
            "share/v2/pin/21/map-123.jpg",
            "share/v2/pin/21/other-0123456789abcdef01234567.jpg",
            "pin/21/map-0123456789abcdef01234567.jpg",
            "share/v3/site/2027-01-01.jpg/foo",
        ] {
            assert_eq!(candidate(path, today), None, "{path}");
        }
    }
    #[tokio::test]
    async fn pruning_keeps_current_layers_recent_cards_and_source_photos() {
        use object_store::ObjectStore;
        let store = object_store::memory::InMemory::new();
        let now = Utc::now() + chrono::Duration::days(9);
        let current = "share/v2/pin/9/collage-123456789abc123456789abc.jpg";
        let stale = "share/v2/pin/9/collage-111111111111111111111111.jpg";
        let original = "listing/example.jpg";
        let recent = format!("share/v3/site/{}.jpg", now.date_naive());
        let old = format!(
            "share/v3/site/{}.jpg",
            (now - chrono::Duration::days(9)).date_naive()
        );
        for name in [current, stale, original, &recent, &old] {
            store
                .put(&media::key(name), Bytes::from_static(b"data").into())
                .await
                .unwrap();
        }
        prune(&store, Utc::now(), |_| async { panic!("too new to prune") })
            .await
            .unwrap();
        assert!(store.head(&media::key(stale)).await.is_ok());
        prune(&store, now, |_| async { Ok(vec![current.to_owned()]) })
            .await
            .unwrap();
        for name in [current, original, &recent] {
            assert!(store.head(&media::key(name)).await.is_ok())
        }
        for name in [stale, &old] {
            assert!(store.head(&media::key(name)).await.is_err())
        }
    }
}
