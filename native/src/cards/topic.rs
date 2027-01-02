// Only public page identifiers are accepted. Never accept media URLs, a
// caption or a hand-picked list of pin IDs from the requesting client.
use super::*;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::Instant,
};
use tokio::sync::{Mutex, OnceCell};

type Render = Arc<OnceCell<(Instant, Bytes)>>;
static CACHE: Mutex<VecDeque<(String, Render)>> = Mutex::const_new(VecDeque::new());
static BUILDS: Semaphore = Semaphore::const_new(2);

async fn cached(key: String) -> Render {
    let mut cache = CACHE.lock().await;
    let render = cache
        .iter()
        .position(|(k, _)| k == &key)
        .and_then(|idx| cache.remove(idx))
        .map(|(_, value)| value)
        .filter(|cell| {
            cell.get()
                .is_none_or(|(at, _)| at.elapsed() < Duration::from_secs(300))
        })
        .unwrap_or_default();
    if cache.len() >= 100 {
        cache.pop_front();
    }
    cache.push_back((key, render.clone()));
    render
}

async fn photos(app: &App, ids: &[i32]) -> Result<Vec<String>, S> {
    let rows = app
        .db()
        .await?
        .query(
            r#"
        SELECT photo.name FROM unnest($1::int[]) WITH ORDINALITY AS src(id,idx)
        JOIN "Pin" p ON p.id=src.id AND p."utcDeletedDateTime" IS NULL
        CROSS JOIN LATERAL (
            SELECT COALESCE(NULLIF(m."thumbName",''),m."originalUrl")::text AS name,
              row_number() OVER (ORDER BY COALESCE(pm.weight,1) DESC,m.id) AS priority
            FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
            WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL AND m.type='1'
              AND COALESCE(NULLIF(m."thumbName",''),m."originalUrl") IS NOT NULL
            ORDER BY priority LIMIT 6
        ) AS photo
        ORDER BY photo.priority,src.idx LIMIT 36"#,
            &[&ids],
        )
        .await
        .map_err(db_error)?;
    let mut seen = HashSet::new();
    Ok(rows
        .into_iter()
        .map(|r| r.get::<_, String>(0))
        .filter(|s| seen.insert(object_name(s).unwrap_or(s).to_owned()))
        .collect())
}

async fn build(app: &App, kind: &str, slug: &str, lang: &str) -> Result<(Instant, Bytes), S> {
    let _permit = BUILDS.acquire().await.map_err(db_error)?;
    let (name, ids, portrait) = crate::pages::seo::preview_subject(app, kind, slug).await?;
    let sources = photos(app, &ids[..ids.len().min(80)]).await?;
    let tiles = site::tiles(sources, 6).await;
    let profile = if tiles.is_empty()
        && let Some(key) = portrait
    {
        tokio::time::timeout(Duration::from_secs(2), pin::fetch(&key))
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let label = match kind {
        "person" => "People",
        "company" => "Companies",
        "tag" => "Tags",
        "restaurants" => "Restaurants",
        _ => "Activities",
    };
    let caption = format!("{} · {name}", crate::pages::locale::label(lang, label));
    let lang = lang.to_owned();
    let permit = SLOTS.acquire().await.map_err(db_error)?;
    let bytes = tokio::task::spawn_blocking(move || {
        let _guard = permit;
        let canvas = if tiles.is_empty() {
            let mut background = RgbImage::from_pixel(W, H, Rgb([12, 27, 54]));
            if let Some(photo) = profile.and_then(decode) {
                let portrait = pin::crop(photo, 560, H);
                for (x, y, pixel) in portrait.enumerate_pixels() {
                    let opacity = 0.92 * (x as f32 / 260.).min(1.);
                    let base = background.get_pixel_mut(W - 560 + x, y);
                    for (value, source) in base.0.iter_mut().zip(pixel.0) {
                        *value = (*value as f32 * (1. - opacity) + source as f32 * opacity) as u8;
                    }
                }
            }
            background
        } else {
            site::mosaic(&tiles, 3, 2)
        };
        site::cover(canvas, &lang, &caption)
    })
    .await
    .map_err(db_error)??;
    Ok((Instant::now(), bytes))
}

pub(super) async fn image(
    State(app): State<App>,
    Path((kind, slug)): Path<(String, String)>,
    Query(options): Query<Options>,
) -> Result<Response, S> {
    let lang = options.language()?;
    if !matches!(
        kind.as_str(),
        "person" | "tag" | "company" | "activities" | "restaurants"
    ) || slug.len() > 512
        || slug.contains('/')
    {
        return Err(S::NOT_FOUND);
    }
    let render = cached(format!("{lang}/{kind}/{slug}")).await;
    let (_, bytes) = render
        .get_or_try_init(|| build(&app, &kind, &slug, lang))
        .await?;
    Ok(reply(bytes.clone(), "public, max-age=300"))
}
