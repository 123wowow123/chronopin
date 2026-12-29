use super::*;
use scraper::{Html, Selector};
use sha2::{Digest, Sha256};
use url::Url;
#[path = "../../media/remote.rs"]
pub(crate) mod remote;
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}
pub(crate) fn https(input: &str) -> Result<Url> {
    let u = remote::address(input).map_err(|_| "Expected a public URL")?;
    if u.scheme() != "https" {
        return Err("Expected HTTPS".into());
    }
    Ok(u)
}
pub(super) fn meta(base: &Url, html: &str) -> Option<Url> {
    let doc = Html::parse_document(html);
    let selector = Selector::parse("meta[content]").unwrap();
    for key in [
        "og:image:secure_url",
        "og:image",
        "twitter:image",
        "twitter:image:src",
    ] {
        for tag in doc.select(&selector) {
            if let Some(name) = tag.attr("property").or_else(|| tag.attr("name"))
                && name.eq_ignore_ascii_case(key)
                && let Ok(u) = base.join(tag.attr("content")?.trim())
                && let Ok(url) = https(u.as_str())
            {
                return Some(url);
            }
        }
    }
    None
}
pub(crate) async fn download(url: Url, max: usize) -> Result<(Url, Vec<u8>)> {
    let wiki = url
        .domain()
        .is_some_and(|host| host.ends_with(".wikimedia.org") || host.ends_with(".wikipedia.org"));
    if wiki {
        tokio::time::sleep(Duration::from_secs(3)).await
    }
    let (target, data) = remote::bounded(url, max)
        .await
        .map_err(|s| format!("Remote read failed ({s})"))?;
    if target.scheme() != "https" {
        return Err("Insecure redirect".into());
    }
    Ok((target, data))
}
pub(crate) async fn prepare_entry(v: &Value, auto: bool) -> Result<(Value, Vec<u8>)> {
    let key = text(v, "key")?;
    let page = https(text(v, "pageUrl")?)?;
    let (image, credit) = if auto {
        let (base, body) = download(page.clone(), 2 * 1024 * 1024).await?;
        let image = meta(&base, &String::from_utf8_lossy(&body)).ok_or("No preview image")?;
        let host = page.domain().unwrap().trim_start_matches("www.");
        (image, format!("Photo: {host} (official page)"))
    } else {
        (https(text(v, "imageUrl")?)?, text(v, "credit")?.to_owned())
    };
    if auto && image.path().to_lowercase().ends_with(".gif") {
        return Err("Unsupported animation".into());
    }
    let bytes = if let Some(file) = v.get("file").and_then(Value::as_str).filter(|_| !auto) {
        if fs::metadata(file)?.len() > MAX as u64 {
            return Err("Photo too large".into());
        }
        fs::read(file)?
    } else {
        download(image.clone(), MAX).await?.1
    };
    let img = decode(bytes)?;
    let (minw, minh) = if auto { (700, 400) } else { (800, 450) };
    if img.width() < minw || img.height() < minh {
        return Err("Photo too small".into());
    }
    let bytes = webp(&img, 1600)?;
    if bytes.len() > MAX {
        return Err("Encoded photo too large".into());
    }
    let (w, h) = ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()?
        .into_dimensions()?;
    let hash = hex::encode(Sha256::digest(&bytes));
    let data = json!({"key":key,"width":w,"height":h,"credit":credit,"sourceUrl":page.as_str(),"imageSourceUrl":image.as_str(),"sha256":hash});
    Ok((data, bytes))
}
// Reserve the catalog update before storing any blobs. Container builds mount
// the default catalog read-only. A failed validation must release the slot.
struct PendingCatalog {
    path: PathBuf,
    writer: fs::File,
    published: bool,
}
impl PendingCatalog {
    fn reserve(manifest: &Path) -> Result<Self> {
        let path = manifest.with_extension("json.part");
        let writer = fs::File::create_new(&path).map_err(|e| {
            format!(
                "{}: {e}. Use --catalog with a writable, unclaimed directory.",
                path.display()
            )
        })?;
        Ok(Self {
            path,
            writer,
            published: false,
        })
    }
    fn publish(mut self, manifest: &Path, photos: &[Value]) -> Result<()> {
        serde_json::to_writer_pretty(&mut self.writer, photos)?;
        self.writer.sync_all()?;
        fs::rename(&self.path, manifest)?;
        self.published = true;
        Ok(())
    }
}
impl Drop for PendingCatalog {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(crate) async fn run(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let auto = cmd == "activities:photos";
    let mut files = vec![];
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if !a.starts_with("--") {
            files.push(a);
            continue;
        }
        rest.push(a.clone());
        if matches!(a.as_str(), "--catalog" | "--dir" | "--prefix") {
            rest.push(it.next().ok_or("Missing option value")?.clone())
        }
    }
    if auto != files.is_empty() {
        return Err("Use input files only with activities:photos:import".into());
    }
    let flags = parse(&rest, &["dry-run"], &["catalog", "dir", "prefix"])?;
    let dry = flags.contains_key("dry-run");
    let data = flags
        .get("catalog")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("src/server/data"));
    let manifest = data.join("activityPhotos.json");
    let read =
        |p: &Path| -> Result<Vec<Value>> { Ok(serde_json::from_reader(fs::File::open(p)?)?) };
    let pending = if dry {
        None
    } else {
        Some(PendingCatalog::reserve(&manifest)?)
    };
    let mut photos = if manifest.exists() {
        read(&manifest)?
    } else {
        vec![]
    };
    let mut done = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    let mut urls = BTreeSet::new();
    for p in &photos {
        done.insert(text(p, "key")?.to_owned());
        if let Some(h) = p["sha256"].as_str() {
            hashes.insert(h.to_owned());
        }
        if let Some(u) = p["imageSourceUrl"].as_str() {
            urls.insert(u.to_owned());
        }
    }
    let mut keys = BTreeSet::new();
    let mut inputs = vec![];
    for item in read(&data.join("activities.json"))? {
        let key = format!("{}/{}", text(&item, "citySlug")?, text(&item, "slug")?);
        if !valid(&key)
            || key.split('/').count() != 2
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/-_".contains(c))
        {
            return Err(format!("Bad activity key {key}").into());
        }
        keys.insert(key.clone());
        if auto && !done.contains(&key) {
            inputs.push(json!({"key":key,"pageUrl":item["sourceUrl"]}))
        }
    }
    for file in files {
        inputs.extend(read(Path::new(file))?)
    }
    let prefix = flags
        .get("prefix")
        .cloned()
        .or_else(|| env::var("NEXT_PUBLIC_THUMB_URL_PREFIX").ok())
        .unwrap_or_else(|| PROD.into());
    let base = https(&prefix)?;
    if base.query().is_some() || base.fragment().is_some() {
        return Err("Invalid prefix".into());
    }
    let store = if dry {
        None
    } else {
        Some(store(&flags, false)?)
    };
    let mut failed = 0;
    let mut added = vec![];
    let mut banners = BTreeSet::new();
    for v in inputs {
        let key = text(&v, "key")?;
        if !keys.contains(key) {
            return Err(format!("Unknown activity {key}").into());
        }
        if done.contains(key) {
            continue;
        }
        let (mut row, bytes) = match prepare_entry(&v, auto).await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{key}: {e}");
                failed += 1;
                continue;
            }
        };
        let hash = text(&row, "sha256")?.to_owned();
        let url = text(&row, "imageSourceUrl")?;
        if auto && !urls.insert(url.to_owned()) {
            banners.insert(url.to_owned());
            continue;
        }
        if !hashes.insert(hash.clone()) {
            eprintln!("{key}: duplicate picture");
            continue;
        }
        let name = format!("activity-images/{key}-{}.webp", &hash[..16]);
        if let Some(s) = &store
            && !s.save(&name, bytes, "image/webp", false).await?
            && hex::encode(Sha256::digest(s.read(&name).await?)) != hash
        {
            return Err(format!("Object checksum mismatch {name}").into());
        }
        row["image"] = json!(format!("{}/{name}", prefix.trim_end_matches('/')));
        done.insert(key.to_owned());
        added.push(row);
    }
    added.retain(|p| !banners.contains(p["imageSourceUrl"].as_str().unwrap()));
    let count = added.len();
    if let Some(pending) = pending
        && count > 0
    {
        photos.extend(added);
        photos.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
        pending.publish(&manifest, &photos)?;
    }
    println!(
        "{count} photos {}, {failed} failed",
        if dry { "validated" } else { "recorded" }
    );
    if failed > 0 {
        return Err("Review failed downloads".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview() {
        let base = https("https://www.example.org/path/").unwrap();
        let html = r#"<meta name="twitter:image" content="fallback"><meta content="../photo.jpg?a=1&amp;b=2" property="og:image">"#;
        assert_eq!(
            meta(&base, html).unwrap().as_str(),
            "https://www.example.org/photo.jpg?a=1&b=2"
        );
        assert!(
            meta(
                &base,
                r#"<meta name="og:image" content="http://localhost/test">"#
            )
            .is_none()
        )
    }
}
