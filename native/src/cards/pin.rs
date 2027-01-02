//! The legacy share card uses the requested photo count for grid geometry,
//! even when a fetch fails. Only successful pictures participate in the repeat.
use super::*;
use std::{collections::VecDeque, sync::Arc, time::Instant};
use tokio::sync::{Mutex, OnceCell};

#[derive(Default)]
pub(super) struct Pin {
    lang: &'static str,
    title: String,
    start: Option<i64>,
    end: Option<i64>,
    status: String,
    company: String,
    category: String,
    place: String,
    location: Option<(f64, f64)>,
    pictures: Vec<Photo>,
    video: Option<serde_json::Value>,
}

#[derive(Clone, PartialEq, serde::Serialize)]
struct Photo {
    primary: String,
    original: Option<String>,
}

fn distinct(values: Vec<serde_json::Value>) -> Vec<Photo> {
    let mut names: Vec<Photo> = Vec::new();
    for value in values {
        let thumb = value[0].as_str().unwrap_or_default().trim();
        let original = value[1].as_str().unwrap_or_default().trim();
        let primary = if thumb.is_empty() { original } else { thumb };
        let key = object_name(primary).unwrap_or(primary);
        if key.is_empty()
            || names
                .iter()
                .any(|s| object_name(&s.primary).unwrap_or(&s.primary) == key)
        {
            continue;
        }
        // Only retry public source URLs, never interpret an untrusted original as a storage key.
        let backup = original != primary && media::import::address(original).is_ok();
        names.push(Photo {
            primary: primary.to_owned(),
            original: backup.then(|| original.to_owned()),
        });
        if names.len() == 6 {
            break;
        }
    }
    names
}

pub(super) async fn fetch(key: &str) -> Option<Bytes> {
    if let Some(name) = object_name(key)
        && let Some(bytes) = stored(name).await
    {
        return Some(bytes);
    }
    // Public gallery URLs may not exist in the local thumb container.
    // Reuse the bounded public-image loader. Never forward a private storage key.
    let public = key.replace(
        "https://chronopin.blob.core.windows.net/thumb/",
        "https://img.chronopin.com/thumb/",
    );
    let url = media::import::address(&public).ok()?;
    let (_, bytes) = media::import::bounded(url, 4 * 1024 * 1024).await.ok()?;
    Some(bytes.into())
}

// Keep the same memory bound as the original serial decoder, even when
// multiple thumbnails become ready together. Retain only cell-sized tiles.
async fn tile(bytes: Bytes, count: usize) -> Option<RgbImage> {
    static DECODERS: Semaphore = Semaphore::const_new(3);
    let permit = DECODERS.acquire().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _guard = permit;
        let (cols, rows) = grid(count);
        Some(crop(decode(bytes)?, W / cols, H / rows))
    })
    .await
    .ok()?
}

async fn load_tile<F: Future<Output = Option<Bytes>>>(
    source: &str,
    seconds: u64,
    count: usize,
    load: &impl Fn(String) -> F,
) -> Option<RgbImage> {
    let bytes = tokio::time::timeout(Duration::from_secs(seconds), load(source.to_owned()))
        .await
        .ok()??;
    tile(bytes, count).await
}

async fn pictures<F: Future<Output = Option<Bytes>>>(
    pin: &Pin,
    load: impl Fn(String) -> F,
) -> (Vec<RgbImage>, bool) {
    let count = pin.pictures.len();
    let load = &load;
    let items = futures_util::future::join_all(pin.pictures.iter().map(|photo| async move {
        if let Some(image) = load_tile(&photo.primary, 3, count, load).await {
            return (Some(image), false);
        }
        let fallback = match &photo.original {
            Some(url) => load_tile(url, 1, count, load).await,
            None => None,
        };
        (fallback, true)
    }))
    .await;
    // Missing, corrupt and substituted photos must not become permanent layers.
    let mut retry = items.iter().any(|(_, failed)| *failed);
    let mut photos: Vec<_> = items.into_iter().filter_map(|(image, _)| image).collect();
    if photos.is_empty()
        && let Some(video) = &pin.video
    {
        // Try a stored still even when there were photo records. Their
        // downloads can return HTTP 200 and still be undecodable.
        if let Some(name) = video["thumbName"]
            .as_str()
            .filter(|name| object_name(name).is_some())
        {
            if let Some(still) = load_tile(name, 1, 1, load).await {
                return (vec![still], retry);
            }
            retry = true;
        }
        if crate::pages::youtube_poster(video).is_some() {
            if let Ok(Some(bytes)) =
                tokio::time::timeout(Duration::from_secs(1), poster(video)).await
                && let Some(still) = tile(bytes, 1).await
            {
                photos.push(still);
            } else {
                retry = true;
            }
        }
    }
    (photos, retry)
}

pub(super) fn crop(im: DynamicImage, w: u32, h: u32) -> RgbImage {
    // Crop before scaling so extremely tall originals don't create a huge intermediate.
    let (iw, ih) = (im.width(), im.height());
    let cw = (ih * w / h).clamp(1, iw);
    let ch = (iw * h / w).clamp(1, ih);
    im.crop_imm((iw - cw) / 2, (ih - ch) / 2, cw, ch)
        .resize_exact(w, h, FilterType::Triangle)
        .to_rgb8()
}
fn grid(count: usize) -> (u32, u32) {
    match count {
        0 | 1 => (1, 1),
        2 => (2, 1),
        _ => (3, 2),
    }
}
fn mosaic(tiles: Vec<RgbImage>) -> Option<RgbImage> {
    let (w, h) = tiles.first()?.dimensions();
    if (w, h) == (W, H) {
        return tiles.into_iter().next();
    }
    let (cols, rows) = (W / w, H / h);
    let mut canvas = RgbImage::new(W, H);
    for cell in 0..cols * rows {
        replace(
            &mut canvas,
            &tiles[cell as usize % tiles.len()],
            (cell % cols * w).into(),
            (cell / cols * h).into(),
        );
    }
    Some(canvas)
}

fn cache_name(id: i32, kind: &str, input: impl AsRef<[u8]>) -> String {
    use sha2::Digest;
    let key = hex::encode(sha2::Sha256::digest(input));
    format!("share/v2/pin/{id}/{kind}-{}.jpg", &key[..24])
}

async fn cached_layer(name: &str, size: (u32, u32)) -> Option<RgbImage> {
    let data = tokio::time::timeout(Duration::from_millis(650), stored(name))
        .await
        .ok()??;
    tokio::task::spawn_blocking(move || {
        let layer = decode(data)?.to_rgb8();
        (layer.dimensions() == size).then_some(layer)
    })
    .await
    .ok()?
}
async fn background(id: i32, pin: &Pin) -> (Option<RgbImage>, bool) {
    let count = pin.pictures.len();
    if count == 0 && pin.video.is_none() {
        return (None, false);
    }
    let key = photo_key(id, &pin.pictures, pin.video.as_ref());
    if let Some(bg) = cached_layer(&key, (W, H)).await {
        return (Some(bg), false);
    }
    let (photos, temporary) = pictures(pin, |key| async move { fetch(&key).await }).await;
    let Ok((image, data)) = tokio::task::spawn_blocking(move || {
        let image = mosaic(photos);
        let data = if temporary {
            None
        } else {
            image.as_ref().and_then(|im| encode(im.clone()).ok())
        };
        (image, data)
    })
    .await
    else {
        return (None, true);
    };
    if let Some(bytes) = data {
        save(key, bytes).await;
    }
    (image, temporary)
}
async fn streets(id: i32, pin: &Pin) -> Option<RgbImage> {
    let (lat, lon) = pin.location?;
    if !map::enabled() {
        return None;
    }
    let key = map_key(id, lat, lon);
    if let Some(layer) = cached_layer(&key, (440, 550)).await {
        return Some(layer);
    }
    let layer = map::panel(lat, lon).await?;
    let copy = layer.clone();
    if let Ok(Ok(data)) = tokio::task::spawn_blocking(move || encode(copy)).await {
        save(key, data).await;
    }
    Some(layer)
}
async fn build(id: i32, pin: Pin, now: i64) -> Result<(Bytes, bool), S> {
    let permit = SLOTS.acquire().await.map_err(db_error)?;
    let ((image, retry), panel) = tokio::join!(background(id, &pin), streets(id, &pin));
    tokio::task::spawn_blocking(move || {
        let _guard = permit;
        let retry = retry || (map::enabled() && pin.location.is_some() && panel.is_none());
        Ok((encode(layout::render(&pin, now, image, panel))?, retry))
    })
    .await
    .map_err(db_error)?
}
// Share concurrent scrapes of the same revision. Recheck that the pin is
// public before consulting the cache, including for deleted pins.
type Key = (i32, Option<String>, i64, Vec<Photo>, &'static str, String);
type Entry = Arc<OnceCell<(Bytes, bool, Instant)>>;
async fn cached(key: Key) -> Entry {
    static CACHE: Mutex<VecDeque<(Key, Entry)>> = Mutex::const_new(VecDeque::new());
    let mut cache = CACHE.lock().await;
    let entry = cache
        .iter()
        .position(|(k, _)| *k == key)
        .and_then(|i| cache.remove(i))
        .map(|(_, entry)| entry)
        .filter(|entry| !matches!(entry.get(),Some((_,true,at)) if at.elapsed().as_secs()>=60))
        .unwrap_or_default();
    if cache.len() >= 300 {
        cache.pop_front();
    }
    cache.push_back((key, entry.clone()));
    entry
}

const CARD_SQL: &str = r#"
        SELECT p.title::text, extract(epoch from p."utcStartDateTime")::bigint AS start_at,
          extract(epoch from p."utcEndDateTime")::bigint AS end_at,p."dateConfidence"::text,
          p.address::text,c.name::text AS company,p."utcUpdatedDateTime"::text,
          (SELECT t.name::text FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category'
           ORDER BY t.id LIMIT 1) AS category,
          ARRAY(SELECT jsonb_build_array(m."thumbName",m."originalUrl")
              FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
              WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m.type='1'
                AND COALESCE(NULLIF(m."thumbName",''),m."originalUrl") IS NOT NULL
              ORDER BY COALESCE(pm.weight,1) DESC, m.id) AS pictures,
          ST_Y(p.location::geometry) AS lat,ST_X(p.location::geometry) AS lon,
          (SELECT jsonb_build_object('originalUrl',m."originalUrl",'html',m.html,'thumbName',m."thumbName")
            FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
            WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m.type='3'
            ORDER BY COALESCE(pm.weight,1) DESC,m.id LIMIT 1) AS video
        FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId"
        WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#;
fn sources(row: &tokio_postgres::Row) -> (Vec<Photo>, Option<serde_json::Value>) {
    (distinct(row.get("pictures")), row.get("video"))
}
fn photo_key(id: i32, pictures: &[Photo], video: Option<&serde_json::Value>) -> String {
    let source = serde_json::to_vec(&(
        pictures,
        video.map(|m| (&m["thumbName"], crate::pages::youtube_poster(m))),
    ))
    .unwrap();
    cache_name(id, "collage", source)
}
fn map_key(id: i32, lat: f64, lon: f64) -> String {
    cache_name(id, "map", format!("{lat:.4}|{lon:.4}|15"))
}
// Recompute both layer keys from the same inputs as the live renderer.
// A database error must never be interpreted as a deleted pin.
pub(super) async fn active_layers(app: &App, id: i32) -> Result<Vec<String>, S> {
    let Some(row) = app
        .db()
        .await?
        .query_opt(CARD_SQL, &[&id])
        .await
        .map_err(db_error)?
    else {
        return Ok(vec![]);
    };
    let (pictures, video) = sources(&row);
    let mut active = vec![photo_key(id, &pictures, video.as_ref())];
    if let Some((lat, lon)) = row.get::<_, Option<f64>>("lat").zip(row.get("lon")) {
        active.push(map_key(id, lat, lon));
    }
    Ok(active)
}

pub(super) async fn image(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(options): Query<Options>,
) -> Result<Response, S> {
    let lang = options.language()?;
    let id = id.parse::<i32>().map_err(|_| S::NOT_FOUND)?;
    let db = app.db().await?;
    let row = db
        .query_opt(CARD_SQL, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(S::NOT_FOUND)?;
    let mut source = serde_json::json!({"title":row.get::<_,String>("title")});
    crate::timeline::translate(&db, std::slice::from_mut(&mut source), &[id], Some(lang)).await?;
    drop(db);
    let title = crate::pages::plain(source["title"].as_str().unwrap_or_default(), 110);
    let now = chrono::Utc::now().timestamp();
    let (pictures, video) = sources(&row);
    let entry = cached((
        id,
        row.get("utcUpdatedDateTime"),
        now / 3600,
        pictures.clone(),
        lang,
        revision(&(
            share_time(
                row.get("start_at"),
                row.get("end_at"),
                row.get::<_, Option<&str>>("dateConfidence")
                    .unwrap_or_default(),
                now,
            ),
            &title,
            &video,
            row.get::<_, Option<String>>("category"),
            row.get::<_, Option<String>>("company"),
            row.get::<_, Option<String>>("address"),
            row.get::<_, Option<f64>>("lat"),
            row.get::<_, Option<f64>>("lon"),
            row.get::<_, Option<i64>>("start_at"),
            row.get::<_, Option<i64>>("end_at"),
            row.get::<_, Option<String>>("dateConfidence"),
        )),
    ))
    .await;
    let (bytes, retry, _) = entry
        .get_or_try_init(|| async {
            let field = |name: &str| row.get::<_, Option<String>>(name).unwrap_or_default();
            let address = field("address");
            let parts = address.split(',').collect::<Vec<_>>();
            let pin = Pin {
                title,
                lang,
                start: row.get("start_at"),
                end: row.get("end_at"),
                status: field("dateConfidence"),
                company: field("company"),
                category: field("category"),
                place: parts[parts.len().saturating_sub(3)..]
                    .join(",")
                    .trim()
                    .to_string(),
                location: row.get::<_, Option<f64>>("lat").zip(row.get("lon")),
                pictures,
                video,
            };
            let (bytes, retry) = build(id, pin, now).await?;
            Ok::<_, S>((bytes, retry, Instant::now()))
        })
        .await?;
    Ok(reply(
        bytes.clone(),
        if *retry {
            "public, max-age=60"
        } else {
            "public, max-age=3600, must-revalidate"
        },
    ))
}

mod layout;

#[cfg(test)]
mod tests {
    use super::*;
    fn image(color: u8) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 4, Rgb([color, 0, 0])))
    }
    #[test]
    fn photo_order_is_unique_and_bounded() {
        let names = distinct(
            [
                "a",
                "https://img.chronopin.com/thumb/a",
                "b",
                "c",
                "d",
                "e",
                "f",
                "g",
            ]
            .map(|s| serde_json::json!([s, null]))
            .into(),
        );
        assert_eq!(
            names.iter().map(|p| p.primary.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e", "f"]
        );
    }
    async fn fixture(key: String) -> Option<Bytes> {
        match key.as_str() {
            "still" | "good" | "https://example.org/original" => encode(image(201).to_rgb8()).ok(),
            "bad" => Some(Bytes::from_static(b"broken picture")),
            _ => None,
        }
    }
    #[tokio::test]
    async fn recover_corrupt_and_missing_thumbnails_without_caching_substitutions() {
        use serde_json::json;
        let mut pin = Pin::default();
        let (tiles, retry) = pictures(&pin, fixture).await;
        assert!(tiles.is_empty() && !retry);
        pin.video = Some(json!({"thumbName":"still"}));
        let (tiles, retry) = pictures(&pin, fixture).await;
        assert_eq!(tiles[0].dimensions(), (W, H));
        assert!(!retry);
        let video = pin.video.take();
        pin.pictures = distinct(vec![json!(["bad", null]), json!(["missing", null])]);
        let (tiles, retry) = pictures(&pin, fixture).await;
        assert!(tiles.is_empty() && retry);
        pin.video = video;
        let (tiles, retry) = pictures(&pin, fixture).await;
        assert!(retry);
        assert_eq!(tiles[0].dimensions(), (W, H));
        pin.pictures = distinct(vec![
            json!(["bad", "https://example.org/original"]),
            json!(["good", null]),
            json!(["missing", null]),
        ]);
        let (tiles, retry) = pictures(&pin, fixture).await;
        assert!(retry);
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[0].dimensions(), (W / 3, H / 2));
        assert_eq!(mosaic(tiles).unwrap().dimensions(), (W, H));
    }
    #[test]
    fn layer_key_tracks_video_and_recovery_sources() {
        use serde_json::json;
        let photo = distinct(vec![json!(["a", null])]);
        let backup = distinct(vec![json!(["a", "https://example.org/a.jpg"])]);
        assert_ne!(photo_key(9, &photo, None), photo_key(9, &backup, None));
        assert_ne!(
            photo_key(9, &[], Some(&json!({"thumbName":"first"}))),
            photo_key(9, &[], Some(&json!({"thumbName":"second"})))
        );
    }
    #[test]
    fn original_grid_repeats_successful_photos() {
        assert!(mosaic(vec![]).is_none());
        for (count, available) in [
            (1, 1),
            (2, 2),
            (2, 1),
            (3, 3),
            (4, 4),
            (5, 5),
            (6, 6),
            (6, 2),
        ] {
            let (cols, rows) = grid(count);
            let tiles = (1..=available)
                .map(|i| crop(image(i), W / cols, H / rows))
                .collect::<Vec<_>>();
            let card = mosaic(tiles).unwrap();
            for (i, (x, y)) in [
                (50, 25),
                (600, 25),
                (1150, 25),
                (50, 610),
                (600, 610),
                (1150, 610),
            ]
            .into_iter()
            .enumerate()
            {
                let n = if count == 1 {
                    0
                } else if count == 2 {
                    usize::from(x >= 600)
                } else {
                    i
                };
                assert_eq!(
                    card.get_pixel(x, y).0[0],
                    1 + n as u8 % available,
                    "{count} at {x},{y}"
                );
            }
        }
    }
}
