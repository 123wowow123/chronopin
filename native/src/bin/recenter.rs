// One-off operator tool. See native/RECENTER.md. Never overwrite a source image.
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat, ImageReader};
use object_store::{
    Attribute, ObjectStore, PutMode, PutOptions, azure::MicrosoftAzureBuilder,
    path::Path as ObjectPath,
};
use reqwest::{Client, Method, Response};
use serde_json::{Value as V, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{Cursor, Read, Write},
    time::Duration,
};
use url::Url;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SITE: &str = "https://www.chronopin.com";
const BLOB: &str = "https://chronopin.blob.core.windows.net/thumb/";
const CDN: &str = "https://img.chronopin.com/thumb/";
const MAX: usize = 32 * 1024 * 1024;
const FIELDS: [&str; 10] = [
    "id",
    "type",
    "thumbName",
    "thumbWidth",
    "thumbHeight",
    "originalUrl",
    "originalWidth",
    "originalHeight",
    "authorName",
    "authorUrl",
];
const HELP: &str = "recenter --input FILE --box X,Y,W,H --out PREVIEW.webp
recenter --pin PIN --medium ID --box X,Y,W,H --out PREVIEW.webp
recenter --pin PIN --medium ID --box X,Y,W,H --apply --expect PREVIEW_HASH [--token-file PATH]";
#[derive(Clone, Copy, Debug, PartialEq)]
struct Crop(u32, u32, u32, u32);
impl Crop {
    fn parse(raw: &str) -> Result<Self> {
        let coords = raw
            .split(',')
            .map(|n| n.trim().parse::<u32>())
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let [x, y, w, h] = coords[..] else {
            return Err("Expected --box left,top,width,height".into());
        };
        if w == 0 || h == 0 {
            return Err("Crop must have positive dimensions".into());
        }
        Ok(Self(x, y, w, h))
    }
    fn encode(self, picture: &DynamicImage) -> Result<Vec<u8>> {
        let Self(x, y, w, h) = self;
        if x.checked_add(w).is_none_or(|end| end > picture.width())
            || y.checked_add(h).is_none_or(|end| end > picture.height())
        {
            return Err(format!(
                "Crop outside {}x{} image",
                picture.width(),
                picture.height()
            )
            .into());
        }
        let mut out = Cursor::new(Vec::new());
        let cropped = picture.crop_imm(x, y, w, h);
        DynamicImage::ImageRgba8(cropped.to_rgba8()).write_to(&mut out, ImageFormat::WebP)?;
        if out.get_ref().len() > MAX {
            return Err("Result exceeds 32 MiB".into());
        }
        Ok(out.into_inner())
    }
}
struct Opt {
    input: Option<String>,
    target: Option<(i32, i32)>,
    crop: Crop,
    out: Option<String>,
    expected: Option<String>,
    token: Option<String>,
}
fn parse(args: impl IntoIterator<Item = String>) -> Result<Opt> {
    let mut flags = BTreeMap::new();
    let mut iter = args.into_iter();
    let mut apply = false;
    while let Some(arg) = iter.next() {
        if arg == "--apply" && !apply {
            apply = true;
            continue;
        }
        let (key, value) = match arg.split_once('=') {
            Some((key, v)) => (key, v.to_string()),
            None => (
                arg.as_str(),
                iter.next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or("Option needs a value")?,
            ),
        };
        if !matches!(
            key,
            "--pin" | "--medium" | "--input" | "--box" | "--out" | "--expect" | "--token-file"
        ) || value.is_empty()
            || flags.insert(key.to_string(), value).is_some()
        {
            return Err(HELP.into());
        }
    }
    let input = flags.remove("--input");
    let target = match (flags.get("--pin"), flags.get("--medium")) {
        (None, None) if input.is_some() && !apply => None,
        (Some(a), Some(b)) if input.is_none() => {
            let pin = a.parse::<i32>()?;
            let medium = b.parse::<i32>()?;
            if pin <= 0 || medium <= 0 {
                return Err("Expected positive pin and medium IDs".into());
            }
            Some((pin, medium))
        }
        _ => return Err(HELP.into()),
    };
    let crop = Crop::parse(flags.get("--box").ok_or(HELP)?)?;
    let out = flags.remove("--out");
    let expected = flags.remove("--expect");
    let token = flags.remove("--token-file");
    if apply {
        if out.is_some()
            || !expected
                .as_deref()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return Err(
                "Apply requires --expect from the reviewed pin preview and no --out".into(),
            );
        }
    } else if expected.is_some() || token.is_some() || out.is_none() {
        return Err(HELP.into());
    }
    Ok(Opt {
        input,
        target,
        crop,
        out,
        expected,
        token,
    })
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    if bytes.is_empty() || bytes.len() > MAX {
        return Err("Expected a nonempty image up to 32 MiB".into());
    }
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err("Use PNG, JPEG or WebP".into());
    }
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || w > 16000
        || h > 16000
        || u64::from(w) * u64::from(h) > 40_000_000
        || decoder.total_bytes() > 192 * 1024 * 1024
    {
        return Err("Image dimensions exceed limits".into());
    }
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}
fn local(path: &str) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Expected a regular file".into());
    }
    let mut contents = Vec::new();
    file.take(MAX as u64 + 1).read_to_end(&mut contents)?;
    Ok(contents)
}
fn save(path: &str, bytes: &[u8]) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

#[derive(Debug)]
struct Photo {
    key: String,
    url: Url,
    absolute: bool,
}
impl Photo {
    fn parse(raw: &str) -> Result<Self> {
        let (base, suffix, absolute) = if let Some(s) = raw.strip_prefix(BLOB) {
            (BLOB, s, true)
        } else if let Some(s) = raw.strip_prefix(CDN) {
            (CDN, s, true)
        } else {
            (BLOB, raw, false)
        };
        if suffix.contains(['?', '#', '\\', ':']) || suffix.len() > 4000 {
            return Err("Only Chronopin HTTPS thumbnail objects are supported".into());
        }
        let mut parts = vec![];
        for segment in suffix.split('/') {
            let part = percent_encoding::percent_decode_str(segment).decode_utf8()?;
            if part.is_empty()
                || part.trim() != part
                || matches!(part.as_ref(), "." | "..")
                || part.contains(['/', '\\', '%', '?', '#', ':'])
                || part.chars().any(char::is_control)
            {
                return Err("Invalid thumbnail path segment".into());
            }
            parts.push(part.into_owned())
        }
        let key = parts.join("/");
        ObjectPath::parse(&key)?;
        let mut url = Url::parse(base)?;
        url.path_segments_mut()
            .map_err(|_| "Invalid blob base")?
            .pop_if_empty()
            .extend(&parts);
        Ok(Self { key, url, absolute })
    }
    fn destination(&self, pin: i32, hash: &str) -> Result<Self> {
        let prefix = self.key.rfind('/').map_or("", |i| &self.key[..=i]);
        Self::parse(&format!("{prefix}centered-{pin}-{}.webp", &hash[..16]))
    }
}
fn picture(row: &V, medium: i32) -> Result<Photo> {
    if row["id"] != medium || !(row["type"] == "1" || row["type"] == 1) {
        return Err("Expected the requested picture (type 1)".into());
    }
    Photo::parse(row["thumbName"].as_str().ok_or("Missing thumbnail")?)
}
fn selected(pin: &V, id: i32, medium: i32) -> Result<V> {
    if pin["id"] != id {
        return Err("Unexpected pin ID".into());
    }
    let mut matches = pin["media"]
        .as_array()
        .ok_or("Missing pin media")?
        .iter()
        .filter(|m| m["id"] == medium);
    let row = matches.next().ok_or("Picture is no longer attached")?;
    if matches.next().is_some() {
        return Err("Duplicate media identity".into());
    }
    picture(row, medium)?;
    Ok(row.clone())
}
fn verify_dimensions(row: &V, size: (u32, u32)) -> Result<()> {
    for (field, n) in [("thumbWidth", size.0), ("thumbHeight", size.1)] {
        if !row[field].is_null() && row[field] != n {
            return Err("Stored dimensions differ from source. Recheck the picture".into());
        }
    }
    Ok(())
}
fn revision(row: &V, pin: i32, input: &[u8], crop: Crop, output: &[u8]) -> String {
    let old = FIELDS.map(|f| &row[f]);
    let Crop(x, y, w, h) = crop;
    digest(
        json!([pin, old, [x, y, w, h], digest(input), digest(output)])
            .to_string()
            .as_bytes(),
    )
}
fn compare(old: &V, now: &V, patch: &V) -> Result<()> {
    for field in FIELDS {
        let expected = patch.get(field).unwrap_or(&old[field]);
        if &now[field] != expected {
            return Err(format!("Stale picture or readback mismatch in {field}").into());
        }
    }
    Ok(())
}
fn changes(row: &V, old: &Photo, new: &Photo, crop: Crop) -> V {
    let Crop(_, _, width, height) = crop;
    let mut patch = json!({"thumbName":if old.absolute{new.url.as_str()}else{new.key.as_str()},"thumbWidth":width,"thumbHeight":height});
    // A source credit may point anywhere. Never fetch or change that external URL.
    if row["originalUrl"].as_str() == Some(old.url.as_str()) {
        patch["originalUrl"] = json!(new.url.as_str());
        patch["originalWidth"] = json!(width);
        patch["originalHeight"] = json!(height)
    }
    patch
}
fn guarded_url(old: &V) -> Result<Url> {
    let mut url = Url::parse(&format!("{SITE}/api/admin/db/Medium"))?;
    {
        let mut pairs = url.query_pairs_mut();
        for name in FIELDS {
            match &old[name] {
                V::Null => {
                    pairs.append_pair(&format!("{name}.null"), "true");
                }
                V::String(s) => {
                    pairs.append_pair(name, s);
                }
                V::Number(n) => {
                    pairs.append_pair(name, &n.to_string());
                }
                _ => return Err("Unexpected picture field type".into()),
            }
        }
    }
    Ok(url)
}
fn single(v: &V) -> Result<&V> {
    let rows = v["rows"].as_array().ok_or("Missing administrative rows")?;
    if rows.len() != 1 {
        return Err(
            "Expected exactly one matching row. Check metadata and attachment ownership".into(),
        );
    }
    Ok(&rows[0])
}
async fn bounded(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    if !response.status().is_success() {
        return Err(format!("Request failed with HTTP {}", response.status()).into());
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err("Response too large".into());
    }
    let mut data = Vec::new();
    while let Some(block) = response.chunk().await? {
        if block.len() > limit - data.len() {
            return Err("Response too large".into());
        }
        data.extend_from_slice(&block);
    }
    Ok(data)
}
struct Api(Client);
impl Api {
    fn new() -> Result<Self> {
        if cfg!(test) || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err("Network disabled. Use --input for local previews".into());
        }
        Ok(Self(
            Client::builder()
                .user_agent("chronopin-media/2.0")
                .timeout(Duration::from_secs(35))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        ))
    }
    async fn image(&self, photo: &Photo) -> Result<Vec<u8>> {
        bounded(
            self.0
                .get(photo.url.clone())
                .header("Cache-Control", "no-cache")
                .send()
                .await?,
            MAX,
        )
        .await
    }
    async fn pin(&self, pin: i32, medium: i32) -> Result<V> {
        let response = self
            .0
            .get(format!("{SITE}/api/pins/{pin}"))
            .header("Cache-Control", "no-cache")
            .send()
            .await?;
        selected(
            &serde_json::from_slice(&bounded(response, 12 * 1024 * 1024).await?)?,
            pin,
            medium,
        )
    }
    async fn admin(&self, token: &str, method: Method, url: Url, body: Option<&V>) -> Result<V> {
        if url.origin() != Url::parse(SITE)?.origin() || !url.path().starts_with("/api/admin/") {
            return Err("Unexpected admin endpoint".into());
        }
        let mut request = self
            .0
            .request(method, url)
            .bearer_auth(token)
            .header("Cache-Control", "no-cache");
        if let Some(v) = body {
            request = request.json(v)
        }
        let response = request.send().await.map_err(|_| "Admin request failed")?;
        Ok(serde_json::from_slice(
            &bounded(response, 1024 * 1024).await?,
        )?)
    }
    async fn check(&self, token: &str, pin: i32, medium: i32, old: &V) -> Result<()> {
        let links=self.admin(token,Method::GET,Url::parse(&format!("{SITE}/api/admin/db/PinMedium?mediumId={medium}&utcDeletedDateTime.null=true&limit=2"))?,None).await?;
        if single(&links)?["pinId"] != pin {
            return Err("Medium belongs to another pin".into());
        }
        let live = self
            .admin(
                token,
                Method::GET,
                Url::parse(&format!("{SITE}/api/admin/db/Medium?id={medium}"))?,
                None,
            )
            .await?;
        compare(old, single(&live)?, &V::Null)
    }
}
fn token(path: Option<&str>) -> Result<String> {
    let raw = match path {
        Some(file) => fs::read_to_string(file)?,
        None => match env::var("CHRONOPIN_ADMIN_TOKEN") {
            Ok(s) => s,
            Err(_) => fs::read_to_string(".scrape/admin.token")?,
        },
    };
    let raw = raw.trim();
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Invalid admin token".into());
    }
    Ok(raw.to_owned())
}
async fn upload(store: &dyn ObjectStore, photo: &Photo, bytes: &[u8]) -> Result<()> {
    let key = ObjectPath::parse(&photo.key)?;
    let mut options = PutOptions {
        mode: PutMode::Create,
        ..Default::default()
    };
    options
        .attributes
        .insert(Attribute::ContentType, "image/webp".into());
    options.attributes.insert(
        Attribute::CacheControl,
        "public, max-age=31536000, immutable".into(),
    );
    match store.put_opts(&key, bytes.to_owned().into(), options).await {
        Ok(_) | Err(object_store::Error::AlreadyExists { .. }) => {}
        Err(_) => return Err("Could not create Azure thumbnail".into()),
    }
    let saved = store
        .get(&key)
        .await
        .map_err(|_| "Azure thumbnail unavailable")?;
    if saved.meta.size != bytes.len() as u64
        || saved
            .bytes()
            .await
            .map_err(|_| "Azure verification failed")?
            .as_ref()
            != bytes
    {
        return Err(
            "Stored thumbnail bytes differ. The destination has not been overwritten".into(),
        );
    }
    Ok(())
}
async fn execute(opt: Opt) -> Result<()> {
    let crop = opt.crop;
    let mut remote = None;
    let input = if let Some((pin, medium)) = opt.target {
        let api = Api::new()?;
        let row = api.pin(pin, medium).await?;
        let photo = picture(&row, medium)?;
        let input = api.image(&photo).await?;
        remote = Some((api, pin, medium, row, photo));
        input
    } else {
        local(opt.input.as_deref().ok_or(HELP)?)?
    };
    let image = decode(&input)?;
    let size = image.dimensions();
    if let Some((_, _, _, row, _)) = &remote {
        verify_dimensions(row, size)?
    }
    let output = crop.encode(&image)?;
    drop(image);
    let hash = digest(&output);
    println!(
        "{}x{} -> {}x{} lossless WebP  sha256 {hash}",
        size.0, size.1, crop.2, crop.3
    );
    if let Some(path) = &opt.out {
        save(path, &output)?;
        println!("Saved {path}")
    }
    let Some((api, pin, medium, row, source)) = remote else {
        return Ok(());
    };
    let revision = revision(&row, pin, &input, crop, &output);
    let Some(expected) = opt.expected else {
        println!(
            "Review the preview, then repeat the same pin, medium and box with --apply --expect {revision}"
        );
        return Ok(());
    };
    if expected != revision {
        return Err(
            "Preview changed. Regenerate it and review the new crop before applying".into(),
        );
    }
    if env::var("AZURE_STORAGE_ACCOUNT").as_deref() != Ok("chronopin") {
        return Err("Set AZURE_STORAGE_ACCOUNT=chronopin explicitly".into());
    }
    let key = env::var("AZURE_STORAGE_ACCESS_KEY")?;
    if key.trim().is_empty() {
        return Err("Missing Azure access key".into());
    }
    let azure = MicrosoftAzureBuilder::new()
        .with_account("chronopin")
        .with_access_key(key.trim())
        .with_container_name("thumb")
        .build()
        .map_err(|_| "Invalid Azure configuration")?;
    let token = token(opt.token.as_deref())?;
    let dest = source.destination(pin, &hash)?;
    if dest.key == source.key {
        return Err("Already using this image".into());
    }
    let patch = changes(&row, &source, &dest, crop);
    api.check(&token, pin, medium, &row).await?;
    println!(
        "Preserving old thumbnail {} and uploading {}",
        source.key, dest.key
    );
    upload(&azure, &dest, &output).await?;
    if api.image(&dest).await? != output {
        return Err("Public thumbnail readback failed".into());
    }
    if api.image(&source).await? != input {
        return Err("Thumbnail changed during upload. Pin unchanged".into());
    }
    api.check(&token, pin, medium, &row).await?;
    let updated = api
        .admin(&token, Method::PATCH, guarded_url(&row)?, Some(&patch))
        .await?;
    compare(&row, single(&updated)?, &patch)?;
    println!("Updated Medium {medium}. Expiring and checking pin {pin}.");
    api.admin(
        &token,
        Method::POST,
        Url::parse(&format!("{SITE}/api/admin/pins/expire"))?,
        Some(&json!({"ids":[pin]})),
    )
    .await?;
    compare(&row, &api.pin(pin, medium).await?, &patch)?;
    println!("Verified thumbnail {} and existing credit", dest.key);
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.as_slice() == ["--help"] || args.as_slice() == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    execute(parse(args)?).await
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> V {
        json!({"id":41,"type":"1","thumbName":"folder/a.png","thumbWidth":9,"thumbHeight":8,"originalUrl":"https://outside.example/a.jpg","originalWidth":2400,"originalHeight":1600,"authorName":"A & B","authorUrl":"https://outside.example/a?ref=1&x=2"})
    }
    #[test]
    fn crop_preserves_alpha_and_edges() -> Result<()> {
        let photo = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(9, 8, |x, y| {
            image::Rgba([x as u8, y as u8, 255, 100])
        }));
        let bytes = Crop::parse("2,3,7,5")?.encode(&photo)?;
        let result = decode(&bytes)?;
        assert_eq!(result.dimensions(), (7, 5));
        assert_eq!(result.get_pixel(0, 0), photo.get_pixel(2, 3));
        assert_eq!(result.get_pixel(6, 4), photo.get_pixel(8, 7));
        for raw in [
            "-1,0,5,1",
            "1,2,3",
            "1,2,3,4,5",
            "1,2,3,0",
            "1,2,3.2,1",
            "4294967295,2,3,4",
            "0,0,10,8",
        ] {
            assert!(
                Crop::parse(raw)
                    .and_then(|crop| crop.encode(&photo))
                    .is_err()
            )
        }
        Ok(())
    }
    #[test]
    fn strict_sources_and_ids() {
        for raw in [
            "http://img.chronopin.com/thumb/x",
            "https://img.chronopin.com.evil.example/thumb/x",
            "//example.org/x",
            "https://127.0.0.1/a",
            "https://user@img.chronopin.com/thumb/a",
            "x\\y",
            "a/%2e%2e/b",
            "a/%252e%252e/b",
            "/abs",
            "x?sig=1",
            "x%2fy",
            "a#b",
            "data:image/png",
            "../x",
        ] {
            assert!(Photo::parse(raw).is_err(), "{raw}")
        }
        assert!(selected(&json!({"id":4,"media":[row(),row()]}), 4, 41).is_err());
        assert!(picture(&json!({"id":41,"type":"3","thumbName":"video.png"}), 41).is_err());
        assert!(verify_dimensions(&row(), (8, 9)).is_err());
        assert!(Api::new().is_err())
    }
    #[test]
    fn flags_guard_writes() {
        let opts = |s: &str| parse(s.split_whitespace().map(str::to_owned));
        assert!(opts("--input old.jpg --box 0,0,8,8 --out preview.webp").is_ok());
        assert!(opts("--pin 12 --medium 1 --box 0,0,8,8 --out preview.webp").is_ok());
        assert!(opts("--input a.jpg --box 0,0,1,1 --apply").is_err());
        assert!(opts("--pin 1 --medium 1 --apply --box 0,0,1,1").is_err());
        assert!(opts("--pin 1 --medium 1 --pin 2 --box 0,0,1,1 --out a.webp").is_err());
        assert!(
            opts(&format!(
                "--pin 1 --medium 1 --apply --box 0,0,1,1 --expect {}",
                "f".repeat(64)
            ))
            .is_ok()
        )
    }
    #[test]
    fn metadata_and_concurrency() -> Result<()> {
        let mut before = row();
        let old = picture(&before, 41)?;
        let dest = old.destination(12, &digest(b"fixture"))?;
        assert!(dest.key.starts_with("folder/centered-12-"));
        let crop = Crop(2, 3, 7, 5);
        let patch = changes(&before, &old, &dest, crop);
        assert_eq!(
            patch,
            json!({"thumbName":dest.key,"thumbWidth":7,"thumbHeight":5})
        );
        let mut after = before.clone();
        after
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        compare(&before, &after, &patch)?;
        after["authorName"] = json!("New credit");
        assert!(compare(&before, &after, &patch).is_err());
        let version = revision(&before, 12, b"old", crop, b"new");
        assert_ne!(version, revision(&before, 12, b"replaced", crop, b"new"));
        assert_ne!(
            version,
            revision(&before, 12, b"old", Crop(0, 0, 7, 5), b"new")
        );
        before["originalUrl"] = json!(old.url.as_str());
        before["thumbName"] = before["originalUrl"].clone();
        let absolute = picture(&before, 41)?;
        let both = changes(&before, &absolute, &dest, crop);
        assert_eq!(both["thumbName"], dest.url.as_str());
        assert_eq!(both["originalUrl"], both["thumbName"]);
        assert_eq!(both["originalHeight"], 5);
        before["originalWidth"] = V::Null;
        let guard = guarded_url(&before)?;
        let filters = guard.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
        assert_eq!(filters["authorName"], "A & B");
        assert_eq!(filters["originalWidth.null"], "true");
        assert!(single(&json!({"rows":[]})).is_err());
        Ok(())
    }
    #[tokio::test]
    async fn immutable_creation() -> Result<()> {
        let store = object_store::memory::InMemory::new();
        let photo = Photo::parse("test.webp")?;
        upload(&store, &photo, b"original").await?;
        upload(&store, &photo, b"original").await?;
        assert!(upload(&store, &photo, b"replaced").await.is_err());
        upload(&store, &photo, b"original").await?;
        Ok(())
    }
}
