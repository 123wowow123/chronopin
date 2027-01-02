//! The public home card rotates on the UTC date. On a failed refresh keep
//! the last good card while the object store recovers.
use super::*;
use chrono::{NaiveDate, Utc};
use futures_util::{StreamExt, stream};
use std::time::Instant;
use tokio::sync::Mutex;
struct Snapshot {
    day: NaiveDate,
    background: Option<Bytes>,
    versions: std::collections::HashMap<&'static str, Bytes>,
    retry: Option<Instant>,
}
static LAST: Mutex<Option<Snapshot>> = Mutex::const_new(None);

async fn build(app: &App) -> Result<Bytes, S> {
    let threshold = crate::api::counts::confidence(app).await?;
    let rows=app.db().await?.query(r#"
    WITH recent AS (
        SELECT p.id,p."utcCreatedDateTime" FROM "Pin" p
        WHERE p."utcDeletedDateTime" IS NULL
        AND ($1::int IS NULL OR COALESCE((SELECT score FROM "PinConfidence" WHERE "pinId"=p.id), $1)>=$1
            OR EXISTS(SELECT FROM "PinTagView" t WHERE t."pinId"=p.id AND
             (t.name='Predicted' OR (p."dateConfidence"='estimated' AND t.name='Prediction Market'))))
        ORDER BY p."utcCreatedDateTime" DESC,p.id DESC LIMIT 60
    )
    SELECT (SELECT m."thumbName"::text FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
            WHERE pm."pinId"=r.id AND pm."utcDeletedDateTime" IS NULL AND m.type='1' AND m."thumbName"<>''
            ORDER BY pm.weight DESC,m.id LIMIT 1)
    FROM recent r ORDER BY r."utcCreatedDateTime" DESC,r.id DESC"#,&[&threshold]).await.map_err(db_error)?;
    let mut seen = std::collections::HashSet::new();
    let names: Vec<String> = rows
        .iter()
        .filter_map(|r| r.get::<_, Option<String>>(0))
        .filter(|s| seen.insert(object_name(s).unwrap_or(s).to_owned()))
        .collect();
    let photos = tiles(names, 15).await;
    if photos.is_empty() {
        return Err(S::SERVICE_UNAVAILABLE);
    }
    tokio::task::spawn_blocking(move || encode(mosaic(&photos, 5, 3)))
        .await
        .map_err(db_error)?
}
pub(super) async fn tiles(names: Vec<String>, limit: usize) -> Vec<RgbImage> {
    let (w, h) = if limit == 15 { (240, 210) } else { (400, 315) };
    let mut work = stream::iter(names)
        .map(|name| async move {
            let bytes = tokio::time::timeout(Duration::from_secs(3), pin::fetch(&name))
                .await
                .ok()??;
            let permit = SLOTS.acquire().await.ok()?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                Some(pin::crop(decode(bytes)?, w, h))
            })
            .await
            .ok()?
        })
        .buffered(6);
    let mut tiles = Vec::new();
    // Keep completed tiles when a slow provider exhausts the time budget.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while let Ok(Some(tile)) = tokio::time::timeout_at(deadline, work.next()).await {
        if let Some(tile) = tile {
            tiles.push(tile);
        }
        if tiles.len() == limit {
            break;
        }
    }
    tiles
}
pub(super) fn mosaic(tiles: &[RgbImage], cols: usize, rows: usize) -> RgbImage {
    let mut canvas = RgbImage::new(W, H);
    for n in 0..cols * rows {
        replace(
            &mut canvas,
            &tiles[n % tiles.len()],
            (n % cols * (W as usize / cols)) as i64,
            (n / cols * (H as usize / rows)) as i64,
        );
    }
    for (x, _, pixel) in canvas.enumerate_pixels_mut() {
        let t = x as f32 / W as f32;
        let weight = if t < 0.55 {
            0.1 + 0.15 * t / 0.55
        } else {
            0.25 + 0.4 * (t - 0.55) / 0.45
        };
        for value in &mut pixel.0 {
            *value = (17. + (*value as f32 - 17.) * weight) as u8;
        }
    }
    canvas
}

pub(super) fn cover(mut canvas: RgbImage, lang: &str, title: &str) -> Result<Bytes, S> {
    // Keep branding and captions inside the center 4:5 crop. Dim busy
    // photos only behind the text so the outer tiles remain recognizable.
    for (x, _, pixel) in canvas.enumerate_pixels_mut() {
        let dim = 1. - 0.43 * ((360. - x.abs_diff(W / 2) as f32) / 130.).clamp(0., 1.);
        for c in &mut pixel.0 {
            *c = (*c as f32 * dim) as u8;
        }
    }
    let logo = brand::mark(128, 1., false, false).map_err(db_error)?;
    overlay(&mut canvas, &logo, (W - logo.width()) / 2, 75);
    let line = |canvas: &mut RgbImage, text: &str, baseline, size, color| {
        use ab_glyph::{Font, ScaleFont};
        let font = lettering::FONT.as_scaled(size);
        let width: f32 = text.chars().map(|c| font.h_advance(font.glyph_id(c))).sum();
        lettering::draw_at(canvas, text, (W as f32 - width) / 2., baseline, size, color);
    };
    line(&mut canvas, "Chronopin", 300, 108., [255; 3]);
    if title.is_empty() || !text::title(&mut canvas, lang, title, 326) {
        line(&mut canvas, "Track upcoming releases,", 405, 44., [231; 3]);
        line(&mut canvas, "events and key dates.", 460, 44., [231; 3]);
    }
    encode(canvas)
}
async fn daily(app: &App, lang: &'static str) -> Result<Bytes, S> {
    let day = Utc::now().date_naive();
    let mut last = LAST.lock().await;
    if !last.as_ref().is_some_and(|card| {
        card.retry
            .map_or(card.day == day, |t| t.elapsed() < Duration::from_secs(300))
    }) {
        // Store only the dimmed mosaic, so all languages share one daily build.
        let key = format!("share/v3/site/{day}.jpg");
        let background = if let Some(bytes) = stored(&key).await {
            Some(bytes)
        } else if let Ok(bytes) = build(app).await {
            save(key, bytes.clone()).await;
            Some(bytes)
        } else {
            None
        };
        if background.is_none()
            && let Some(card) = last.as_mut()
        {
            card.retry = Some(Instant::now());
        } else {
            *last = Some(Snapshot {
                day,
                retry: background.is_none().then(Instant::now),
                background,
                versions: Default::default(),
            });
        }
    }
    let card = last.as_mut().ok_or(S::SERVICE_UNAVAILABLE)?;
    if let Some(bytes) = card.versions.get(lang) {
        return Ok(bytes.clone());
    }
    let background = card.background.clone();
    let title = if lang == "en" {
        String::new()
    } else {
        crate::pages::seo::caption("", lang)
    };
    let permit = SLOTS.acquire().await.map_err(db_error)?;
    let bytes = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let canvas = background
            .and_then(decode)
            .filter(|im| im.width() == W && im.height() == H)
            .map(|im| im.to_rgb8())
            .unwrap_or_else(|| RgbImage::from_pixel(W, H, Rgb([9, 18, 42])));
        cover(canvas, lang, &title)
    })
    .await
    .map_err(db_error)??;
    card.versions.insert(lang, bytes.clone());
    Ok(bytes)
}

pub(super) async fn site(
    State(app): State<App>,
    Query(options): Query<Options>,
) -> Result<Response, S> {
    Ok(reply(
        daily(&app, options.language()?).await?,
        "public, max-age=300, s-maxage=300",
    ))
}
pub(crate) fn warm(app: App) {
    if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return;
    }
    cleanup::start(app.clone());
    tokio::spawn(async move {
        loop {
            let _ = daily(&app, "en").await;
            tokio::time::sleep(Duration::from_secs(300)).await;
        }
    });
}
