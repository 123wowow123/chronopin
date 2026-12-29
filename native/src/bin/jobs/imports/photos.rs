use super::*;
use sha2::{Digest, Sha256};
use std::io::Cursor;
#[path = "../../../media/remote.rs"]
#[allow(dead_code)]
mod remote;

fn source(root: &Path, entry: &Value) -> Result<PathBuf> {
    let filename = entry["file"].as_str().ok_or("Missing file")?;
    let path = root.join(filename).canonicalize()?;
    if !path.starts_with(root) || !path.is_file() || path.metadata()?.len() > 12 * 1024 * 1024 {
        return Err("Invalid image path or size".into());
    }
    Ok(path)
}
fn normalize(bytes: Vec<u8>, kind: &str) -> Result<Vec<u8>> {
    let image = media::decode(bytes)?;
    if image.width() < 120 || image.height() < 120 {
        return Err("Image is too small".into());
    }
    let mut out = Cursor::new(Vec::new());
    if kind == "competitor" {
        image
            .thumbnail(640, 640)
            .write_to(&mut out, image::ImageFormat::WebP)?;
    } else {
        let resized = if kind == "person" {
            image.resize_to_fill(480, 480, image::imageops::FilterType::Lanczos3)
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
        let bytes = normalize(fs::read(source(&root, row)?)?, kind)?;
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
            out.push(json!({"label":label,"person":person,"kind":kind,"authorName":text(row,"authorName",300)?,"authorUrl":link(row,"authorUrl")?,"imageUrl":url}))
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
                tx.execute(r#"INSERT INTO "PinOutcomePhoto" ("pinId",label,person,kind,"imageUrl","authorName","authorUrl") SELECT $1,label,person,kind,"imageUrl","authorName","authorUrl" FROM jsonb_populate_record(NULL::"PinOutcomePhoto",$2) ON CONFLICT ("pinId",label) DO UPDATE SET person=excluded.person,kind=excluded.kind,"imageUrl"=excluded."imageUrl","authorName"=excluded."authorName","authorUrl"=excluded."authorUrl","imageSource"=NULL"#,&[&pin,row]).await?;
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
fn convert() {
    let mut png = Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(720, 540)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    for kind in ["person", "competitor"] {
        let data = normalize(png.get_ref().clone(), kind).unwrap();
        let decoded = image::load_from_memory(&data).unwrap();
        assert_eq!(decoded.width(), if kind == "person" { 480 } else { 640 });
    }
}
