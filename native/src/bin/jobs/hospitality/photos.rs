use super::*;
use image::{DynamicImage, imageops::FilterType::Lanczos3};
use media::activity_photos::{download, https};
use sha2::{Digest, Sha256};
use std::io::Cursor;
pub(super) fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub(super) fn webp(img: &DynamicImage, w: u32, h: u32) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(vec![]);
    if img.width() > w || img.height() > h {
        img.resize(w, h, Lanczos3)
            .write_to(&mut buf, image::ImageFormat::WebP)?
    } else {
        img.write_to(&mut buf, image::ImageFormat::WebP)?
    }
    Ok(buf.into_inner())
}
pub(super) async fn fetch(url: &str, f: &Flags) -> Result<Vec<u8>> {
    let target = https(url)?;
    if let Some(folder) = f.get("fixtures") {
        return Ok(fs::read(Path::new(folder).join(hash(url.as_bytes())))?);
    }
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err("Offline mode requires fixtures".into());
    }
    let (actual, data) = download(target.clone(), 16 * 1024 * 1024).await?;
    if actual != target {
        return Err("Unexpected photo redirect".into());
    }
    Ok(data)
}
pub(super) async fn verify(p: &mut Value, f: &Flags) -> Result<()> {
    let url = string(p, "url")?;
    let u = https(url)?;
    if !matches!(
        u.domain(),
        Some("chronopin.blob.core.windows.net" | "img.chronopin.com")
    ) || u.port().is_some()
        || !u.path().starts_with("/thumb/")
        || !values::http(string(p, "sourcePage")?)
    {
        return Err("Unsupported photo or credit URL".into());
    }
    string(p, "credit")?;
    let bytes = fetch(url, f).await?;
    let digest = hash(&bytes);
    let img = media::decode(bytes)?;
    for (k, v) in [
        ("sha256", json!(digest)),
        ("width", json!(img.width())),
        ("height", json!(img.height())),
    ] {
        if !p[k].is_null() && p[k] != v {
            return Err(format!("Photo {k} differs").into());
        }
        p[k] = v;
    }
    Ok(())
}
pub(super) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn credit(v: &Value) -> Result<(String, String)> {
    let caption = [
        string(v, "imageCredit")?,
        v["imageNote"].as_str().unwrap_or_default(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let source = string(v, "imageSourceUrl")?;
    if !values::http(source) {
        return Err("Bad credit source".into());
    }
    let license = match (v["license"].as_str(), v["licenseUrl"].as_str()) {
        (Some(l), Some(u)) if values::http(u) => {
            format!(r#" · <a href="{}">{}</a>"#, escape(u), escape(l))
        }
        _ => String::new(),
    };
    let html = format!(
        r#"<p data-restaurant-image-credit="true"><a href="{}">{}</a>{license}.</p>"#,
        escape(source),
        escape(&caption)
    );
    Ok((caption, html))
}
pub(super) async fn backfill(db: &mut Client, root: &Path, f: &Flags) -> Result<()> {
    let items = input(root, f, "scripts/restaurants/mediaBackfill.json")?;
    let mut plans = vec![];
    for v in rows(&items)? {
        let mut photo =
            json!({"url":v["image"],"credit":v["imageCredit"],"sourcePage":v["imageSourceUrl"]});
        verify(&mut photo, f).await?;
        plans.push((v, photo, credit(v)?));
    }
    let tx = db.transaction().await?;
    tx.execute("SELECT pg_advisory_xact_lock(731906)", &[])
        .await?;
    let remove = regex::Regex::new(r#"(?s)<p data-restaurant-image-credit="true">.*?</p>"#)?;
    let mut ids = vec![];
    for (v, p, (caption, html)) in plans {
        let Some(pin)=tx.query_opt(r#"SELECT id,"longFormSummary" FROM "Pin" WHERE "sourceUrl"=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&string(v,"pinSourceUrl")?]).await? else{continue};
        let id = pin.get::<_, i32>(0);
        let old = pin.get::<_, Option<String>>(1).unwrap_or_default();
        let linked=tx.query(r#"SELECT m.id,m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m.type='1'"#,&[&id]).await?;
        let image = string(v, "image")?;
        let author = string(v, "imageSourceUrl")?;
        let matching = linked
            .iter()
            .find(|r| r.get::<_, Option<&str>>(1) == Some(image));
        if !linked.is_empty() && matching.is_none() {
            continue;
        }
        let summary = remove.replace_all(&old, "").into_owned() + &html;
        if f.contains_key("apply") {
            if old != summary {
                tx.execute(
                    r#"UPDATE "Pin" SET "longFormSummary"=$1 WHERE id=$2"#,
                    &[&summary, &id],
                )
                .await?;
            }
            if let Some(r) = matching {
                tx.execute(
                    r#"UPDATE "Medium" SET "authorName"=$1,"authorUrl"=$2 WHERE id=$3"#,
                    &[&caption, &author, &r.get::<_, i32>(0)],
                )
                .await?;
            } else {
                let w = p["width"].as_i64().unwrap() as i32;
                let h = p["height"].as_i64().unwrap() as i32;
                tx.execute(r#"WITH m AS (INSERT INTO "Medium" (type,"thumbName","thumbWidth","thumbHeight","originalUrl","originalWidth","originalHeight","authorName","authorUrl") VALUES ('1',$1,$2,$3,$1,$2,$3,$4,$5) RETURNING id) INSERT INTO "PinMedium" ("pinId","mediumId") SELECT $6,id FROM m"#,&[&image,&w,&h,&caption,&author,&id]).await?;
            }
        }
        ids.push(id)
    }
    if f.contains_key("apply") {
        tx.commit().await?
    } else {
        tx.rollback().await?
    }
    println!("{}", json!({"eligible":ids}));
    Ok(())
}
fn safe(name: &str) -> bool {
    name.split('/').all(|s| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    })
}
pub(super) async fn upload(f: &Flags, base: &str, bytes: Vec<u8>, dish: bool) -> Result<Value> {
    if !safe(base) {
        return Err("Unsafe blob prefix".into());
    }
    let img = media::decode(bytes.clone())?;
    let name = format!("{base}-{}.webp", &hash(&bytes)[..16]);
    let prefix = f.get("public-url").map(String::as_str).unwrap_or(if dish {
        "https://img.chronopin.com/thumb"
    } else {
        "https://chronopin.blob.core.windows.net/thumb"
    });
    let url = format!("{}/{name}", prefix.trim_end_matches('/'));
    https(&url)?;
    if f.contains_key("apply") {
        let store = media::store(f, false)?;
        store
            .save(&name, bytes.clone(), "image/webp", false)
            .await?;
        if store.read(&name).await? != bytes
            || (!f.contains_key("dir") && fetch(&url, f).await? != bytes)
        {
            return Err("Blob readback failed".into());
        }
        if dish {
            for w in [240, 640, 1280] {
                let data = webp(&img, w, img.height())?;
                let target = format!("r/v1/{w}/{name}");
                store
                    .save(&target, data.clone(), "image/webp", false)
                    .await?;
                if store.read(&target).await? != data {
                    return Err("Rendition mismatch".into());
                }
            }
        }
    }
    Ok(json!({"src":url,"width":img.width(),"height":img.height(),"blob":name}))
}
fn collect(dir: &Path, dish: bool, files: &mut Vec<PathBuf>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            collect(&e.path(), dish, files)?
        } else if e.file_type()?.is_file()
            && e.path()
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| {
                    s.eq_ignore_ascii_case("webp")
                        || dish && matches!(s.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")
                })
        {
            files.push(e.path())
        }
    }
    Ok(())
}
fn replace(v: &mut Value, map: &BTreeMap<String, Value>) {
    match v {
        Value::Array(a) => {
            for x in a {
                replace(x, map)
            }
        }
        Value::Object(o) => {
            for x in o.values_mut() {
                replace(x, map)
            }
        }
        Value::String(s) => {
            if let Some(new) = map.get(s) {
                *v = new.clone()
            }
        }
        _ => (),
    }
}
pub(super) async fn uploads(db: &mut Client, root: &Path, cmd: &str, f: &Flags) -> Result<()> {
    let dish = cmd.ends_with("dishes");
    let special = cmd.ends_with("specials");
    let public = root.join("public");
    if !dish && f.contains_key("apply") && !f.contains_key("out") {
        return Err("Catalog migration requires --out FILE".into());
    }
    if !dish && !special && !public.join("restaurant-images").exists() {
        println!("No local restaurant-images directory");
        return Ok(());
    }
    let mut files = vec![];
    let mut catalogs = BTreeMap::new();
    if dish {
        let input = Path::new(f.get("input").ok_or("Pass --input FILE or DIR")?);
        if input.is_dir() {
            collect(input, true, &mut files)?
        } else {
            files.push(input.into())
        }
    } else {
        let paths = [
            "src/server/data/restaurantMenus.json",
            "src/server/data/restaurantSpecials.json",
            "src/server/data/topRestaurants.json",
            "src/server/data/regionalRestaurants.json",
            "scripts/restaurants/mediaBackfill.json",
            "scripts/backup/seedPins.json",
        ];
        for p in paths.iter().take(if special { 2 } else { 6 }) {
            let data = read(root.join(p))?;
            if special {
                for row in rows(&data)? {
                    if let Some(src) = row["photo"]["src"]
                        .as_str()
                        .and_then(|s| s.strip_prefix("/restaurant-images/"))
                    {
                        if !safe(src) {
                            return Err("Unsafe local path".into());
                        }
                        files.push(public.join("restaurant-images").join(src))
                    }
                }
            }
            catalogs.insert(*p, data);
        }
        if !special {
            collect(&public.join("restaurant-images"), false, &mut files)?
        }
    }
    files.sort();
    files.dedup();
    let mut records = vec![];
    let mut mapping = BTreeMap::new();
    for path in files {
        let data = fs::read(&path)?;
        let (base, bytes) = if dish {
            let prefix = match f.get("prefix").map(String::as_str).unwrap_or("auto") {
                "auto" => format!(
                    "restaurant-dishes/{}",
                    path.parent()
                        .and_then(Path::file_name)
                        .and_then(|s| s.to_str())
                        .ok_or("Missing venue directory")?
                ),
                p => p.to_string(),
            };
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("Invalid filename")?
                .replace(
                    |c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_',
                    "-",
                );
            (
                format!("{prefix}/{stem}"),
                webp(&media::decode(data)?, 1200, 1200)?,
            )
        } else {
            if image::guess_format(&data)? != image::ImageFormat::WebP {
                return Err("WebP required".into());
            }
            (
                path.strip_prefix(&public)?
                    .with_extension("")
                    .display()
                    .to_string(),
                data,
            )
        };
        let mut result = upload(f, &base, bytes, dish).await?;
        result["file"] = json!(path);
        if !dish {
            mapping.insert(format!("/{base}.webp"), result["src"].clone());
        }
        records.push(result)
    }
    for data in catalogs.values_mut() {
        replace(data, &mapping)
    }
    let report = Value::Object(serde_json::Map::from_iter([
        ("photos".into(), Value::Array(records)),
        (
            "catalogs".into(),
            Value::Object(
                catalogs
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            ),
        ),
    ]));
    if let Some(p) = f.get("out") {
        save(p, &report)?
    } else {
        println!("{}", report["photos"])
    }
    if cmd.ends_with("pins") && f.contains_key("apply") && !f.contains_key("dir") {
        let tx = db.transaction().await?;
        for (old, new) in mapping {
            let url = new.as_str().ok_or("Invalid replacement")?;
            tx.execute(r#"UPDATE "Medium" SET "thumbName"=CASE WHEN "thumbName"=$1 THEN $2 ELSE "thumbName" END,"originalUrl"=CASE WHEN "originalUrl"=$1 THEN $2 ELSE "originalUrl" END WHERE "thumbName"=$1 OR "originalUrl"=$1"#,&[&old,&url]).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
fn upsert(rows: &mut Vec<Value>, row: Value, key: &str) -> Result<()> {
    string(&row, key)?;
    if let Some(found) = rows.iter_mut().find(|x| x[key] == row[key]) {
        *found = row
    } else {
        rows.push(row)
    }
    Ok(())
}
pub(super) async fn merge(root: &Path, f: &Flags) -> Result<()> {
    let out = f
        .get("out")
        .ok_or("Pass --out FILE for the merged catalogs")?;
    if Path::new(out).exists() {
        return Err("Output file exists".into());
    }
    let load = |name: &str| -> Result<Vec<Value>> {
        Ok(serde_json::from_reader(fs::File::open(
            root.join("src/server/data").join(name),
        )?)?)
    };
    let mut tiles = load("regionalRestaurants.json")?;
    let mut specials = load("restaurantSpecials.json")?;
    let mut details = load("restaurantDetails.json")?;
    for entry in fs::read_dir(f.get("input").ok_or("Pass --input DIR")?)? {
        let dir = entry?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        let region = dir
            .file_name()
            .into_string()
            .map_err(|_| "Invalid region")?;
        for kind in ["top-photos", "openings", "specials", "details"] {
            let path = dir.path().join(format!("{kind}.json"));
            if !path.exists() {
                continue;
            }
            for row in rows(&read(path)?)? {
                let mut v = row.clone();
                if kind == "details" {
                    upsert(&mut details, v, "pinSourceUrl")?;
                    continue;
                }
                let slug = row["slug"].as_str().unwrap_or("venue");
                let special = kind == "specials";
                let url = if special {
                    &v["photo"]["originalUrl"]
                } else {
                    &v["imageSourceUrl"]
                };
                let folder = if kind == "top-photos" { "top" } else { kind };
                let src = if let Some(url) = url.as_str() {
                    let data = webp(&media::decode(fetch(url, f).await?)?, 1200, u32::MAX)?;
                    upload(
                        f,
                        &format!("restaurant-images/{region}/{folder}/{slug}"),
                        data,
                        false,
                    )
                    .await?["src"]
                        .clone()
                } else {
                    Value::Null
                };
                match kind {
                    "top-photos" => {
                        let existing = tiles
                            .iter_mut()
                            .find(|r| {
                                r["slug"] == slug && r["kind"] == "top" && r["regionSlug"] == region
                            })
                            .ok_or("Unknown top pick")?;
                        if !src.is_null() {
                            existing["image"] = src;
                            for k in ["imageSourceUrl", "imageCredit", "imageNote"] {
                                existing[k] = v[k].clone()
                            }
                        }
                    }
                    "openings" => {
                        v["kind"] = json!("opening");
                        v["image"] = src;
                        v["regionSlug"] = json!(region);
                        upsert(&mut tiles, v, "sourceUrl")?
                    }
                    _ => {
                        if !src.is_null() {
                            v["photo"]["src"] = src
                        }
                        v.as_object_mut().ok_or("Invalid venue")?.retain(|k, v| {
                            !v.is_null()
                                || !matches!(
                                    k.as_str(),
                                    "photo" | "review" | "location" | "lunchNote"
                                )
                        });
                        restaurants::profile(&v, true, Some(&region))
                            .map_err(|e| format!("Invalid venue {slug}: {e}"))?;
                        upsert(&mut specials, v, "pinSourceUrl")?
                    }
                }
            }
        }
    }
    save(
        out,
        &json!({"regionalRestaurants":tiles,"restaurantSpecials":specials,"restaurantDetails":details}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captions_and_exact_replacements() -> Result<()> {
        let (_, html) = credit(
            &json!({"imageCredit":"A & B","imageSourceUrl":"https://example.org/?q=a&b","license":"<free>","licenseUrl":"https://example.org/license"}),
        )?;
        assert!(html.contains("A &amp; B") && html.contains("&lt;free&gt;"));
        let mut x = json!({"values":["/old","/older"]});
        replace(&mut x, &BTreeMap::from([("/old".into(), json!("new"))]));
        assert_eq!(x["values"], json!(["new", "/older"]));
        assert!(!safe("ok/../bad"));
        Ok(())
    }
    #[tokio::test]
    async fn local_dish_renditions() -> Result<()> {
        let dir = env::temp_dir().join(format!("chronopin-dish-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let f = Flags::from([
            ("dir".into(), dir.display().to_string()),
            ("apply".into(), String::new()),
        ]);
        let data = webp(&DynamicImage::new_rgb8(1400, 700), 1200, 1200)?;
        let v = upload(&f, "restaurant-dishes/venue/a", data.clone(), true).await?;
        assert_eq!(v["height"], 600);
        assert_eq!(
            upload(&f, "restaurant-dishes/venue/a", data, true).await?,
            v
        );
        let file = dir.join("r/v1/240").join(string(&v, "blob")?);
        assert_eq!(media::decode(fs::read(file)?)?.width(), 240);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
