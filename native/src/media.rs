use crate::{App, author::rights, db_error, random::uuid, social::actor};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::{HeaderMap, StatusCode as S, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post, put},
};
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader};
use object_store::{
    Attribute, ObjectStore, PutOptions, aws::AmazonS3Builder, azure::MicrosoftAzureBuilder,
    path::Path as Key,
};
use serde_json::{Value as V, json};
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{Arc, OnceLock},
};
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
const OFF: S = S::SERVICE_UNAVAILABLE;
const MISSING: S = S::NOT_FOUND;
const MB: usize = 1024 * 1024;
const LARGE: S = S::PAYLOAD_TOO_LARGE;
const MAX_PIXELS: u64 = 40_000_000;
mod heic;
pub(crate) mod import;
mod outcomes;
mod products;
mod reviews;
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub fn routes() -> Router<App> {
    Router::new()
        .merge(import::routes())
        .merge(products::routes())
        .route("/api/pins/{id}/outcome-photos", put(outcomes::save))
        .route(
            "/api/pins/{id}/reviews",
            put(reviews::save)
                .delete(reviews::remove_review)
                .layer(DefaultBodyLimit::max(76 * MB)),
        )
        .route(
            "/api/listings/media",
            post(upload).layer(DefaultBodyLimit::max(101 * MB)),
        )
        .route(
            "/api/media/photo-preview",
            post(upload).layer(DefaultBodyLimit::max(16 * MB)),
        )
        .route(
            "/api/messages/media",
            post(upload).layer(DefaultBodyLimit::max(16 * MB)),
        )
        .route(
            "/api/users/me/picture",
            put(upload)
                .delete(clear)
                .layer(DefaultBodyLimit::max(6 * MB)),
        )
        .route(
            "/api/pins/{id}/photos",
            post(upload).layer(DefaultBodyLimit::max(16 * MB)),
        )
        .route("/api/pins/{id}/photos/{photo}", delete(remove))
        .route("/api/pins/{id}/photos/{photo}/flag", post(flag))
        .route("/api/pins/{id}/photos/{photo}/reaction", put(react))
}
pub(crate) fn store() -> Result<&'static Arc<dyn ObjectStore>> {
    static STORAGE: OnceLock<Arc<dyn ObjectStore>> = OnceLock::new();
    if let Some(s) = STORAGE.get() {
        return Ok(s);
    }
    let env = |key: &str| std::env::var(key).ok().filter(|v| !v.is_empty()).ok_or(OFF);
    let client: Arc<dyn ObjectStore> = if env("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        if env("SITE_URL").as_deref() != Ok("http://cp-test-web:3080") {
            return Err(OFF);
        }
        Arc::new(object_store::memory::InMemory::new())
    } else if env("USE_R2").as_deref() == Ok("1")
        || env("CHRONOPIN_ENV").as_deref() == Ok("production") && env("R2_BUCKET").is_ok()
    {
        Arc::new(
            AmazonS3Builder::new()
                .with_region("auto")
                .with_bucket_name(env("R2_BUCKET")?)
                .with_access_key_id(env("R2_ACCESS_KEY_ID")?)
                .with_secret_access_key(env("R2_SECRET_ACCESS_KEY")?)
                .with_endpoint(env("R2_ENDPOINT")?)
                .build()
                .map_err(|_| OFF)?,
        )
    } else {
        let conn = env("AZURE_STORAGE_CONNECTION_STRING")?;
        let fields: HashMap<_, _> = conn.split(';').filter_map(|s| s.split_once('=')).collect();
        let mut b = MicrosoftAzureBuilder::new()
            .with_account(*fields.get("AccountName").ok_or(OFF)?)
            .with_access_key(*fields.get("AccountKey").ok_or(OFF)?)
            .with_container_name("thumb");
        if let Some(url) = fields.get("BlobEndpoint") {
            b = b
                .with_endpoint(url.to_string())
                .with_allow_http(url.starts_with("http://"))
        }
        Arc::new(b.build().map_err(|_| OFF)?)
    };
    Ok(STORAGE.get_or_init(|| client))
}
pub(crate) fn key(name: &str) -> Key {
    if std::env::var("USE_R2").as_deref() == Ok("1")
        || std::env::var("CHRONOPIN_ENV").as_deref() == Ok("production")
            && std::env::var("R2_BUCKET").is_ok_and(|v| !v.is_empty())
    {
        Key::from(format!("thumb/{name}"))
    } else {
        Key::from(name.to_owned())
    }
}
pub(crate) async fn discard(name: &str) {
    if !name.contains("..")
        && !name.contains(['%', '\\', '?', '#'])
        && let Ok(s) = store()
    {
        let _ = s.delete(&key(name)).await;
    }
}
pub(crate) struct Media {
    pub(crate) bytes: Vec<u8>,
    pub(crate) mime: &'static str,
    pub(crate) ext: &'static str,
    pub(crate) w: i32,
    pub(crate) h: i32,
}
pub(crate) fn photo_mime(mime: &str, bytes: &[u8]) -> bool {
    mime.starts_with("image/")
        || matches!(mime, "" | "application/octet-stream") && heic::is_still(bytes)
}
fn check_dimensions(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 || w > 16000 || h > 16000 || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(LARGE);
    }
    Ok(())
}
fn decode_image(bytes: Vec<u8>) -> Result<DynamicImage> {
    if heic::is_still(&bytes) {
        return heic::decode(&bytes);
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| BAD)?;
    let mut decoder = reader.into_decoder().map_err(|_| BAD)?;
    let (w, h) = decoder.dimensions();
    check_dimensions(w, h)?;
    if decoder.total_bytes() > 192 * 1024 * 1024 {
        return Err(LARGE);
    }
    let orientation = decoder.orientation().ok();
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(|_| BAD)?;
    if let Some(o) = orientation {
        decoded.apply_orientation(o)
    }
    Ok(decoded)
}
pub(crate) fn image_data(bytes: Vec<u8>, purpose: &str) -> Result<Media> {
    let decoded = decode_image(bytes)?;
    let (w, h) = decoded.dimensions();
    let max = if purpose == "listing" { 1600 } else { 2048 };
    let img = if matches!(purpose, "avatar" | "ad" | "person") {
        let side = w.min(h);
        let size = if purpose == "avatar" { 256 } else { 480 };
        decoded
            .crop_imm(
                (w - side) / 2,
                if purpose == "person" {
                    0
                } else {
                    (h - side) / 2
                },
                side,
                side,
            )
            .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
    } else if w.max(h) > max {
        decoded.resize(max, max, image::imageops::FilterType::Lanczos3)
    } else {
        decoded
    };
    let (w, h) = img.dimensions();
    let mut bytes = vec![];
    let (ext, mime) = if purpose == "avatar" && img.color().has_alpha() {
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .map_err(|_| BAD)?;
        ("png", "image/png")
    } else {
        let mut rgb = image::RgbImage::new(w, h);
        for (pixel, rgba) in rgb.pixels_mut().zip(img.to_rgba8().pixels()) {
            let a = u32::from(rgba[3]);
            for i in 0..3 {
                pixel[i] = ((a * u32::from(rgba[i]) + (255 - a) * 255 + 127) / 255) as u8;
            }
        }
        image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut bytes,
            if purpose == "listing" { 82 } else { 85 },
        )
        .encode_image(&rgb)
        .map_err(|_| BAD)?;
        ("jpg", "image/jpeg")
    };
    Ok(Media {
        bytes,
        mime,
        ext,
        w: w as i32,
        h: h as i32,
    })
}
async fn avatar(app: &App, id: i32, name: Option<&str>) -> Result<()> {
    let db = app.db().await?;
    let row=db.query_opt(r#"WITH old AS (SELECT id,"pictureUrl" FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE)
 UPDATE "User" u SET "pictureUrl"=$2,"utcUpdatedDateTime"=now() FROM old WHERE u.id=old.id RETURNING old."pictureUrl""#,&[&id,&name]).await.map_err(db_error)?.ok_or(MISSING)?;
    drop(db);
    if let Some(old) = row.get::<_, Option<String>>(0)
        && old.starts_with(&format!("avatar/{id}-"))
    {
        discard(&old).await
    }
    Ok(())
}
async fn clear(State(app): State<App>, h: HeaderMap) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    avatar(&app, id, None).await?;
    Ok(S::NO_CONTENT)
}
fn tags(raw: &str) -> Result<V> {
    if raw.is_empty() {
        return Ok(json!([]));
    }
    let input: V = serde_json::from_str(raw).map_err(|_| BAD)?;
    let mut out = vec![];
    for tag in input.as_array().filter(|a| a.len() <= 12).ok_or(BAD)? {
        let name = tag["item"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= 120)
            .ok_or(BAD)?;
        let coord = |k: &str| tag[k].as_f64().ok_or(BAD);
        let (x, y, w, h) = (coord("x")?, coord("y")?, coord("w")?, coord("h")?);
        if x < 0. || y < 0. || w < 0.02 || h < 0.02 || x + w > 1.0001 || y + h > 1.0001 {
            return Err(BAD);
        }
        let r = |n: f64| (n * 10000.).round() / 10000.;
        out.push(json!({"item":name,"x":r(x),"y":r(y),"w":r(w),"h":r(h)}));
    }
    Ok(V::Array(out))
}
// The browser assigns one random key per queued photo. Its scope includes
// the account, pin and (if any) review, and the existing per-user transaction
// lock serializes overlapping retries. Older clients may omit the key.
fn upload_key(raw: &str) -> Result<&str> {
    if raw.len() != 32 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    Ok(raw)
}
async fn previous_photo(
    tx: &deadpool_postgres::Transaction<'_>,
    id: i32,
    pin: i32,
    review: Option<i32>,
    key: &str,
) -> Result<Option<i32>> {
    let prefix = format!("user-photo-{id}-{key}-");
    let row = tx
        .query_opt(
            r#"SELECT id, "utcDeletedDateTime" IS NULL FROM "PinPhoto"
        WHERE "userId"=$1 AND "pinId"=$2 AND "reviewId" IS NOT DISTINCT FROM $3::integer
        AND starts_with("blobName",$4) LIMIT 1"#,
            &[&id, &pin, &review, &prefix],
        )
        .await
        .map_err(db_error)?;
    match row {
        Some(row) if !row.get::<_, bool>(1) => Err(S::CONFLICT),
        Some(row) => Ok(Some(row.get(0))),
        None => Ok(None),
    }
}
fn photo_name(id: i32, nonce: Option<&str>, ext: &str) -> Result<String> {
    let name = uuid()?;
    Ok(match nonce {
        Some(token) => format!("user-photo-{id}-{token}-{name}.{ext}"),
        None => format!("user-photo-{id}-{name}.{ext}"),
    })
}

async fn save_photo(
    app: &App,
    id: i32,
    pin: i32,
    admin: bool,
    fields: &HashMap<String, String>,
    media: Media,
    opts: PutOptions,
) -> Result<Response> {
    let tags = tags(fields.get("tags").map_or("", String::as_str))?;
    let caption = fields
        .get("caption")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    if caption.is_some_and(|s| s.encode_utf16().count() > 200 || s.contains('\0')) {
        return Err(BAD);
    }
    let stars = fields
        .get("stars")
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<i16>()
                .ok()
                .filter(|n| (1..=5).contains(n))
                .ok_or(BAD)
        })
        .transpose()?;
    let nonce = fields.get("uploadId").map(|s| upload_key(s)).transpose()?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    tx.query_opt(
        r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,
        &[&pin],
    )
    .await
    .map_err(db_error)?
    .ok_or(MISSING)?;
    tx.query_one("SELECT pg_advisory_xact_lock(4490,$1)", &[&id])
        .await
        .map_err(db_error)?;
    let sql = format!(
        "SELECT row_to_json(r) FROM ({}) r WHERE id=$3",
        crate::api::public::PHOTOS
    );
    if let Some(nonce) = nonce
        && let Some(photo) = previous_photo(&tx, id, pin, None, nonce).await?
    {
        let data: V = tx
            .query_opt(&sql, &[&pin, &id, &photo])
            .await
            .map_err(db_error)?
            .ok_or(S::CONFLICT)?
            .get(0);
        return Ok((S::OK, Json(data)).into_response());
    }
    if !admin&&tx.query_one(r#"SELECT count(*) FROM "PinPhoto" WHERE "userId"=$1 AND "utcCreatedDateTime">now()-interval '1 day'"#,&[&id]).await.map_err(db_error)?.get::<_,i64>(0)>=20{return Err(S::TOO_MANY_REQUESTS)}
    let name = photo_name(id, nonce, media.ext)?;
    let photo:i32=tx.query_one(r#"INSERT INTO "PinPhoto" ("pinId","userId","blobName",width,height,caption,stars,tags) VALUES ($1,$2,$3,$4,$5,$6,$7::smallint,$8) RETURNING id"#,&[&pin,&id,&name,&media.w,&media.h,&caption,&stars,&tags]).await.map_err(db_error)?.get(0);
    let data: V = tx
        .query_one(&sql, &[&pin, &id, &photo])
        .await
        .map_err(db_error)?
        .get(0);
    store()?
        .put_opts(&key(&name), media.bytes.into(), opts)
        .await
        .map_err(|_| OFF)?;
    if let Err(err) = tx.commit().await {
        discard(&name).await;
        return Err(db_error(err));
    }
    Ok((S::CREATED, Json(data)).into_response())
}
async fn upload(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(args): Path<HashMap<String, String>>,
    mut form: Multipart,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let purpose = match uri.path() {
        "/api/users/me/picture" => "avatar",
        "/api/listings/media" => "listing",
        "/api/messages/media" => "message",
        "/api/media/photo-preview" => "preview",
        _ => "photo",
    };
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, id, purpose != "avatar").await?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    let _permit = SLOTS.try_acquire().map_err(|_| OFF)?;
    let mut fields = HashMap::new();
    let mut file = None;
    while let Some(field) = form.next_field().await.map_err(|_| BAD)? {
        let name = field.name().unwrap_or("").to_owned();
        if name
            == if purpose == "avatar" {
                "picture"
            } else {
                "file"
            }
        {
            if file.is_some() {
                return Err(BAD);
            }
            let mime = field.content_type().unwrap_or("").to_string();
            let data = field.bytes().await.map_err(|_| BAD)?;
            if data.is_empty() {
                return Err(BAD);
            }
            file = Some((mime, data.to_vec()));
        } else if matches!(name.as_str(), "tags" | "caption" | "stars" | "uploadId") {
            let s = field.text().await.map_err(|_| BAD)?;
            if s.len() > 32768 {
                return Err(LARGE);
            }
            fields.insert(name, s);
        }
    }
    let (mime, bytes) = file.ok_or(BAD)?;
    if purpose == "preview" {
        if !heic::is_still(&bytes) {
            return Err(BAD);
        }
        crate::auth::limit(format!("photo-preview:{id}"), 60, 60)?;
    }
    let media = if photo_mime(&mime, &bytes) {
        if bytes.len() > (if purpose == "avatar" { 5 } else { 15 }) * MB {
            return Err(LARGE);
        }
        tokio::task::spawn_blocking(move || image_data(bytes, purpose))
            .await
            .map_err(|_| BAD)??
    } else if purpose == "listing" {
        if bytes.len() > 100 * MB {
            return Err(LARGE);
        }
        let (mime, ext) = match mime.as_str() {
            "video/mp4" if bytes.get(4..8) == Some(b"ftyp") => ("video/mp4", "mp4"),
            "video/quicktime" if matches!(bytes.get(4..8), Some(b"ftyp" | b"moov" | b"mdat")) => {
                ("video/quicktime", "mov")
            }
            "video/webm" if bytes.starts_with(&[26, 69, 223, 163]) => ("video/webm", "webm"),
            _ => return Err(BAD),
        };
        Media {
            bytes,
            mime,
            ext,
            w: 0,
            h: 0,
        }
    } else {
        return Err(BAD);
    };
    if purpose == "preview" {
        return Ok((
            [
                (axum::http::header::CONTENT_TYPE, media.mime),
                (axum::http::header::CACHE_CONTROL, "private, no-store"),
            ],
            media.bytes,
        )
            .into_response());
    }
    let mut opts = PutOptions::default();
    opts.attributes
        .insert(Attribute::ContentType, media.mime.into());
    opts.attributes.insert(
        Attribute::CacheControl,
        "public, max-age=31536000, immutable".into(),
    );
    if purpose == "photo" {
        let pin = args
            .get("id")
            .and_then(|s| s.parse::<i32>().ok())
            .ok_or(BAD)?;
        return save_photo(&app, id, pin, admin, &fields, media, opts).await;
    }
    let name = format!("{purpose}/{id}-{}.{}", uuid()?, media.ext);
    store()?
        .put_opts(&key(&name), media.bytes.into(), opts)
        .await
        .map_err(|_| OFF)?;
    if purpose == "avatar" {
        if let Err(error) = avatar(&app, id, Some(&name)).await {
            discard(&name).await;
            return Err(error);
        }
        Ok(Json(json!({"pictureUrl":name})).into_response())
    } else if purpose == "listing" {
        Ok((
            S::CREATED,
            Json(json!({"name":name,"type":if media.w>0{"photo"}else{"video"}})),
        )
            .into_response())
    } else {
        Ok((S::CREATED, Json(json!({"name":name}))).into_response())
    }
}
async fn remove(
    State(app): State<App>,
    h: HeaderMap,
    Path((pin, photo)): Path<(i32, i32)>,
) -> Result<S> {
    let id = actor(&app, &h, true).await?;
    let db = app.db().await?;
    if db.execute(r#"UPDATE "PinPhoto" SET "utcDeletedDateTime"=now() WHERE id=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL AND ("userId"=$3 OR EXISTS(SELECT FROM "User" WHERE id=$3 AND role='admin' AND "utcDeletedDateTime" IS NULL))"#,&[&photo,&pin,&id]).await.map_err(db_error)?==0{return Err(MISSING)}
    Ok(S::NO_CONTENT)
}
async fn flag(
    State(app): State<App>,
    h: HeaderMap,
    Path((pin, photo)): Path<(i32, i32)>,
    Json(v): Json<V>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let reason = v["reason"]
        .as_str()
        .filter(|s| matches!(*s, "wrong" | "inappropriate" | "spam" | "private" | "other"))
        .ok_or(BAD)?;
    if !v["note"].is_null() && !v["note"].is_string() {
        return Err(BAD);
    }
    let note = v["note"]
        .as_str()
        .map(|s| s.trim().chars().take(500).collect::<String>());
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    tx.query_opt(r#"SELECT id FROM "PinPhoto" WHERE id=$1 AND "pinId"=$2 AND "userId"<>$3 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&photo,&pin,&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    tx.execute(r#"INSERT INTO "PinPhotoFlag"("photoId","userId",reason,note) VALUES($1,$2,$3,$4) ON CONFLICT ("photoId","userId") DO UPDATE SET reason=excluded.reason,note=excluded.note,"utcResolvedDateTime"=NULL"#,&[&photo,&id,&reason,&note]).await.map_err(db_error)?;
    let hidden=tx.execute(r#"UPDATE "PinPhoto" SET status='hidden' WHERE id=$1 AND (SELECT count(*) FROM "PinPhotoFlag" WHERE "photoId"=$1 AND "utcResolvedDateTime" IS NULL)>=3"#,&[&photo]).await.map_err(db_error)?==1;
    tx.commit().await.map_err(db_error)?;
    Ok((S::CREATED, Json(json!({"flagged":true,"hidden":hidden}))).into_response())
}
async fn react(
    State(app): State<App>,
    h: HeaderMap,
    Path((pin, photo)): Path<(i32, i32)>,
    Json(v): Json<V>,
) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let reaction = v.get("reaction").ok_or(BAD)?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    tx.query_opt(r#"SELECT id FROM "PinPhoto" WHERE id=$1 AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL AND status='visible' FOR SHARE"#,&[&photo,&pin]).await.map_err(db_error)?.ok_or(MISSING)?;
    if reaction.is_null() {
        tx.execute(
            r#"DELETE FROM "PinPhotoReaction" WHERE "photoId"=$1 AND "userId"=$2"#,
            &[&photo, &id],
        )
        .await
        .map_err(db_error)?;
    } else {
        let name = reaction
            .as_str()
            .filter(|s| matches!(*s, "like" | "love" | "haha" | "wow" | "sad" | "angry"))
            .ok_or(BAD)?;
        tx.execute(r#"INSERT INTO "PinPhotoReaction"("photoId","userId",reaction) VALUES($1,$2,$3) ON CONFLICT ("photoId","userId") DO UPDATE SET reaction=excluded.reaction"#,&[&photo,&id,&name]).await.map_err(db_error)?;
    }
    let reactions=tx.query_one(r#"SELECT coalesce(json_object_agg(reaction,n),'{}') FROM (SELECT reaction,count(*) n FROM "PinPhotoReaction" WHERE "photoId"=$1 GROUP BY reaction) r"#,&[&photo]).await.map_err(db_error)?.get::<_,V>(0);
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"reactions":reactions,"myReaction":reaction})).into_response())
}
#[test]
fn camera_orientation_and_bounds() {
    let colors = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    let quadrants = image::RgbImage::from_fn(64, 32, |x, y| {
        image::Rgb(colors[usize::from(x >= 32) + 2 * usize::from(y >= 16)])
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
        .encode_image(&quadrants)
        .unwrap();
    // The stored JPEG must have the same dimensions and top-left region
    // the browser showed when the reader positioned the tags.
    for (i, corner) in [0, 1, 3, 2, 0, 2, 3, 1].into_iter().enumerate() {
        let exif = [
            255,
            225,
            0,
            34,
            69,
            120,
            105,
            102,
            0,
            0,
            73,
            73,
            42,
            0,
            8,
            0,
            0,
            0,
            1,
            0,
            18,
            1,
            3,
            0,
            1,
            0,
            0,
            0,
            i as u8 + 1,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        let tagged = [&jpeg[..2], &exif[..], &jpeg[2..]].concat();
        let media = image_data(tagged, "photo").unwrap();
        assert_eq!((media.w, media.h), if i < 4 { (64, 32) } else { (32, 64) });
        let pixels = image::load_from_memory(&media.bytes).unwrap().to_rgb8();
        for (actual, expected) in pixels.get_pixel(8, 8).0.into_iter().zip(colors[corner]) {
            assert!(actual.abs_diff(expected) < 16, "EXIF orientation {}", i + 1);
        }
    }
    // Reject oversized dimensions from headers before allocating a full image.
    let sof = jpeg.windows(2).position(|b| b == [0xff, 0xc0]).unwrap();
    jpeg[sof + 5..sof + 9].copy_from_slice(&[0x20, 0, 0x20, 0]);
    assert!(matches!(image_data(jpeg, "photo"), Err(LARGE)));
    assert!(upload_key("00000000000000000000000000000000").is_ok());
    assert!(upload_key("0000000000000000000000000000000/").is_err());
    assert!(upload_key("").is_err());
}

#[test]
fn limits() {
    assert!(tags(r#"[{"item":"a","x":0.99,"y":0,"w":0.2,"h":0.5}]"#).is_err());
    let region = json!({"item":"Soup","x":0.25,"y":0.2,"w":0.75,"h":0.8});
    let batch = V::Array(vec![region.clone(); 12]);
    assert_eq!(tags(&batch.to_string()).unwrap(), batch);
    assert!(tags(&V::Array(vec![region; 13]).to_string()).is_err());
    assert!(tags(r#"[{"item":"a\u0000","x":0,"y":0,"w":1,"h":1}]"#).is_err());
    assert!(image_data(b"not a photo".to_vec(), "photo").is_err());
    assert_eq!(uuid().unwrap().len(), 36);
}

#[tokio::test]
#[ignore = "requires local Azurite devstoreaccount1 thumb container"]
async fn provider_check_azurite() {
    let config = std::env::var("AZURE_STORAGE_CONNECTION_STRING").unwrap();
    let fields: HashMap<_, _> = config
        .split(';')
        .filter_map(|s| s.split_once('='))
        .collect();
    assert!(fields.get("AccountName") == Some(&"devstoreaccount1"));
    assert!(fields.get("BlobEndpoint").is_some_and(|u| matches!(
        u.trim_end_matches('/'),
        "http://127.0.0.1:10000/devstoreaccount1" | "http://localhost:10000/devstoreaccount1"
    )));
    for k in ["CHRONOPIN_OFFLINE", "USE_R2", "CHRONOPIN_ENV"] {
        assert!(
            std::env::var_os(k).is_none(),
            "unset {k} before testing storage"
        );
    }
    let client = store().unwrap();
    let path = key(&format!("chronopin-test/{}.txt", uuid().unwrap()));
    let options = PutOptions {
        mode: object_store::PutMode::Create,
        ..Default::default()
    };
    client
        .put_opts(&path, "disposable-test".into(), options)
        .await
        .expect("Azurite test object creation failed");
    let read = async { client.get(&path).await?.bytes().await }.await;
    client.delete(&path).await.expect("Azurite cleanup failed");
    assert_eq!(read.unwrap().as_ref(), b"disposable-test");
    assert!(matches!(
        client.head(&path).await,
        Err(object_store::Error::NotFound { .. })
    ));
}
