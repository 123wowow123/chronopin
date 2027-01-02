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
    pictures: Vec<String>,
    video: Option<serde_json::Value>,
}

fn distinct(values: Vec<String>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for value in values {
        let key = object_name(&value).unwrap_or(&value);
        if !key.is_empty() && !names.iter().any(|s| object_name(s).unwrap_or(s) == key) {
            names.push(value);
            if names.len() == 6 {
                break;
            }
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

async fn pictures(pin: &Pin) -> Vec<Bytes> {
    let items = futures_util::future::join_all(pin.pictures.iter().map(|key| async move {
        tokio::time::timeout(Duration::from_secs(3), fetch(key))
            .await
            .ok()
            .flatten()
    }))
    .await;
    let mut photos: Vec<_> = items.into_iter().flatten().collect();
    if photos.is_empty()
        && let Some(video) = &pin.video
        && let Ok(Some(bytes)) = tokio::time::timeout(Duration::from_secs(1), poster(video)).await
    {
        photos.push(bytes);
    }
    photos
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
fn mosaic(count: usize, photos: impl IntoIterator<Item = DynamicImage>) -> Option<RgbImage> {
    let (cols, rows) = grid(count);
    let (w, h) = (W / cols, H / rows);
    // Decode and downsample one source at a time, retaining only cell-sized tiles.
    let tiles: Vec<_> = photos.into_iter().map(|im| crop(im, w, h)).collect();
    if tiles.is_empty() {
        return None;
    }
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
    let photos = pictures(pin).await;
    let Ok((image, temporary, data)) = tokio::task::spawn_blocking(move || {
        let mut decoded = 0;
        let image = mosaic(
            count,
            photos
                .into_iter()
                .filter_map(decode)
                .inspect(|_| decoded += 1),
        );
        let temporary = decoded < count.max(1);
        let data = if temporary {
            None
        } else {
            image.as_ref().and_then(|im| encode(im.clone()).ok())
        };
        (image, temporary, data)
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
type Key = (i32, Option<String>, i64, Vec<String>, &'static str, String);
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
          ARRAY(SELECT COALESCE(NULLIF(m."thumbName",''),m."originalUrl")::text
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
fn sources(row: &tokio_postgres::Row) -> (Vec<String>, Option<serde_json::Value>) {
    let video: Option<serde_json::Value> = row.get("video");
    let mut pictures = distinct(row.get("pictures"));
    if pictures.is_empty()
        && let Some(key) = video
            .as_ref()
            .and_then(|m| m["thumbName"].as_str())
            .filter(|s| object_name(s).is_some())
    {
        pictures.push(key.to_owned());
    }
    (pictures, video)
}
fn photo_key(id: i32, pictures: &[String], video: Option<&serde_json::Value>) -> String {
    let source =
        serde_json::to_vec(&(pictures, video.and_then(crate::pages::youtube_poster))).unwrap();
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
            "public, max-age=3600, s-maxage=3600, stale-while-revalidate=86400"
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
            .map(String::from)
            .into(),
        );
        assert_eq!(names, ["a", "b", "c", "d", "e", "f"]);
    }
    #[test]
    fn original_grid_repeats_successful_photos() {
        assert!(mosaic(0, []).is_none());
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
            let card = mosaic(count, (1..=available).map(image)).unwrap();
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
