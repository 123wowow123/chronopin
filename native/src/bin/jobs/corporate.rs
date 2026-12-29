//! Archived company batches. Inputs are operator-supplied files. Never trust
//! the old session's database IDs without checking the live identity.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
#[derive(Deserialize)]
struct Picture {
    id: i32,
    alternate: Option<i32>,
    file: String,
    credit: String,
    src: String,
}
fn batch(name: &str) -> Result<Vec<Picture>> {
    let mut catalog: BTreeMap<String, Vec<Picture>> =
        serde_json::from_str(include_str!("corporate.json"))?;
    catalog
        .remove(name)
        .ok_or_else(|| "Use --batch founding or cisco".into())
}
fn matches_pin(row: &Picture, company: &str, title: &str) -> bool {
    let company = company.to_lowercase();
    let title = title.to_lowercase();
    if row.alternate.is_none() {
        return match row.id {
            20751 => {
                matches!(
                    company.as_str(),
                    "tsmc" | "taiwan semiconductor manufacturing company"
                ) && (title.contains("tsmc") || title.contains("taiwan semiconductor"))
            }
            20748 | 20746 => company.contains("disney") && title.contains("disney"),
            _ => false,
        };
    }
    let word = match row.file.split('_').next().unwrap_or("") {
        "ags" => "ags",
        "si" => "silicon one",
        "n7k" => "nexus 7000",
        "c9k" => "catalyst 9000",
        "meraki" => "meraki",
        "sf" => "sourcefire",
        "duo" => "duo",
        "hyper" => "hypershield",
        "webex" => "webex",
        "spark" => "spark",
        "appd" => "appdynamics",
        _ => return false,
    };
    matches!(company.as_str(), "cisco" | "cisco systems") && title.contains(word)
}
fn jpeg(path: &Path) -> Result<(Vec<u8>, i32, i32)> {
    let info = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !info.is_file() || info.len() > 32 * 1024 * 1024 {
        return Err("Expected a regular image file up to 32 MiB".into());
    }
    let img = media::decode(fs::read(path)?)?;
    let rgb = media::white(&img);
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&rgb)?;
    Ok((bytes, img.width() as i32, img.height() as i32))
}
fn picks(f: &Flags) -> Result<Vec<(i32, Picture)>> {
    let name = f.get("batch").ok_or("Provide --batch founding or cisco")?;
    let mut photos = batch(name)?;
    if let Some(ids) = f.get("ids") {
        let want = ids
            .split(',')
            .map(|s| s.trim().parse::<i32>())
            .collect::<std::result::Result<BTreeSet<_>, _>>()?;
        if !want.iter().all(|id| photos.iter().any(|p| p.id == *id)) {
            return Err("Select original batch IDs in --ids".into());
        }
        photos.retain(|p| want.contains(&p.id));
    }
    let map: Option<BTreeMap<i32, i32>> = f
        .get("map")
        .map(|file| -> Result<_> { Ok(serde_json::from_reader(fs::File::open(file)?)?) })
        .transpose()?;
    let alternate = f.contains_key("alternate");
    if alternate && (name != "cisco" || map.is_some()) {
        return Err("Use --alternate only for Cisco without --map".into());
    }
    let mut owners = BTreeMap::new();
    photos
        .into_iter()
        .map(|p| {
            let id = match &map {
                Some(mapping) => *mapping
                    .get(&p.id)
                    .ok_or_else(|| format!("Missing mapping for {}", p.id))?,
                None if alternate => p.alternate.ok_or("No alternate id")?,
                None => p.id,
            };
            if id <= 0 || owners.insert(id, p.id).is_some_and(|prev| prev != p.id) {
                return Err("Expected distinct positive pin IDs".into());
            }
            Ok((id, p))
        })
        .collect()
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["apply", "alternate"],
        &["batch", "ids", "input", "dir", "prefix", "map"],
    )?;
    let photos = picks(&f)?;
    let input = Path::new(
        f.get("input")
            .ok_or("Provide --input DIR for the original photos")?,
    );
    let prefix = f
        .get("prefix")
        .cloned()
        .or_else(|| env::var("NEXT_PUBLIC_THUMB_URL_PREFIX").ok())
        .ok_or("Provide --prefix with an HTTPS thumbnail URL")?;
    let base = media::activity_photos::https(&prefix)?;
    if base.query().is_some() || base.fragment().is_some() {
        return Err("Invalid thumbnail URL".into());
    }
    let apply = f.contains_key("apply");
    let storage = if apply {
        development()?;
        Some(media::store(&f, false)?)
    } else {
        None
    };
    let tx = db.transaction().await?;
    let mut targets = BTreeMap::new();
    for (id, pic) in &photos {
        let row=tx.query_opt(r#"SELECT c.name::text,p.title FROM "Pin" p JOIN "Company" c ON p."companyId"=c.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL FOR UPDATE OF p"#,&[id]).await?.ok_or_else(||format!("Missing pin {id}. Check --map"))?;
        let title: &str = row.get(1);
        if !matches_pin(pic, row.get(0), title) {
            return Err(format!(
                "Pin {id} ({title}) does not match {}. Verify --map",
                pic.file
            )
            .into());
        }
        targets.insert(*id, title.to_owned());
    }
    let mut added = 0;
    for (id, pic) in photos {
        let (bytes, w, h) = jpeg(&input.join(&pic.file))?;
        let group = if pic.alternate.is_some() {
            "products"
        } else {
            "founding"
        };
        added += usize::from(
            attach(
                &tx,
                storage.as_ref(),
                id,
                &targets[&id],
                &format!("company-{group}"),
                &prefix,
                &pic,
                (bytes, w, h),
            )
            .await?,
        );
    }
    tx.commit().await?;
    println!(
        "{added} photos {}",
        if apply { "added" } else { "would be added" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_media() -> Result<()> {
        let cisco = batch("cisco")?;
        assert_eq!(cisco.len(), 24);
        assert_eq!(batch("founding")?.len(), 3);
        assert!(matches_pin(&cisco[0], "Cisco", "Cisco Ships the AGS"));
        assert!(!matches_pin(&cisco[0], "NVIDIA", "AGS"));
        assert!(!matches_pin(&cisco[0], "Cisco", "Cisco Spark"));
        for p in cisco.into_iter().chain(batch("founding")?) {
            assert!(p.credit.len() > 8 && p.credit.len() <= 1028);
            assert!(media::activity_photos::https(&p.src).is_ok());
            assert_eq!(Path::new(&p.file).file_name().unwrap(), p.file.as_str());
        }
        Ok(())
    }
    #[test]
    fn target_edition() -> Result<()> {
        let mut f = Flags::from([
            ("batch".into(), "cisco".into()),
            ("ids".into(), "20951".into()),
            ("alternate".into(), "true".into()),
        ]);
        let selected = picks(&f)?;
        assert_eq!(selected.len(), 2);
        assert!(selected.iter().all(|(id, _)| *id == 20976));
        f.insert("ids".into(), "99".into());
        assert!(picks(&f).is_err());
        Ok(())
    }
}

async fn attach(
    tx: &tokio_postgres::Transaction<'_>,
    storage: Option<&media::Store>,
    id: i32,
    title: &str,
    group: &str,
    prefix: &str,
    pic: &Picture,
    (bytes, w, h): (Vec<u8>, i32, i32),
) -> Result<bool> {
    let hash = hex::encode(Sha256::digest(&bytes));
    let key = format!("{group}/{id}-{}.jpg", &hash[..16]);
    let url = format!("{}/{key}", prefix.trim_end_matches('/'));
    if url.len() > 4000 {
        return Err("Thumbnail URL too long".into());
    }
    println!("{id} {} {} {url}", title, pic.file);
    let previous=tx.query_opt(r#"SELECT m."authorName" IS NOT DISTINCT FROM $3::text AND m."authorUrl" IS NOT DISTINCT FROM $4::text FROM "Medium" m JOIN "PinMedium" pm ON pm."mediumId"=m.id WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m."originalUrl"=$2 LIMIT 1"#,&[&id,&url,&pic.credit,&pic.src]).await?;
    if previous.as_ref().is_some_and(|r| !r.get::<_, bool>(0)) {
        return Err(format!("Conflicting credit for {url}").into());
    }
    if let Some(store) = storage {
        if !store.save(&key, bytes, "image/jpeg", false).await?
            && hex::encode(Sha256::digest(store.read(&key).await?)) != hash
        {
            return Err(format!("Stored object differs: {key}").into());
        }
        if previous.is_none() {
            let mid:i32=tx.query_one(r#"INSERT INTO "Medium"(type,"thumbName","originalUrl","authorName","authorUrl","originalWidth","originalHeight","thumbWidth","thumbHeight") VALUES ('1',$1,$2,$3,$4,$5,$6,$5,$6) RETURNING id"#,&[&key,&url,&pic.credit,&pic.src,&w,&h]).await?.get(0);
            tx.execute(
                r#"INSERT INTO "PinMedium"("pinId","mediumId") VALUES($1,$2)"#,
                &[&id, &mid],
            )
            .await?;
        }
    }
    Ok(previous.is_none())
}
pub(super) async fn contest(
    tx: &tokio_postgres::Transaction<'_>,
    id: i32,
    f: &Flags,
    data: &Value,
) -> Result<()> {
    let Some(input) = f.get("input") else {
        return Ok(());
    };
    let prefix = f.get("public-url").ok_or("Use --public-url")?;
    let base = media::activity_photos::https(prefix)?;
    if base.query().is_some() || base.fragment().is_some() {
        return Err("Invalid thumbnail base".into());
    }
    let storage = if f.contains_key("apply") && !f.contains_key("dry-run") {
        development()?;
        if !f.contains_key("dir") {
            return Err("Use --dir".into());
        }
        Some(media::store(f, false)?)
    } else {
        None
    };
    for row in data["files"].as_array().ok_or("No contest images")? {
        let pic = Picture {
            id,
            alternate: None,
            file: row["file"].as_str().unwrap().into(),
            credit: row["author"].as_str().unwrap().into(),
            src: row["url"].as_str().unwrap().into(),
        };
        let decoded = jpeg(&Path::new(input).join(&pic.file))?;
        attach(
            tx,
            storage.as_ref(),
            id,
            "contest",
            &format!(
                "contest/{}",
                &hex::encode(Sha256::digest(pic.file.as_bytes()))[..12]
            ),
            prefix,
            &pic,
            decoded,
        )
        .await?;
    }
    Ok(())
}
