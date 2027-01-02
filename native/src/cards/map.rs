use super::*;
use std::{collections::VecDeque, time::Instant};
use tokio::sync::Mutex;
const WIDTH: i32 = 440;
const HEIGHT: i32 = 550;
const TILES: i32 = 1 << 15;
fn center(lat: f64, lon: f64) -> Option<(i32, i32)> {
    if !(-85.0..=85.).contains(&lat) || !(-180.0..=180.).contains(&lon) {
        return None;
    }
    let scale = f64::from(TILES * 256);
    Some((
        ((lon + 180.) / 360. * scale).round() as i32,
        ((1. - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2. * scale).round() as i32,
    ))
}
type Tile = (i32, i32, Instant, Bytes);
async fn tile(x: i32, y: i32) -> Option<Bytes> {
    static CACHE: Mutex<VecDeque<Tile>> = Mutex::const_new(VecDeque::new());
    let mut cache = CACHE.lock().await;
    while cache
        .front()
        .is_some_and(|v| v.2.elapsed() > Duration::from_secs(7 * 86400))
    {
        cache.pop_front();
    }
    if let Some(entry) = cache.iter().find(|v| v.0 == x && v.1 == y) {
        return Some(entry.3.clone());
    }
    let mut result = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ChronoPin/1.0 (https://chronopin.com) share card map")
        .build()
        .ok()?
        .get(format!("https://tile.openstreetmap.org/15/{x}/{y}.png"))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut data = Vec::new();
    while let Some(bytes) = result.chunk().await.ok()? {
        if data.len() + bytes.len() > 512 * 1024 {
            return None;
        }
        data.extend_from_slice(&bytes);
    }
    if ImageReader::with_format(Cursor::new(&data), image::ImageFormat::Png)
        .into_dimensions()
        .ok()?
        != (256, 256)
    {
        return None;
    }
    let bytes = Bytes::from(data);
    if cache.len() >= 160 {
        cache.pop_front();
    }
    cache.push_back((x, y, Instant::now(), bytes.clone()));
    Some(bytes)
}
pub(super) fn enabled() -> bool {
    std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
        && std::env::var("CHRONOPIN_CARD_MAPS").as_deref() != Ok("0")
}
pub(super) async fn panel(lat: f64, lon: f64) -> Option<RgbImage> {
    if !enabled() {
        return None;
    }
    let (x, y) = center(lat, lon)?;
    let (left, top) = (x - WIDTH / 2, y - HEIGHT / 2);
    tokio::time::timeout(Duration::from_secs(4), async {
        let mut canvas = RgbImage::new(WIDTH as u32, HEIGHT as u32);
        for col in left.div_euclid(256)..=(left + WIDTH - 1).div_euclid(256) {
            for row in top.div_euclid(256)..=(top + HEIGHT - 1).div_euclid(256) {
                let png = tile(col.rem_euclid(TILES), row).await?;
                let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
                    .ok()?
                    .to_rgb8();
                replace(
                    &mut canvas,
                    &decoded,
                    (col * 256 - left).into(),
                    (row * 256 - top).into(),
                );
            }
        }
        for (x, y, p) in canvas.enumerate_pixels_mut() {
            let d = (x as i32 - WIDTH / 2).pow(2) + (y as i32 - HEIGHT / 2).pow(2);
            if d <= 16 * 16 {
                *p = Rgb(if d < 12 * 12 { [255, 90, 77] } else { WHITE })
            } else if d <= 34 * 34 {
                for (v, accent) in p.0.iter_mut().zip([255., 90., 77.]) {
                    *v = (*v as f32 * 0.7 + accent * 0.3) as u8;
                }
            }
        }
        Some(canvas)
    })
    .await
    .ok()
    .flatten()
}
#[test]
fn projection() {
    assert_eq!(center(0., 0.), Some((4194304, 4194304)));
    assert!(center(90., 0.).is_none());
    assert!(center(0., f64::NAN).is_none());
}
