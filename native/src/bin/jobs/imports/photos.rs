use super::*;
use sha2::{Digest, Sha256};
use std::io::Cursor;
#[path = "../../../media/remote.rs"]
#[allow(dead_code)]
pub(crate) mod remote;

fn source(root: &Path, entry: &Value) -> Result<PathBuf> {
    let filename = entry["file"].as_str().ok_or("Missing file")?;
    let path = root.join(filename).canonicalize()?;
    if !path.starts_with(root) || !path.is_file() || path.metadata()?.len() > 12 * 1024 * 1024 {
        return Err("Invalid image path or size".into());
    }
    Ok(path)
}
pub(crate) fn normalize(bytes: Vec<u8>, kind: &str, whole: bool) -> Result<Vec<u8>> {
    let image = media::decode(bytes)?;
    if image.width() < 120 || image.height() < 120 {
        return Err("Image is too small".into());
    }
    let mut out = Cursor::new(Vec::new());
    if kind == "competitor" {
        tile(image, whole).write_to(&mut out, image::ImageFormat::WebP)?;
    } else {
        let resized = if kind == "person" {
            if image.height() > image.width() {
                image
                    .crop_imm(0, 0, image.width(), image.width())
                    .resize_exact(480, 480, image::imageops::FilterType::Lanczos3)
            } else {
                image.resize_to_fill(480, 480, image::imageops::FilterType::Lanczos3)
            }
        } else {
            image.thumbnail(800, 800)
        };
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&resized.to_rgb8())?;
    }
    Ok(out.into_inner())
}
fn text<'a>(r: &'a Value, k: &str, n: usize) -> Result<&'a str> {
    r[k].as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= n)
        .ok_or_else(|| format!("Invalid {k}").into())
}
fn link<'a>(r: &'a Value, k: &str) -> Result<&'a str> {
    let url = text(r, k, 4000)?;
    if remote::address(url).map_err(|_| "Bad source URL")?.scheme() != "https" {
        return Err("HTTPS required".into());
    }
    Ok(url)
}
fn image_source(row: &Value) -> Result<Option<&str>> {
    if row["imageSource"].is_null() {
        return Ok(None);
    }
    text(row, "imageSource", 2000)?;
    Ok(Some(link(row, "imageSource")?))
}

pub(crate) async fn save_outcome(tx: &Transaction<'_>, pin: i32, row: &Value) -> Result<()> {
    tx.execute(r#"INSERT INTO "PinOutcomePhoto" ("pinId",label,person,kind,"imageUrl","imageSource","authorName","authorUrl") SELECT $1,label,person,kind,"imageUrl","imageSource","authorName","authorUrl" FROM jsonb_populate_record(NULL::"PinOutcomePhoto",$2) ON CONFLICT ("pinId",label) DO UPDATE SET person=excluded.person,kind=excluded.kind,"imageUrl"=excluded."imageUrl","authorName"=excluded."authorName","authorUrl"=excluded."authorUrl","imageSource"=coalesce(excluded."imageSource", CASE WHEN "PinOutcomePhoto"."imageUrl"=excluded."imageUrl" THEN "PinOutcomePhoto"."imageSource" END)"#,&[&pin,row]).await?;
    Ok(())
}
pub(super) async fn run(db: &mut Client, cmd: &str, f: &Flags, apply: bool) -> Result<()> {
    let data = read(Path::new(f.get("file").ok_or("Specify --file")?))?;
    let competitor = cmd == "products:picture-upload";
    let pin = if competitor { 0 } else { id(&data["pinId"])? };
    let rows = data["photos"]
        .as_array()
        .or_else(|| data.as_array())
        .ok_or("Missing photo records")?;
    let root = Path::new(f.get("input").ok_or("Use --input")?).canonicalize()?;
    let target = f
        .get("public-url")
        .ok_or("Use --public-url for the thumb base")?
        .trim_end_matches('/');
    if remote::address(target)
        .map_err(|_| "Invalid public thumb base")?
        .scheme()
        != "https"
        || target.contains(['?', '#'])
    {
        return Err("Invalid public base".into());
    }
    if apply && !f.contains_key("dir") {
        return Err("Select a local store with --dir".into());
    }
    let store = apply.then(|| media::store(f, false)).transpose()?;
    let mut out = vec![];
    let mut catalog = json!({});
    let mut seen = BTreeSet::new();
    for row in rows {
        let kind = if competitor {
            "competitor"
        } else {
            row["kind"].as_str().unwrap_or("person")
        };
        if !competitor && !matches!(kind, "person" | "logo" | "cover") {
            return Err("Unexpected photo kind".into());
        }
        let label = text(row, if competitor { "key" } else { "label" }, 200)?;
        if !seen.insert(label) {
            return Err("Duplicate label".into());
        }
        let person = text(row, if competitor { "name" } else { "person" }, 200)?;
        let bytes = normalize(fs::read(source(&root, row)?)?, kind, row["whole"] == true)?;
        let hash = hex::encode(Sha256::digest(&bytes));
        let name = if competitor {
            format!("competitor-pictures/{hash}.webp")
        } else {
            format!("outcome-photos/{pin}-{hash}.jpg")
        };
        let url = format!("{target}/{name}");
        if competitor {
            catalog[label] = json!({"name":person,"imageUrl":url,"sourceUrl":link(row,"sourceUrl")?,"pageUrl":link(row,"pageUrl")?});
        } else {
            out.push(json!({"label":label,"person":person,"kind":kind,"authorName":text(row,"authorName",300)?,"authorUrl":link(row,"authorUrl")?,"imageSource":image_source(row)?,"imageUrl":url}))
        }
        if let Some(store) = &store {
            store
                .save(
                    &name,
                    bytes.clone(),
                    if competitor {
                        "image/webp"
                    } else {
                        "image/jpeg"
                    },
                    false,
                )
                .await?;
            if store.read(&name).await? != bytes {
                return Err("Stored content did not match".into());
            }
        }
    }
    if apply {
        let tx = db.transaction().await?;
        if competitor {
            products::load(&tx, catalog.clone()).await?;
        } else {
            locked(&tx, pin).await?;
            for row in &out {
                save_outcome(&tx, pin, row).await?;
            }
        }
        tx.commit().await?;
    }
    let plan = if competitor {
        catalog
    } else {
        json!({"pinId":pin,"photos":out})
    };
    if let Some(path) = f.get("out") {
        serde_json::to_writer_pretty(fs::File::create_new(path)?, &plan)?
    }
    println!("{plan}");
    Ok(())
}
#[test]
fn optional_original_source() -> Result<()> {
    assert_eq!(image_source(&json!({}))?, None);
    let source = "https://upload.wikimedia.org/example.jpg";
    assert_eq!(image_source(&json!({"imageSource":source}))?, Some(source));
    for url in ["http://example.org/image", "https://127.0.0.1/file", ""] {
        assert!(image_source(&json!({"imageSource":url})).is_err());
    }
    Ok(())
}
#[test]
fn convert() {
    let mut png = Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(720, 540)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    for kind in ["person", "competitor"] {
        let data = normalize(png.get_ref().clone(), kind, false).unwrap();
        let decoded = image::load_from_memory(&data).unwrap();
        assert_eq!(decoded.width(), if kind == "person" { 480 } else { 320 });
    }
}

#[path = "../../../lettering.rs"]
mod lettering;
use image::{
    DynamicImage, Rgb, RgbImage,
    imageops::{self, FilterType::Lanczos3},
};

fn tile(input: DynamicImage, whole: bool) -> RgbImage {
    let (w, h) = (input.width(), input.height());
    let mut flat = input.into_rgba8();
    for p in flat.pixels_mut() {
        let a = p[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    let flat = DynamicImage::ImageRgba8(flat).into_rgb8();
    let sample = imageops::resize(&flat, 64, 64, Lanczos3);
    let white = sample
        .enumerate_pixels()
        .filter(|(x, y, p)| {
            (*x < 2 || *y < 2 || *x >= 62 || *y >= 62) && p.0.iter().all(|&c| c > 238)
        })
        .count()
        > 347;
    let mut front = DynamicImage::ImageRgb8(flat);
    let (mut bg, bw, bh) = if white {
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (x, y, p) in front.as_rgb8().unwrap().enumerate_pixels() {
            if p.0.iter().any(|&c| c < 241) {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
        if left <= right && top <= bottom {
            front = front.crop_imm(left, top, right - left + 1, bottom - top + 1);
        }
        (RgbImage::from_pixel(320, 216, Rgb([255; 3])), 300, 200)
    } else {
        let mut bg = front.resize_to_fill(320, 216, Lanczos3).into_rgb8();
        if !whole && (1.15..=2.2).contains(&(w as f32 / h as f32)) {
            return bg;
        }
        for c in bg.as_mut() {
            *c = (*c as u16 * 4 / 5) as u8;
        }
        (imageops::blur(&bg, 14.), 320, 216)
    };
    let fg = front.resize(bw, bh, Lanczos3).into_rgb8();
    imageops::replace(
        &mut bg,
        &fg,
        (320 - fg.width() as i64) / 2,
        (216 - fg.height() as i64) / 2,
    );
    bg
}
fn sheets(root: &Path, found: &Value, only: Option<BTreeSet<String>>) -> Result<()> {
    let out = root.join("sheets");
    fs::create_dir_all(&out)?;
    let out = out.canonicalize()?;
    if !out.starts_with(root) {
        return Err("Invalid sheets directory".into());
    }
    let file = out.join("index.json");
    let mut index: Vec<String> = if file.exists() {
        serde_json::from_value(read(&file)?)?
    } else {
        vec![]
    };
    let mut rows = found
        .as_object()
        .ok_or("Expected a keyed photo catalog")?
        .iter()
        .filter(|(k, v)| v["file"].is_string() && only.as_ref().is_none_or(|set| set.contains(*k)))
        .collect::<Vec<_>>();
    rows.sort_by_key(|(k, _)| *k);
    let prefix = if only.is_some() { "redo" } else { "sheet" };
    for (n, batch) in rows.chunks(30).enumerate() {
        let mut canvas = RgbImage::from_pixel(1640, 1644, Rgb([221, 51, 51]));
        for (i, &(key, row)) in batch.iter().enumerate() {
            let id = index.iter().position(|k| k == key).unwrap_or_else(|| {
                index.push(key.clone());
                index.len() - 1
            });
            let (x, y) = ((i % 5 * 328) as i64, (i / 5 * 274) as i64);
            let photo = tile(
                media::decode(fs::read(source(root, row)?)?)?,
                row["whole"] == true,
            );
            imageops::replace(&mut canvas, &photo, x, y);
            let mut caption = RgbImage::from_pixel(320, 50, Rgb([17; 3]));
            lettering::draw_at(
                &mut caption,
                &format!("{id} {}", row["name"].as_str().unwrap_or(key)),
                4.,
                20,
                17.,
                [255; 3],
            );
            lettering::draw_at(
                &mut caption,
                row["title"].as_str().unwrap_or(""),
                4.,
                41,
                13.,
                [153, 204, 255],
            );
            imageops::replace(&mut canvas, &caption, x, y + 216);
        }
        let mut data = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 82).encode_image(&canvas)?;
        save(&out.join(format!("{prefix}-{:02}.jpg", n + 1)), &data)?;
    }
    save(&file, &serde_json::to_vec(&index)?)?;
    println!("{} tiles on {} sheets", rows.len(), rows.len().div_ceil(30));
    Ok(())
}
fn save(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut f = fs::File::create_new(&tmp)?;
    f.write_all(data)?;
    drop(f);
    fs::rename(tmp, path)?;
    Ok(())
}
pub(crate) async fn prepare(cmd: &str, args: &[String]) -> Result<()> {
    let gather = cmd == "products:picture-gather";
    let f = parse(args, &[], &["input", if gather { "file" } else { "only" }])?;
    let root = Path::new(f.get("input").ok_or("Use --input")?).canonicalize()?;
    let file = root.join("found.json");
    if !gather {
        return sheets(
            &root,
            &read(&file)?,
            f.get("only")
                .map(|p| -> Result<BTreeSet<String>> {
                    Ok(serde_json::from_value(read(Path::new(p))?)?)
                })
                .transpose()?,
        );
    }
    let mut found = read(Path::new(f.get("file").ok_or("Use --file")?))?;
    let mut upload = vec![];
    for (key, row) in found.as_object_mut().ok_or("Expected keyed candidates")? {
        text(row, "name", 200)?;
        if row["file"].is_string() {
            source(&root, row)?;
        } else {
            let list = row["candidates"]
                .as_array()
                .ok_or("Missing candidates")?
                .clone();
            for c in list.iter().take(10) {
                let (Ok(url), Ok(_)) = (link(c, "image"), link(c, "page")) else {
                    continue;
                };
                let Ok((_, bytes)) = remote::bounded(url.parse()?, 12 * 1024 * 1024).await else {
                    continue;
                };
                if normalize(bytes.clone(), "competitor", false).is_err() {
                    continue;
                }
                let name = format!("{}.img", hex::encode(Sha256::digest(&bytes)));
                save(&root.join(&name), &bytes)?;
                row["file"] = json!(name);
                row["source"] = c["image"].clone();
                row["page"] = c["page"].clone();
                row["title"] = c["title"].clone();
                break;
            }
        }
        if row["file"].is_string() {
            upload.push(json!({"key":key,"name":row["name"],"whole":row["whole"],"file":row["file"],"sourceUrl":link(row,"source")?,"pageUrl":link(row,"page")?}));
        }
    }
    save(&file, &serde_json::to_vec_pretty(&found)?)?;
    save(
        &root.join("upload.json"),
        &serde_json::to_vec_pretty(&upload)?,
    )?;
    println!("{} photos prepared", upload.len());
    Ok(())
}

#[tokio::test]
async fn review_sheets_preserve_numbers_and_reject_escaping_files() -> Result<()> {
    let root = std::env::temp_dir().join(format!(
        "photo-review-{}-{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    fs::create_dir(&root)?;
    let root = root.canonicalize()?;
    let mut picture = RgbImage::from_pixel(370, 220, Rgb([255; 3]));
    imageops::replace(
        &mut picture,
        &RgbImage::from_pixel(100, 100, Rgb([0, 0, 0])),
        135,
        60,
    );
    picture.save(root.join("a.png"))?;
    let tile = tile(DynamicImage::ImageRgb8(picture), false);
    assert_eq!(tile.get_pixel(160, 108).0, [0; 3]);
    assert_eq!(tile.get_pixel(160, 5).0, [255; 3]);
    let rec = json!({"name":"A","source":"https://example.org/a.png","page":"https://example.org/page","file":"a.png"});
    let manifest = root.join("found.json");
    fs::write(&manifest, json!({"b":rec,"a":rec}).to_string())?;
    let args = vec!["--input".into(), root.to_string_lossy().into_owned()];
    let mut gather = args.clone();
    gather.extend(["--file".into(), manifest.to_string_lossy().into_owned()]);
    prepare("products:picture-gather", &gather).await?;
    assert_eq!(read(&root.join("upload.json"))?[0]["key"], "a");
    prepare("products:picture-sheets", &args).await?;
    let index = root.join("sheets/index.json");
    assert_eq!(read(&index)?, json!(["a", "b"]));
    assert_eq!(
        image::image_dimensions(root.join("sheets/sheet-01.jpg"))?,
        (1640, 1644)
    );
    sheets(
        &root,
        &json!({"c":rec}),
        Some(BTreeSet::from(["c".to_string()])),
    )?;
    assert_eq!(read(&index)?, json!(["a", "b", "c"]));
    assert!(source(&root, &json!({"file":".."})).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}
