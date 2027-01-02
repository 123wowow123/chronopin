//! Branded page previews and photo collages for shared pins.
mod cleanup;
mod map;
mod pin;
mod site;
mod text;
mod topic;

#[derive(Debug, PartialEq, serde::Serialize)]
pub(crate) enum Countdown {
    Cancelled,
    Live,
    Past(i64),
    Future(i64, bool),
    Undated,
}
pub(crate) fn share_time(
    start: Option<i64>,
    end: Option<i64>,
    status: &str,
    now: i64,
) -> Countdown {
    if status == "cancelled" {
        return Countdown::Cancelled;
    }
    let Some(start) = start else {
        return Countdown::Undated;
    };
    let end = end.unwrap_or(start + 10800);
    if now >= start && now <= end {
        Countdown::Live
    } else if now > end {
        Countdown::Past(((now - end) / 86400).max(1))
    } else {
        Countdown::Future((start - now) / 3600, status == "estimated")
    }
}

pub(crate) fn revision(data: &impl serde::Serialize) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(serde_json::to_vec(data).expect("share metadata"));
    hex::encode(&hash[..12])
}
#[derive(serde::Deserialize, Default)]
struct Options {
    lang: Option<String>,
}
impl Options {
    fn language(&self) -> Result<&'static str, S> {
        let lang = self.lang.as_deref().unwrap_or("en");
        crate::pages::locale::LANGUAGES
            .iter()
            .find(|v| v.0 == lang)
            .map(|v| v.0)
            .ok_or(S::NOT_FOUND)
    }
}
use crate::{App, brand, db_error, media};
pub(crate) use site::warm;
#[path = "lettering.rs"]
mod lettering;
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode as S,
    response::{IntoResponse, Response},
    routing::get,
};
use image::{
    DynamicImage, ImageReader, Rgb, RgbImage,
    imageops::{FilterType, replace},
};
use std::{io::Cursor, sync::LazyLock, time::Duration};
use tokio::sync::Semaphore;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/og/site", get(site::site))
        .route("/og/listing/{id}", get(listing_image))
        .route("/og/site/{section}", get(landing))
        .route("/og/topic/{kind}/{slug}", get(topic::image))
        .route("/og/pin/{id}", get(pin::image))
}
static SLOTS: Semaphore = Semaphore::const_new(3);
const WHITE: [u8; 3] = [251, 252, 254];
const W: u32 = 1200;
const H: u32 = 630;

fn encode(canvas: RgbImage) -> Result<Bytes, S> {
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)
        .encode_image(&canvas)
        .map_err(db_error)?;
    Ok(out.into())
}

fn decode(data: Bytes) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > 64 * 1024 * 1024 {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut photo = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        photo.apply_orientation(o);
    }
    (photo.width() > 0 && photo.height() > 0).then_some(photo)
}

fn overlay(canvas: &mut RgbImage, art: &image::RgbaImage, left: u32, top: u32) {
    for (x, y, pixel) in art.enumerate_pixels() {
        let a = u16::from(pixel[3]);
        let dst = canvas.get_pixel_mut(left + x, top + y);
        for (d, src) in dst.0.iter_mut().zip(pixel.0) {
            *d = ((u16::from(src) * a + u16::from(*d) * (255 - a)) / 255) as u8;
        }
    }
}

// Keep the mark in the central square for clients that crop the wide card.
// Use the site's own three-pin artwork and a timeline across the horizon.
fn graphic(section: &str, lang: &str) -> Result<Bytes, S> {
    static LOGO: LazyLock<image::RgbaImage> =
        LazyLock::new(|| brand::mark(392, 0.94, false, false).expect("bundled Chronopin logo"));
    let accent = match section {
        "premium" => [16, 177, 156],
        "trades" => [26, 150, 114],
        "companies" => [16, 145, 165],
        "forecasts" => [29, 174, 185],
        "restaurants" => [215, 112, 48],
        "activities" => [58, 174, 136],
        "travel" => [15, 152, 206],
        "map" => [22, 132, 219],
        "advertise" => [179, 74, 182],
        "music" => [203, 60, 126],
        "people" => [129, 85, 219],
        "predictions" => [102, 87, 205],
        "products" => [210, 87, 69],
        "construction" => [198, 130, 42],
        "cars" => [199, 63, 82],
        "dams" => [51, 134, 165],
        "heavy-use" => [103, 115, 221],
        "about" => [68, 115, 221],
        "contact" => [40, 129, 218],
        "privacy" => [59, 102, 177],
        "terms" => [65, 108, 155],
        "search-guide" => [21, 157, 171],
        "embed" => [117, 103, 227],
        "tags" => [166, 82, 220],
        _ => [58, 105, 236],
    };
    let center = W / 2;
    let mut canvas = RgbImage::new(W, H);
    for x in 0..W {
        let dx = x as f32 - center as f32;
        let wave = (dx / 126.).sin() * 24. + (dx / 245.).sin() * 35.;
        for y in 0..H {
            let distance = (dx * dx + (y as f32 - 406.).powi(2)).sqrt();
            let glow = (1. - distance / 690.).max(0.).powi(2);
            let depth = y as f32 - 470. - wave;
            let light = if depth.abs() < 2. {
                1.
            } else if depth > 0. {
                0.14
            } else {
                0.
            };
            let node = (x + 25) % 150;
            let dot = (node as f32 - 75.).powi(2) + depth.powi(2) < 48.;
            let mut rgb = [9, 18, 42];
            for (v, tint) in rgb.iter_mut().zip(accent) {
                *v = (*v as f32 + tint as f32 * (glow * 0.78 + light) + if dot { 155. } else { 0. })
                    as u8;
            }
            canvas.put_pixel(x, y, Rgb(rgb));
        }
    }
    if !section.is_empty()
        && text::title(
            &mut canvas,
            lang,
            &crate::pages::seo::caption(section, lang),
            295,
        )
    {
        static SMALL: LazyLock<image::RgbaImage> =
            LazyLock::new(|| brand::mark(232, 0.94, false, false).expect("bundled Chronopin logo"));
        overlay(&mut canvas, &SMALL, center - 116, 55);
    } else {
        overlay(&mut canvas, &LOGO, center - 196, 80);
    }
    encode(canvas)
}

fn reply(bytes: Bytes, cache: &'static str) -> Response {
    (
        [("content-type", "image/jpeg"), ("cache-control", cache)],
        bytes,
    )
        .into_response()
}

// A finite set of local images, generated once per process. No database or
// network dependency on the request path for landing pages.
async fn artwork(section: &str, lang: &str) -> Result<Bytes, S> {
    use std::collections::HashMap;
    use tokio::sync::OnceCell;
    type Art = HashMap<(&'static str, &'static str), OnceCell<Bytes>>;
    static ART: LazyLock<Art> = LazyLock::new(|| {
        crate::pages::seo::preview_sections()
            .flat_map(|key| {
                crate::pages::locale::LANGUAGES
                    .iter()
                    .map(move |&(lang, _)| ((key, lang), OnceCell::new()))
            })
            .collect()
    });
    let cell = ART.get(&(section, lang)).ok_or(S::NOT_FOUND)?;
    cell.get_or_try_init(|| async move {
        let permit = SLOTS.acquire().await.map_err(db_error)?;
        let (key, lang) = (section.to_owned(), lang.to_owned());
        tokio::task::spawn_blocking(move || {
            let _guard = permit;
            graphic(&key, &lang)
        })
        .await
        .map_err(db_error)?
    })
    .await
    .cloned()
}
async fn landing(
    Path(section): Path<String>,
    Query(options): Query<Options>,
) -> Result<Response, S> {
    Ok(reply(
        artwork(&section, options.language()?).await?,
        "public, max-age=86400",
    ))
}

async fn save(key: String, bytes: Bytes) {
    use object_store::{Attribute, PutOptions};
    let Ok(store) = media::store() else { return };
    let mut opts = PutOptions::default();
    opts.attributes
        .insert(Attribute::ContentType, "image/jpeg".into());
    opts.attributes
        .insert(Attribute::CacheControl, "public, max-age=86400".into());
    let path = media::key(&key);
    if !matches!(
        tokio::time::timeout(
            Duration::from_secs(3),
            store.put_opts(&path, bytes.into(), opts)
        )
        .await,
        Ok(Ok(_))
    ) {
        eprintln!("Unable to persist sharing image");
    }
}

pub(crate) async fn listing(app: &App, id: i32) -> Result<Option<serde_json::Value>, S> {
    Ok(app
        .db()
        .await?
        .query_opt(
            r#"SELECT jsonb_build_object('id',l.id,'title',l.title,
        'pinId',l."pinId",'updated',l."utcUpdatedDateTime",'description',l.description,'photo',l.photos[1]) FROM "Listing" l
        JOIN "User" u ON u.id=l."userId" WHERE l.id=$1 AND l.status<>'sold'
        AND l."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get(0)))
}

async fn listing_image(State(app): State<App>, Path(id): Path<i32>) -> Result<Response, S> {
    let row = listing(&app, id).await?.ok_or(S::NOT_FOUND)?;
    let Some(name) = row["photo"].as_str().and_then(object_name) else {
        return site::site(State(app), Query(Options::default())).await;
    };
    let bytes = if let Some(bytes) = stored(name).await {
        let permit = SLOTS.acquire().await.map_err(db_error)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let photo = decode(bytes)?;
            Some(encode(pin::crop(photo, W, H)))
        })
        .await
        .map_err(db_error)?
        .transpose()?
    } else {
        None
    };
    match bytes {
        Some(data) => Ok(reply(data, "public, max-age=60")),
        None => site::site(State(app), Query(Options::default())).await,
    }
}
// Imported records may contain a complete CDN URL. Resolve only known public
// thumbnail prefixes to object names. Never pass an arbitrary URL to storage.
fn object_name(value: &str) -> Option<&str> {
    let name = [
        "https://img.chronopin.com/thumb/",
        "https://chronopin.blob.core.windows.net/thumb/",
        "/thumb/",
    ]
    .iter()
    .find_map(|prefix| value.strip_prefix(prefix))
    .unwrap_or(value);
    if name.is_empty()
        || name.contains([':', '?', '#', '\\', '%'])
        || name.split('/').any(|s| matches!(s, "" | "." | ".."))
    {
        return None;
    }
    Some(name)
}

// Video-only pins can lack a stored poster. Reuse the pin player's validated
// YouTube ID and fetch only a small still from the fixed provider host.
async fn poster(video: &serde_json::Value) -> Option<Bytes> {
    if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let url = crate::pages::youtube_poster(video)?;
    let mut res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?
        .get(url)
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if data.len() + chunk.len() > 1024 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(data.into())
}

async fn stored(name: &str) -> Option<Bytes> {
    let object = media::store().ok()?.get(&media::key(name)).await.ok()?;
    if object.meta.size > 4 * 1024 * 1024 {
        return None;
    }
    object.bytes().await.ok()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_posters_use_only_the_verified_provider() {
        use serde_json::json;
        assert_eq!(
            crate::pages::youtube_poster(&json!({"originalUrl":"https://youtu.be/CL1EFACsWag"}))
                .as_deref(),
            Some("https://i.ytimg.com/vi/CL1EFACsWag/hqdefault.jpg")
        );
        assert!(
            crate::pages::youtube_poster(
                &json!({"originalUrl":"https://youtube.com.evil.invalid/watch?v=CL1EFACsWag"})
            )
            .is_none()
        );
    }
    #[test]
    fn only_local_thumb_objects() {
        for key in [
            "foo/p.jpg",
            "/thumb/foo/p.jpg",
            "https://img.chronopin.com/thumb/foo/p.jpg",
            "https://chronopin.blob.core.windows.net/thumb/foo/p.jpg",
        ] {
            assert_eq!(object_name(key), Some("foo/p.jpg"));
        }
        for key in [
            "",
            "../key",
            "https://evil.invalid/thumb/a",
            "/etc/a",
            "https://img.chronopin.com/thumb/../x",
            "a?token=1",
            "a%2fb",
            "//img.chronopin.com/thumb/foo",
        ] {
            assert_eq!(object_name(key), None);
        }
        assert!(decode(Bytes::from_static(b"not a jpeg")).is_none());
    }

    #[tokio::test]
    async fn landing_art_is_bounded_and_cacheable() {
        assert_eq!(
            artwork("arbitrary-user-text", "en").await.unwrap_err(),
            S::NOT_FOUND
        );
        let bytes = artwork("premium", "en").await.unwrap();
        assert!(bytes.len() < 1_000_000);
        assert_eq!(bytes, artwork("premium", "en").await.unwrap());
        assert_eq!(decode(bytes).unwrap().to_rgb8().dimensions(), (W, H));
    }
}
