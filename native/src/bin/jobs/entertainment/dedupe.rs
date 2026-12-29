use super::*;
use crate::sources::replacements::difference_hash;
struct Photo {
    link: i32,
    id: i32,
    url: Option<String>,
    thumb: Option<String>,
}
async fn hash(photo: &Photo, store: Option<&media::Store>) -> Option<u64> {
    if let Some(path) = photo.thumb.as_deref() {
        if let Some(s) = store
            && let Ok(bytes) = s.read(path).await
            && let Ok(image) = media::decode(bytes)
        {
            return Some(difference_hash(&image));
        }
        if store.is_none()
            && !path.contains("..")
            && path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        {
            let prefix = env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
                .unwrap_or_else(|_| "https://img.chronopin.com/thumb".into());
            if let Some(h) = remote_hash(&format!("{}/{path}", prefix.trim_end_matches('/'))).await
            {
                return Some(h);
            }
        }
    }
    remote_hash(photo.url.as_deref()?).await
}
async fn remote_hash(url: &str) -> Option<u64> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let url = media::activity_photos::https(url).ok()?;
    let (_, bytes) = media::activity_photos::download(url, 12_000_000)
        .await
        .ok()?;
    Some(difference_hash(&media::decode(bytes).ok()?))
}
fn nearest(kept: &[(Photo, u64)], h: u64, limit: u32) -> Option<(&Photo, u32)> {
    kept.iter()
        .map(|(p, other)| (p, (other ^ h).count_ones()))
        .filter(|(_, d)| *d <= limit)
        .min_by_key(|(_, d)| *d)
}
const PHOTOS: &str = r#"SELECT pm.id,m.id,m."originalUrl",m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m.type='1' ORDER BY pm.id"#;
pub(super) async fn run(db: &mut Client, f: &Flags, limit: i64, apply: bool) -> Result<()> {
    let threshold = f
        .get("distance")
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(6);
    if threshold > 64 {
        return Err("Distance must be in 0..64".into());
    }
    let store = if f.contains_key("dir") {
        Some(media::store(f, false)?)
    } else {
        None
    };
    let ids = selected(f)?;
    let pins=db.query(r#"SELECT p.id,p.title FROM "Pin" p JOIN "PinMedium" pm ON p.id=pm."pinId" JOIN "Medium" m ON pm."mediumId"=m.id WHERE m.type='1' AND pm."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) GROUP BY p.id HAVING count(*)>1 ORDER BY p.id LIMIT $2"#,&[&ids,&limit]).await?;
    let mut changes = vec![];
    let mut review = vec![];
    for pin in pins {
        let id: i32 = pin.get(0);
        let mut kept = vec![];
        let mut drops = vec![];
        for row in db.query(PHOTOS, &[&id]).await? {
            let photo = Photo {
                link: row.get(0),
                id: row.get(1),
                url: row.get(2),
                thumb: row.get(3),
            };
            let Some(h) = hash(&photo, store.as_ref()).await else {
                review.push(json!({"pinId":id,"unreadable":photo.id}));
                continue;
            };
            if let Some((other, distance)) = nearest(&kept, h, threshold) {
                drops.push((photo, other.id, distance));
            } else {
                kept.push((photo, h));
            }
        }
        if drops.is_empty() {
            continue;
        }
        if apply {
            let tx = db.transaction().await?;
            tx.query_one(
                r#"SELECT id FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
                &[&id],
            )
            .await?;
            let live = tx
                .query(&format!("{PHOTOS} FOR UPDATE OF pm,m"), &[&id])
                .await?;
            let unchanged = |p: &Photo| {
                live.iter().any(|r| {
                    r.get::<_, i32>(0) == p.link
                        && r.get::<_, i32>(1) == p.id
                        && r.get::<_, Option<String>>(2) == p.url
                        && r.get::<_, Option<String>>(3) == p.thumb
                })
            };
            if !kept.iter().all(|(p, _)| unchanged(p))
                || !drops.iter().all(|(p, _, _)| unchanged(p))
            {
                review.push(json!({"pinId":id,"reason":"attachments changed"}));
                continue;
            }
            let links = drops.iter().map(|(p, _, _)| p.link).collect::<Vec<_>>();
            tx.execute(r#"UPDATE "PinMedium" SET "utcDeletedDateTime"=now() WHERE id=ANY($1::int[]) AND "pinId"=$2 AND "utcDeletedDateTime" IS NULL"#,&[&links,&id]).await?;
            tx.commit().await?;
        }
        for (photo, retained, distance) in drops {
            changes.push(json!({"pinId":id,"duplicate":photo.id,"kept":retained,"distance":distance,"url":photo.url}));
        }
    }
    println!(
        "{}",
        json!({"changes":changes,"review":review,"apply":apply,"threshold":threshold})
    );
    Ok(())
}
#[test]
fn nearest_prior_picture() {
    let picture = |id| Photo {
        id,
        link: id,
        url: None,
        thumb: None,
    };
    let first = vec![(picture(1), 0)];
    assert_eq!(nearest(&first, 63, 6).unwrap().1, 6);
    assert!(nearest(&first, 127, 6).is_none());
    let both = vec![(picture(1), 0), (picture(2), 255)];
    assert_eq!(nearest(&both, 127, 6).unwrap().0.id, 2);
    assert_eq!(nearest(&both, 15, 6).unwrap().0.id, 1);
    let gradient = |n| {
        image::DynamicImage::ImageLuma8(image::GrayImage::from_fn(n, n, |x, _| {
            image::Luma([255 - (x * 255 / n) as u8])
        }))
    };
    assert_eq!(
        difference_hash(&gradient(180)),
        difference_hash(&gradient(720))
    );
}
