use super::activity_photos::{download, https, meta};
use super::*;
use sha2::{Digest, Sha256};
use url::Url;

async fn source(slug: &str, qid: Option<&str>) -> Result<Option<(Url, String)>> {
    let host = match slug {
        "hfi-research" => Some("www.hfir.com"),
        "le-shrub" => Some("www.shrubstack.com"),
        _ => None,
    };
    if let Some(host) = host {
        let (_, data) = download(
            https(&format!("https://{host}/api/v1/archive?limit=1"))?,
            2 * 1024 * 1024,
        )
        .await?;
        let posts: Value = serde_json::from_slice(&data)?;
        return match posts
            .pointer("/0/publishedBylines/0/photo_url")
            .and_then(Value::as_str)
        {
            Some(image) => Ok(Some((
                https(image)?,
                format!("Author photo on Substack, https://{host}/"),
            ))),
            None => Ok(None),
        };
    }
    let Some(qid) = qid.filter(|v| v.starts_with('Q') && v[1..].parse::<u64>().is_ok()) else {
        return Ok(None);
    };
    let (_,data)=download(https(&format!("https://www.wikidata.org/w/api.php?action=wbgetentities&ids={qid}&props=claims&format=json"))?,4*1024*1024).await?;
    let json: Value = serde_json::from_slice(&data)?;
    let Some(channel) = json["entities"][qid]
        .pointer("/claims/P2397/0/mainsnak/datavalue/value")
        .and_then(Value::as_str)
        .filter(|v| {
            !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        })
    else {
        return Ok(None);
    };
    let page = https(&format!("https://www.youtube.com/channel/{channel}"))?;
    let (base, body) = download(page.clone(), 5 * 1024 * 1024).await?;
    let Some(u) = meta(&base, &String::from_utf8_lossy(&body)) else {
        return Ok(None);
    };
    let image = regex::Regex::new(r"=s\d+-.*$")?.replace(u.as_str(), "=s400-c-k-c0x00ffffff-no-rj");
    Ok(Some((
        https(&image)?,
        format!("Profile picture on YouTube, {page}"),
    )))
}
fn image_name(slug: &str, data: &[u8]) -> Result<(String, &'static str)> {
    if slug.is_empty() || !slug.chars().all(|c| c.is_alphanumeric() || c == '-') {
        return Err("Unsafe slug".into());
    }
    let (ext, mime) = match image::guess_format(data)? {
        image::ImageFormat::Png => ("png", "image/png"),
        image::ImageFormat::Jpeg => ("jpg", "image/jpeg"),
        image::ImageFormat::WebP => ("webp", "image/webp"),
        _ => return Err("Unsupported avatar".into()),
    };
    let hash = hex::encode(Sha256::digest(data));
    Ok((format!("people/{slug}-{}.{ext}", &hash[..16]), mime))
}
async fn load(
    slug: &str,
    qid: Option<&str>,
    input: Option<&Value>,
) -> Result<Option<(Vec<u8>, String)>> {
    if let Some(data) = input {
        let Some(v) = data.get(slug) else {
            return Ok(None);
        };
        let file = v["file"].as_str().ok_or("Missing avatar file")?;
        let credit = v["credit"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Missing credit")?;
        if fs::metadata(file)?.len() > MAX as u64 {
            return Err("Avatar too large".into());
        }
        return Ok(Some((fs::read(file)?, credit.to_owned())));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let Some((image, credit)) = source(slug, qid).await? else {
        return Ok(None);
    };
    Ok(Some((download(image, MAX).await?.1, credit)))
}
pub(crate) async fn run(db: &Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["save"], &["dir", "file", "prefix"])?;
    let prefix = f
        .get("prefix")
        .cloned()
        .or_else(|| env::var("NEXT_PUBLIC_THUMB_URL_PREFIX").ok())
        .unwrap_or_else(|| PROD.into());
    let base = https(&prefix)?;
    if base.query().is_some() || base.fragment().is_some() {
        return Err("Invalid prefix".into());
    }
    let files = f
        .get("file")
        .map(|file| -> Result<Value> { Ok(serde_json::from_reader(fs::File::open(file)?)?) })
        .transpose()?;
    let dest = if f.contains_key("save") {
        Some(store(&f, false)?)
    } else {
        None
    };
    let mut n = 0;
    let mut failed = 0;
    for r in db
        .query(
            r#"SELECT id,slug,"wikidataId" FROM "Person" WHERE role='netizen' ORDER BY id"#,
            &[],
        )
        .await?
    {
        let id: i32 = r.get(0);
        let slug: &str = r.get(1);
        let (data, credit) = match load(slug, r.get(2), files.as_ref()).await {
            Ok(Some(v)) => v,
            Ok(None) => continue,
            Err(e) => {
                failed += 1;
                eprintln!("{slug}: {e}");
                continue;
            }
        };
        let (name, mime) = image_name(slug, &data)?;
        decode(data.clone())?;
        if let Some(dest) = &dest {
            if !dest.save(&name, data.clone(), mime, false).await?
                && dest.read(&name).await? != data
            {
                return Err(format!("Checksum mismatch for {slug}").into());
            }
            let url = format!("{}/{name}", prefix.trim_end_matches('/'));
            db.execute(r#"UPDATE "Person" SET "photoUrl"=$2,"photoCredit"=$3,"utcUpdatedDateTime"=now() WHERE id=$1 AND role='netizen' AND slug=$4"#,&[&id,&url,&credit,&slug]).await?;
        }
        println!("{slug}: {name}");
        n += 1;
    }
    println!("{n} avatars verified");
    if failed > 0 {
        return Err(format!("{failed} avatars failed").into());
    }
    Ok(())
}
#[cfg(test)]
#[test]
fn avatar_names() {
    assert!(image_name("../file", b"bad").is_err());
    let (name, mime) = image_name("demo", b"\x89PNG\r\n\x1a\n").unwrap();
    assert!(name.starts_with("people/demo-"));
    assert_eq!(mime, "image/png");
}
