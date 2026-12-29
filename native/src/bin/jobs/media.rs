use super::*;
pub(crate) use crate::sources::replacements::difference_hash as dhash;
#[path = "activity_photos.rs"]
pub(crate) mod activity_photos;
#[path = "avatars.rs"]
pub(super) mod avatars;
use futures_util::{StreamExt, TryStreamExt};
use image::{
    DynamicImage, GenericImageView, ImageDecoder, ImageReader, imageops::FilterType::Lanczos3,
};
use object_store::{
    Attribute, ObjectStore, PutMode, PutOptions, aws::AmazonS3Builder,
    azure::MicrosoftAzureBuilder, local::LocalFileSystem, path::Path as Key, prefix::PrefixStore,
};
use std::{
    collections::{BTreeSet, HashMap},
    io::Cursor,
    time::Duration,
};
const PROD: &str = "https://chronopin.blob.core.windows.net/thumb/";
const FOLDERS: [&str; 4] = [
    "restaurant-dishes/",
    "restaurant-images/",
    "restaurant-galleries/",
    "landing-galleries/",
];
const WIDTHS: [u32; 3] = [240, 640, 1280];
const MAX: usize = 32 * 1024 * 1024;
pub(super) struct Store {
    objects: Box<dyn ObjectStore>,
    local: bool,
}
pub(super) fn store(f: &Flags, pull: bool) -> Result<Store> {
    if let Some(dir) = f.get("dir") {
        return Ok(Store {
            objects: Box::new(LocalFileSystem::new_with_prefix(dir)?),
            local: true,
        });
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline mode requires --dir".into());
    }
    let production = env::var("CHRONOPIN_ENV").as_deref() == Ok("production");
    let r2 = env::var("USE_R2").as_deref() == Ok("1")
        || production && env::var("R2_BUCKET").is_ok_and(|x| !x.is_empty());
    if pull && (production || r2) {
        return Err("thumbs:pull requires a local destination".into());
    }
    let objects: Box<dyn ObjectStore> = if r2 {
        let s = AmazonS3Builder::new()
            .with_region("auto")
            .with_bucket_name(env::var("R2_BUCKET")?)
            .with_access_key_id(env::var("R2_ACCESS_KEY_ID")?)
            .with_secret_access_key(env::var("R2_SECRET_ACCESS_KEY")?)
            .with_endpoint(env::var("R2_ENDPOINT")?)
            .build()?;
        Box::new(PrefixStore::new(s, "thumb"))
    } else {
        let conn = env::var("AZURE_STORAGE_CONNECTION_STRING")?;
        let fields: HashMap<_, _> = conn.split(';').filter_map(|s| s.split_once('=')).collect();
        let account = *fields.get("AccountName").ok_or("Missing AccountName")?;
        if pull && account != "devstoreaccount1" {
            return Err("thumbs:pull only writes to Azurite or --dir".into());
        }
        let mut b = MicrosoftAzureBuilder::new()
            .with_account(account)
            .with_access_key(*fields.get("AccountKey").ok_or("Missing AccountKey")?)
            .with_container_name("thumb");
        if let Some(url) = fields.get("BlobEndpoint") {
            b = b
                .with_endpoint(url.to_string())
                .with_allow_http(url.starts_with("http://"))
        }
        Box::new(b.build()?)
    };
    Ok(Store {
        objects,
        local: false,
    })
}
fn valid(name: &str) -> bool {
    !name.contains(['\\', '%', '?', '#', ':'])
        && !name.chars().any(char::is_control)
        && name.split('/').all(|p| !matches!(p, "" | "." | ".."))
}
impl Store {
    async fn exists(&self, name: &str) -> Result<bool> {
        match self.objects.head(&Key::parse(name)?).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) async fn read(&self, name: &str) -> Result<Vec<u8>> {
        let obj = self.objects.get(&Key::parse(name)?).await?;
        if obj.meta.size > MAX as u64 {
            return Err("Image too large".into());
        }
        Ok(obj.bytes().await?.to_vec())
    }
    pub(super) async fn save(
        &self,
        name: &str,
        data: Vec<u8>,
        mime: &str,
        replace: bool,
    ) -> Result<bool> {
        let k = Key::parse(name)?;
        let mut opts = PutOptions {
            mode: if replace {
                PutMode::Overwrite
            } else {
                PutMode::Create
            },
            ..Default::default()
        };
        if !self.local {
            opts.attributes
                .insert(Attribute::ContentType, mime.to_string().into());
            opts.attributes.insert(
                Attribute::CacheControl,
                "public, max-age=31536000, immutable".into(),
            );
        }
        match self.objects.put_opts(&k, data.clone().into(), opts).await {
            Ok(_) => {}
            Err(object_store::Error::AlreadyExists { .. }) if !replace => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        if self.read(name).await? != data {
            return Err(format!("Verification failed for {name}").into());
        }
        Ok(true)
    }
}
pub(super) fn decode(bytes: Vec<u8>) -> Result<DynamicImage> {
    let mut d = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let (w, h) = d.dimensions();
    if w == 0
        || h == 0
        || w > 16000
        || h > 16000
        || u64::from(w) * u64::from(h) > 40_000_000
        || d.total_bytes() > 192 * 1024 * 1024
    {
        return Err("Image dimensions exceed limits".into());
    }
    let orientation = d.orientation().ok();
    let mut img = DynamicImage::from_decoder(d)?;
    if let Some(o) = orientation {
        img.apply_orientation(o)
    }
    Ok(img)
}
pub(super) fn white(img: &DynamicImage) -> image::RgbImage {
    let (w, h) = img.dimensions();
    image::RgbImage::from_fn(w, h, |x, y| {
        let pixel = img.get_pixel(x, y);
        let a = u32::from(pixel[3]);
        image::Rgb(std::array::from_fn(|i| {
            ((a * u32::from(pixel[i]) + (255 - a) * 255 + 127) / 255) as u8
        }))
    })
}
// Keep the neck label when it is the only region with substantial colour.
fn label(img: &DynamicImage) -> Option<(u32, u32)> {
    let sample = white(&img.resize(160, 320, Lanczos3));
    let (w, h) = sample.dimensions();
    let mut rows = vec![0u64; h as usize];
    let mut count = 0;
    for (x, y, p) in sample.enumerate_pixels() {
        if x < w / 10 || x * 10 >= w * 9 {
            continue;
        }
        let c = p.0.iter().max().unwrap() - p.0.iter().min().unwrap();
        if c >= 45 {
            rows[y as usize] += u64::from(c);
            count += 1
        }
    }
    if count * 50 <= w * h {
        return None;
    }
    let threshold = rows.iter().sum::<u64>().div_ceil(40);
    let edge = |mut values: Box<dyn Iterator<Item = &u64> + '_>| {
        let mut sum = 0;
        values
            .position(|v| {
                sum += *v;
                sum >= threshold
            })
            .unwrap() as f64
    };
    let first = edge(Box::new(rows.iter()));
    let last = f64::from(h - 1) - edge(Box::new(rows.iter().rev()));
    if last - first >= 0.6 * f64::from(h) {
        return None;
    }
    let padding = 4f64.max((last - first) * 0.12);
    let scale = f64::from(img.height()) / f64::from(h);
    let top = ((first - padding) * scale).floor() as u32;
    let end = img
        .height()
        .min(((last + padding + 1.) * scale).ceil() as u32);
    Some((top, end - top))
}
fn thumb(mut img: DynamicImage, card: bool) -> Result<Vec<u8>> {
    let rgb = if !card {
        white(&img.resize_to_fill(160, 108, Lanczos3))
    } else if img.height() * 5 > img.width() * 6 {
        if let Some((top, height)) = label(&img) {
            img = img.crop_imm(0, top, img.width(), height)
        }
        let inside = white(&img.resize(960, 600, Lanczos3));
        let mut out = image::RgbImage::from_pixel(960, 600, image::Rgb([255; 3]));
        image::imageops::replace(
            &mut out,
            &inside,
            (960 - inside.width()) as i64 / 2,
            (600 - inside.height()) as i64 / 2,
        );
        out
    } else {
        white(&img.resize_to_fill(960, 600, Lanczos3))
    };
    let mut bytes = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, if card { 85 } else { 72 })
        .encode_image(&rgb)?;
    Ok(bytes)
}
fn webp(img: &DynamicImage, width: u32) -> Result<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    let resized;
    let img = if img.width() > width {
        resized = img.resize(width, img.height(), Lanczos3);
        &resized
    } else {
        img
    };
    img.write_to(&mut out, image::ImageFormat::WebP)?;
    Ok(out.into_inner())
}
fn scoped(name: &str, prefixes: &[String]) -> bool {
    valid(name)
        && prefixes.iter().any(|p| {
            if p == "root" {
                !name.contains('/')
            } else {
                name.starts_with(p)
            }
        })
        && name.rsplit_once('.').is_some_and(|(_, e)| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "webp" | "jpg" | "jpeg" | "png" | "avif"
            )
        })
}
fn target(name: &str, width: u32) -> String {
    let suffix = if name.to_ascii_lowercase().ends_with(".webp") {
        ""
    } else {
        ".webp"
    };
    format!("r/v1/{width}/{name}{suffix}")
}

pub(super) async fn prepare(args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["prune", "dry-run"],
        &["dir", "prefix", "limit", "concurrency"],
    )?;
    let prefixes = match f.get("prefix") {
        Some(s) => s.split(',').map(str::to_string).collect::<Vec<_>>(),
        None => std::iter::once("root")
            .chain(FOLDERS)
            .map(str::to_string)
            .collect(),
    };
    for p in &prefixes {
        if p != "root"
            && (!FOLDERS.iter().any(|s| p.starts_with(s)) || !valid(p.trim_end_matches('/')))
        {
            return Err(format!("Unsupported prefix {p}").into());
        }
    }
    let limit = f
        .get("limit")
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(usize::MAX);
    let concurrency = f
        .get("concurrency")
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(1);
    if !(1..=4).contains(&concurrency) {
        return Err("Concurrency must be 1 to 4".into());
    }
    let dry = f.contains_key("dry-run");
    let store = store(&f, false)?;
    let mut originals = BTreeMap::new();
    let mut rendered = BTreeMap::new();
    let mut entries = store.objects.list(None);
    while let Some(obj) = entries.try_next().await? {
        let name = obj.location.to_string();
        if scoped(&name, &prefixes) {
            originals.insert(name, obj.last_modified);
        } else if let Some((width, relative)) =
            name.strip_prefix("r/v1/").and_then(|s| s.split_once('/'))
            && matches!(width, "240" | "640" | "1280")
            && relative.to_ascii_lowercase().ends_with(".webp")
            && scoped(relative, &prefixes)
        {
            rendered.insert(name, obj.last_modified);
        }
    }
    let mut todo = vec![];
    let mut missing = 0;
    let mut stale = 0;
    for (name, modified) in originals {
        let mut widths = vec![];
        for w in WIDTHS {
            let key = target(&name, w);
            let prev = rendered.remove(&key);
            if prev.is_some_and(|t| t >= modified) {
                continue;
            }
            if prev.is_some() {
                stale += 1
            } else {
                missing += 1
            }
            widths.push((w, key, prev.is_some()));
        }
        if !widths.is_empty() {
            todo.push((name, widths))
        }
    }
    println!(
        "{missing} missing, {stale} stale, {} orphaned",
        rendered.len()
    );
    if dry {
        for (name, widths) in todo.iter().take(limit) {
            println!(
                "Would prepare {name} {:?}",
                widths.iter().map(|w| w.0).collect::<Vec<_>>()
            )
        }
        if f.contains_key("prune") {
            for name in rendered.keys().take(limit) {
                println!("Would delete {name}")
            }
        }
        return Ok(());
    }
    let s = &store;
    let work = futures_util::stream::iter(todo.into_iter().take(limit))
        .map(|(name, widths)| async move {
            let result: Result<usize> = async {
                let img = decode(s.read(&name).await?)?;
                let mut n = 0;
                for (width, key, replace) in widths {
                    if s.save(&key, webp(&img, width)?, "image/webp", replace)
                        .await?
                    {
                        n += 1
                    }
                }
                Ok(n)
            }
            .await;
            (name, result)
        })
        .buffer_unordered(concurrency);
    futures_util::pin_mut!(work);
    let (mut made, mut failed, mut deleted) = (0, 0, 0);
    while let Some((name, r)) = work.next().await {
        match r {
            Ok(n) => made += n,
            Err(e) => {
                failed += 1;
                eprintln!("{name}: {e}")
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} originals failed, skipping pruning").into());
    }
    if f.contains_key("prune") {
        for key in rendered.keys().take(limit) {
            let rel = key.splitn(4, '/').nth(3).unwrap();
            let raw = &rel[..rel.len() - 5];
            if !valid(raw) || s.exists(rel).await? || s.exists(raw).await? {
                continue;
            }
            s.objects.delete(&Key::parse(key)?).await?;
            deleted += 1;
        }
    }
    println!("{made} made and verified, {deleted} deleted");
    Ok(())
}
async fn fetch(client: &reqwest::Client, name: &str) -> Result<Option<(String, Vec<u8>)>> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline mode forbids downloads".into());
    }
    let mut url = reqwest::Url::parse(PROD)?;
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(name.split('/'));
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(500 << attempt)).await
        }
        let mut res = match client.get(url.clone()).send().await {
            Ok(r) if r.status() == 404 => return Ok(None),
            Ok(r) if (r.status().is_server_error() || r.status() == 429) && attempt < 4 => continue,
            Ok(r) => r.error_for_status()?,
            Err(_) if attempt < 4 => continue,
            Err(e) => return Err(e.into()),
        };
        if !res.status().is_success() {
            return Err("Unexpected download response".into());
        }
        let mime = res
            .headers()
            .get("Content-Type")
            .and_then(|s| s.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let mut bytes = vec![];
        while let Some(chunk) = res.chunk().await? {
            if bytes.len() + chunk.len() > MAX {
                return Err("Download exceeds size limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok(Some((mime, bytes)));
    }
    Err("Download failed".into())
}
pub(super) async fn run(db: &Client, cmd: &str, args: &[String]) -> Result<()> {
    let pull = cmd == "thumbs:pull";
    let card = cmd == "thumbs:cards";
    let f = match cmd {
        "thumbs:pull" => parse(args, &["dry-run", "restaurants"], &["dir"])?,
        "thumbs:cards" => parse(args, &["dry-run"], &["dir", "pin-ids"])?,
        _ => parse(args, &["dry-run"], &["dir"])?,
    };
    let dry = f.contains_key("dry-run");
    let store = store(&f, pull)?;
    let ids = f
        .get("pin-ids")
        .map(|v| {
            v.split(',')
                .map(str::parse::<i32>)
                .collect::<std::result::Result<Vec<_>, _>>()
        })
        .transpose()?;
    if ids.as_ref().is_some_and(|v| v.iter().any(|i| *i < 1)) {
        return Err("Expected positive pin ids".into());
    }
    let rows = if card {
        db.query(r#"SELECT DISTINCT m."thumbName" FROM "Medium" m JOIN "PinMedium" pm ON pm."mediumId"=m.id JOIN "Pin" p ON p.id=pm."pinId" WHERE m."thumbName" IS NOT NULL AND p."utcDeletedDateTime" IS NULL AND pm."utcDeletedDateTime" IS NULL AND ($1::integer[] IS NULL OR pm."pinId"=ANY($1))"#,&[&ids]).await?
    } else if f.contains_key("restaurants") {
        db.query(r#"SELECT DISTINCT m."thumbName" FROM "Medium" m JOIN "PinMedium" pm ON pm."mediumId"=m.id JOIN "Pin" p ON p.id=pm."pinId" WHERE m."thumbName" IS NOT NULL AND p."utcDeletedDateTime" IS NULL AND EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name IN ('Restaurant','Restaurant Opening','Top Restaurants'))"#,&[]).await?
    } else {
        db.query(
            r#"SELECT DISTINCT "thumbName" FROM "Medium" WHERE "thumbName" IS NOT NULL"#,
            &[],
        )
        .await?
    };
    let mut names = BTreeSet::new();
    let prefix = env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
    for row in rows {
        let raw: &str = row.get(0);
        let name = raw
            .strip_prefix(PROD)
            .or_else(|| raw.strip_prefix(&prefix))
            .unwrap_or(raw);
        if !valid(name) {
            continue;
        }
        if pull {
            names.insert((name.to_owned(), name.to_owned()));
        }
        let dst = if card {
            format!("card/v1/{name}")
        } else {
            format!("s/{name}")
        };
        names.insert((name.to_owned(), dst));
    }
    if pull && !f.contains_key("restaurants") {
        for row in db
            .query(
                r#"SELECT DISTINCT "pictureUrl" FROM "User" WHERE "pictureUrl" LIKE 'avatar/%'"#,
                &[],
            )
            .await?
        {
            let name: String = row.get(0);
            if valid(&name) {
                names.insert((name.clone(), name));
            }
        }
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let (mut made, mut failed, mut present, mut missing) = (0, 0, 0, 0);
    for (src, dst) in names {
        let task: Result<()> = async {
            if store.exists(&dst).await? {
                present += 1;
                return Ok(());
            }
            if dry {
                println!("Would create {dst}");
                return Ok(());
            }
            let (mime, data) = if pull {
                let Some(data) = fetch(&client, &dst).await? else {
                    missing += 1;
                    println!("Missing {dst}");
                    return Ok(());
                };
                data
            } else {
                (
                    "image/jpeg".to_owned(),
                    thumb(decode(store.read(&src).await?)?, card)?,
                )
            };
            if store.save(&dst, data, &mime, false).await? {
                made += 1
            } else {
                present += 1
            }
            Ok(())
        }
        .await;
        if let Err(e) = task {
            failed += 1;
            eprintln!("{dst}: {e}")
        }
    }
    println!("{made} made, {present} present, {missing} missing, {failed} failed");
    if failed > 0 {
        return Err("Some thumbnails failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_names() {
        for bad in [
            "",
            "../file",
            "file/../image",
            "dir//test",
            "http://remote",
            "/home",
            "a?b",
            "a%2Fb",
        ] {
            assert!(!valid(bad))
        }
        let scopes = vec!["root".into(), "restaurant-dishes/".into()];
        assert!(scoped("restaurant-dishes/ベジ.JPG", &scopes));
        assert!(scoped("a.webp", &scopes));
        assert!(!scoped("s/a.jpg", &scopes));
        assert_eq!(target("a.WEBP", 240), "r/v1/240/a.WEBP");
        assert_eq!(target("a.png", 1280), "r/v1/1280/a.png.webp");
    }
    #[test]
    fn renditions() {
        let img = DynamicImage::new_rgba8(320, 100);
        assert_eq!(white(&img).get_pixel(1, 1).0, [255; 3]);
        assert_eq!(
            decode(webp(&img, 640).unwrap()).unwrap().dimensions(),
            (320, 100)
        );
        assert_eq!(
            decode(webp(&img, 240).unwrap()).unwrap().dimensions(),
            (240, 75)
        );
        assert_eq!(
            decode(thumb(img, false).unwrap()).unwrap().dimensions(),
            (160, 108)
        );
        assert!(decode(vec![0, 1, 2, 3]).is_err());
    }
    #[test]
    fn portrait_label() {
        let mut img = image::RgbImage::new(160, 320);
        for row in 60..100 {
            for x in 20..140 {
                img.put_pixel(x, row, image::Rgb([200, 0, 20]));
            }
        }
        let img = DynamicImage::ImageRgb8(img);
        let (start, h) = label(&img).unwrap();
        assert!(start < 60 && start + h > 100 && h < 80);
        assert!(label(&DynamicImage::new_rgb8(160, 320)).is_none());
        assert_eq!(
            decode(thumb(img, true).unwrap()).unwrap().dimensions(),
            (960, 600)
        );
    }
}

pub(super) async fn push(db: &Client, args: &[String]) -> Result<()> {
    development()?;
    let f = parse(args, &["apply"], &["dir", "to", "azure"])?;
    let dest = match (f.get("to"), f.get("azure")) {
        (Some(dir), None) => {
            if let Some(src) = f.get("dir") {
                let a = fs::canonicalize(dir)?;
                let b = fs::canonicalize(src)?;
                if a.starts_with(&b) || b.starts_with(&a) {
                    return Err("Use separate source and target directories".into());
                }
            }
            store(&Flags::from([("dir".into(), dir.clone())]), false)?
        }
        (None, Some(account)) => {
            if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
                return Err("Network disabled".into());
            }
            if !(3..=24).contains(&account.len())
                || !account
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            {
                return Err("Invalid Azure account".into());
            }
            let azure = MicrosoftAzureBuilder::new()
                .with_account(account)
                .with_container_name("thumb")
                .with_access_key(env::var("CHRONOPIN_THUMB_TARGET_KEY")?)
                .build()?;
            Store {
                objects: Box::new(azure),
                local: false,
            }
        }
        _ => return Err("Use either --to DIR or --azure ACCOUNT".into()),
    };
    let src = store(&f, true)?;
    let rows = db
        .query(
            r#"SELECT "thumbName"::text FROM "Medium" WHERE "thumbName" IS NOT NULL
 UNION SELECT 's/' || "thumbName" FROM "Medium" WHERE "thumbName" IS NOT NULL
 UNION SELECT "pictureUrl" FROM "User" WHERE "pictureUrl" LIKE 'avatar/%' ORDER BY 1"#,
            &[],
        )
        .await?;
    let mut sent = 0;
    let mut missing = 0;
    let mut present = 0;
    let apply = f.contains_key("apply");
    for row in &rows {
        let name: &str = row.get(0);
        if !valid(name) {
            return Err(format!("Invalid thumbnail key {name:?}").into());
        }
        if dest.exists(name).await? {
            present += 1;
            continue;
        }
        if !src.exists(name).await? {
            missing += 1;
            continue;
        }
        if !apply {
            println!("Would copy {name}");
            continue;
        }
        let bytes = src.read(name).await?;
        let mime = image::guess_format(&bytes)?.to_mime_type();
        if dest.save(name, bytes, mime, false).await? {
            sent += 1
        } else {
            present += 1
        }
    }
    println!(
        "{} referenced, {present} present, {missing} absent from source, {sent} copied",
        rows.len()
    );
    Ok(())
}
