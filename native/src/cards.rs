// Open Graph image endpoints from the two legacy route.tsx files.
mod map;
use crate::{App, db_error, media};
use ab_glyph::{Font, FontRef, ScaleFont, VariableFont, point};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode as S,
    response::{IntoResponse, Response},
    routing::get,
};
use image::{
    DynamicImage, ImageReader, Rgb, RgbImage,
    imageops::{FilterType, replace},
};
use std::{
    io::Cursor,
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/og/site", get(site))
        .route("/og/pin/{id}", get(pin))
}
static FONT: LazyLock<FontRef> = LazyLock::new(|| {
    let mut f = FontRef::try_from_slice(include_bytes!("../static/fonts/IBMPlexSans.ttf")).unwrap();
    f.set_variation(b"wght", 650.);
    f
});
static SLOTS: Semaphore = Semaphore::const_new(3);
const WHITE: [u8; 3] = [251, 252, 254];
const AQUA: [u8; 3] = [95, 235, 211];
fn ink(canvas: &mut RgbImage, x: u32, y: u32, color: [u8; 3], alpha: f32) {
    if let Some(px) = canvas.get_pixel_mut_checked(x, y) {
        for (p, v) in px.0.iter_mut().zip(color) {
            *p = (*p as f32 * (1. - alpha) + v as f32 * alpha).round() as u8
        }
    }
}
fn draw(canvas: &mut RgbImage, s: &str, y: i32, size: f32, color: [u8; 3]) {
    draw_at(canvas, s, 72., y, size, color)
}
fn draw_at(canvas: &mut RgbImage, s: &str, mut x: f32, y: i32, size: f32, color: [u8; 3]) {
    let f = FONT.as_scaled(size);
    for c in s.chars() {
        let id = f.glyph_id(c);
        if let Some(g) = FONT.outline_glyph(id.with_scale_and_position(size, point(x, y as f32))) {
            let b = g.px_bounds();
            g.draw(|i, j, a| {
                ink(
                    canvas,
                    (b.min.x as i32 + i as i32) as u32,
                    (b.min.y as i32 + j as i32) as u32,
                    color,
                    a,
                )
            });
        }
        x += f.h_advance(id)
    }
}
fn wrap(s: &str, size: f32, max: f32) -> Vec<String> {
    let f = FONT.as_scaled(size);
    let mut rows = vec![];
    let mut line = String::new();
    let mut w = 0.;
    let width = |c| f.h_advance(f.glyph_id(c));
    for word in s.split_whitespace() {
        let word_w = word.chars().map(width).sum::<f32>();
        if !line.is_empty() {
            if w + width(' ') + word_w > max {
                rows.push(std::mem::take(&mut line));
                w = 0.;
            } else {
                line.push(' ');
                w += width(' ')
            }
        }
        for c in word.chars() {
            if w + width(c) > max {
                rows.push(std::mem::take(&mut line));
                w = 0.;
            }
            line.push(c);
            w += width(c)
        }
    }
    if !line.is_empty() {
        rows.push(line)
    }
    rows
}
fn countdown(start: i64, end: Option<i64>, status: &str, now: i64) -> String {
    let end = end.unwrap_or(start + 10800);
    if status == "cancelled" {
        return "Cancelled".into();
    }
    if now > end {
        let days = ((now - end) / 86400).max(1);
        return format!("{days} day{} ago", if days == 1 { "" } else { "s" });
    }
    if now >= start {
        return "Happening now".into();
    }
    let hours = (start - now) / 3600;
    format!(
        "{}{} day{}   {:02} hrs",
        if status == "estimated" {
            "Estimated  ·  "
        } else {
            ""
        },
        hours / 24,
        if hours / 24 == 1 { "" } else { "s" },
        hours % 24
    )
}
struct Card {
    title: String,
    timing: String,
    place: String,
    photos: Vec<String>,
    location: Option<(f64, f64)>,
}
fn render(card: Card, photos: Vec<Vec<u8>>, panel: Option<RgbImage>) -> Result<Bytes, S> {
    let mut canvas = RgbImage::from_fn(1200, 630, |x, y| {
        Rgb([
            10 + (x / 100) as u8,
            22 + (x / 25) as u8,
            45 + (y / 22) as u8,
        ])
    });
    let count = photos.len();
    for (i, data) in photos.into_iter().enumerate() {
        let Ok(mut reader) = ImageReader::new(Cursor::new(data)).with_guessed_format() else {
            continue;
        };
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        if let Ok(photo) = reader.decode() {
            let cols = if count == 1 {
                1
            } else if count <= 4 {
                2
            } else {
                3
            };
            let w = 1200 / cols;
            let h = 630 / (count as u32).div_ceil(cols);
            let tile = photo.resize_to_fill(w, h, FilterType::Triangle).to_rgb8();
            replace(
                &mut canvas,
                &tile,
                (i as u32 % cols * w).into(),
                (i as u32 / cols * h).into(),
            )
        }
    }
    if count > 0 {
        for (x, _, p) in canvas.enumerate_pixels_mut() {
            let t = 0.12 + x as f32 / 5200.;
            for (v, base) in p.0.iter_mut().zip([7., 18., 36.]) {
                *v = (*v as f32 * t + base) as u8
            }
        }
    }
    let site = card.title.is_empty();
    if site {
        draw(&mut canvas, "ChronoPin", 300, 148., WHITE);
        draw(
            &mut canvas,
            "Discover and track upcoming release dates,",
            395,
            54.,
            AQUA,
        );
        draw(
            &mut canvas,
            "events, and other important dates.",
            455,
            54.,
            AQUA,
        );
    } else {
        draw(&mut canvas, "ChronoPin", 106, 55., AQUA);
        let available = if let Some(tile) = panel {
            replace(&mut canvas, &tile, 790, 98);
            draw_at(
                &mut canvas,
                "© OpenStreetMap contributors",
                791.,
                465,
                23.,
                WHITE,
            );
            680.
        } else {
            1050.
        };
        let mut size = 94.;
        let mut rows = wrap(&card.title, size, available);
        while rows.len() > 3 && size > 65. {
            size -= 4.;
            rows = wrap(&card.title, size, available)
        }
        if rows.len() > 3 {
            rows[2].pop();
            rows[2].pop();
            rows[2].push('…')
        }
        let shown = rows.len().min(3) as i32;
        for (i, row) in rows.iter().take(3).enumerate() {
            draw(
                &mut canvas,
                row,
                325 + (2 * i as i32 - shown + 1) * (size as i32 / 2),
                size,
                WHITE,
            )
        }
        draw(&mut canvas, &card.timing, 515, 66., AQUA);
        if let Some(s) = wrap(&card.place, 37., 1040.).first() {
            draw(&mut canvas, s, 574, 37., WHITE)
        }
    }
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)
        .encode_image(&DynamicImage::ImageRgb8(canvas))
        .map_err(db_error)?;
    Ok(out.into())
}
async fn jpeg(card: Card) -> Result<Bytes, S> {
    let permit = SLOTS.try_acquire().map_err(|_| S::SERVICE_UNAVAILABLE)?;
    let panel = match card.location {
        Some((lat, lon)) => map::panel(lat, lon).await,
        None => None,
    };
    let mut photos = vec![];
    if let Ok(store) = media::store() {
        let _ = tokio::time::timeout(Duration::from_secs(3), async {
            for name in &card.photos {
                if name.contains("..") || name.starts_with('/') || name.contains('\\') {
                    continue;
                }
                if let Ok(object) = store.get(&media::key(name)).await
                    && object.meta.size <= 4 * 1024 * 1024
                    && let Ok(bytes) = object.bytes().await
                {
                    photos.push(bytes.to_vec())
                }
            }
        })
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let _guard = permit;
        render(card, photos, panel)
    })
    .await
    .map_err(db_error)?
}
fn reply(bytes: Bytes, cache: &'static str) -> Response {
    (
        [("content-type", "image/jpeg"), ("cache-control", cache)],
        bytes,
    )
        .into_response()
}
async fn site(State(app): State<App>) -> Result<Response, S> {
    static CACHE: Mutex<Option<(Instant, Bytes)>> = Mutex::const_new(None);
    let mut cached = CACHE.lock().await;
    if let Some((at, bytes)) = &*cached
        && at.elapsed() < Duration::from_secs(86400)
    {
        return Ok(reply(bytes.clone(), "public, max-age=86400"));
    }
    let rows=app.pool.get().await.map_err(db_error)?.query(r#"SELECT m."thumbName" FROM "Medium" m JOIN "PinMedium" pm ON m.id=pm."mediumId" JOIN "Pin" p ON p.id=pm."pinId" WHERE m.type='1' AND m."thumbName" IS NOT NULL AND pm."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL ORDER BY pm.id DESC LIMIT 6"#,&[]).await.map_err(db_error)?;
    let bytes = jpeg(Card {
        title: String::new(),
        timing: String::new(),
        place: String::new(),
        location: None,
        photos: rows.iter().map(|r| r.get(0)).collect(),
    })
    .await?;
    *cached = Some((Instant::now(), bytes.clone()));
    Ok(reply(bytes, "public, max-age=86400"))
}
async fn pin(State(app): State<App>, Path(id): Path<String>) -> Result<Response, S> {
    let id = id.parse::<i32>().map_err(|_| S::NOT_FOUND)?;
    let row=app.pool.get().await.map_err(db_error)?.query_opt(r#"SELECT p.title,extract(epoch from p."utcStartDateTime")::bigint,extract(epoch from p."utcEndDateTime")::bigint,p."dateConfidence"::text,coalesce(p.address,''),ARRAY(SELECT m."thumbName"::text FROM "Medium" m JOIN "PinMedium" pm ON m.id=pm."mediumId" WHERE pm."pinId"=p.id AND m.type='1' AND m."thumbName" IS NOT NULL AND pm."utcDeletedDateTime" IS NULL ORDER BY pm.weight DESC, m.id LIMIT 6),ST_Y(p.location::geometry),ST_X(p.location::geometry) FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.ok_or(S::NOT_FOUND)?;
    let timing = row
        .get::<_, Option<i64>>(1)
        .map(|start| {
            countdown(
                start,
                row.get(2),
                row.get::<_, Option<&str>>(3).unwrap_or_default(),
                chrono::Utc::now().timestamp(),
            )
        })
        .unwrap_or_default();
    let bytes = jpeg(Card {
        title: row.get(0),
        timing,
        place: row.get(4),
        photos: row.get(5),
        location: row.get::<_, Option<f64>>(6).zip(row.get(7)),
    })
    .await?;
    Ok(reply(
        bytes,
        "public, max-age=3600, s-maxage=3600, stale-while-revalidate=86400",
    ))
}
#[test]
fn states() {
    assert_eq!(countdown(0, None, "cancelled", 1), "Cancelled");
    assert_eq!(countdown(0, None, "", 2), "Happening now");
    assert_eq!(countdown(0, None, "", 12000), "1 day ago");
    assert_eq!(
        countdown(90000, None, "estimated", 0),
        "Estimated  ·  1 day   01 hrs"
    );
    assert!(wrap(&"W".repeat(300), 85., 1020.).len() > 3);
}
