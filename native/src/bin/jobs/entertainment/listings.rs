use super::*;
use scraper::{Html, Selector};
use sha2::{Digest, Sha256};
fn price(s: &str) -> Option<f64> {
    s.trim()
        .trim_start_matches('$')
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|n| (0.0..1e10).contains(n))
}
fn offer(v: &Value) -> Option<Option<f64>> {
    if let Some(a) = v.as_array() {
        return a.iter().find_map(offer);
    }
    if let Some(x) = v.get("@graph").or_else(|| v.get("offers")) {
        return offer(x);
    }
    if v["priceCurrency"] != "USD" {
        return None;
    }
    if v["availability"]
        .as_str()
        .is_some_and(|s| s.ends_with("Discontinued") || s.ends_with("OutOfStock"))
    {
        return Some(None);
    }
    let p = &v["price"];
    p.as_str()
        .and_then(price)
        .or_else(|| price(&p.to_string()))
        .map(Some)
}
fn listing(html: &str) -> Option<Option<f64>> {
    let doc = Html::parse_document(html);
    for el in doc.select(&Selector::parse("script[type='application/ld+json']").ok()?) {
        if let Ok(v) = serde_json::from_str::<Value>(&el.inner_html())
            && let Some(result) = offer(&v)
        {
            return Some(result);
        }
    }
    let meta = |k: &str| {
        doc.select(&Selector::parse(&format!("meta[property='product:price:{k}']")).ok()?)
            .next()?
            .value()
            .attr("content")
            .map(str::to_owned)
    };
    if meta("currency")? != "USD" {
        return None;
    }
    price(&meta("amount")?).map(Some)
}
fn accept(old: Option<f64>, new: Option<f64>) -> bool {
    match (old, new) {
        (Some(a), Some(b)) if a > 0. && b > 0. => a <= 3. * b && b <= 3. * a,
        _ => true,
    }
}
fn youtube(s: &str) -> Option<String> {
    let u = Url::parse(s).ok()?;
    let id = match u.domain()? {
        "youtu.be" => u.path().trim_start_matches('/').to_owned(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "www.youtube-nocookie.com" => u
            .query_pairs()
            .find(|(k, _)| k == "v")
            .map(|(_, v)| v.into_owned())
            .or_else(|| u.path().strip_prefix("/embed/").map(str::to_owned))?,
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
    .then_some(id)
}
async fn thumb(store: &media::Store, id: &str) -> Result<(String, i32, i32)> {
    let u = Url::parse(&format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))?;
    let (_, bytes) = remote::bounded(u, 5 * 1024 * 1024)
        .await
        .map_err(|_| "Thumbnail unavailable")?;
    let img = media::decode(bytes)?;
    if img.width() <= 120 {
        return Err("Placeholder thumbnail".into());
    }
    let mut data = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 85)
        .encode_image(&img.to_rgb8())?;
    let name = format!(
        "youtube-{id}-{}.jpg",
        &hex::encode(Sha256::digest(&data))[..16]
    );
    store.save(&name, data.clone(), "image/jpeg", false).await?;
    if store.read(&name).await? != data {
        return Err("Thumbnail verification failed".into());
    }
    Ok((name, img.width() as i32, img.height() as i32))
}
pub(super) async fn run(
    db: &Client,
    cmd: &str,
    f: &Flags,
    pin: Option<i32>,
    limit: i64,
    apply: bool,
) -> Result<()> {
    let mut changes = vec![];
    let mut review = vec![];
    if cmd == "media:dedupe" {
        let rows=db.query(r#"WITH candidates AS (SELECT pm.id,pm."pinId",m."originalUrl",row_number() OVER(PARTITION BY pm."pinId",m."originalUrl" ORDER BY (m."thumbName" IS NOT NULL) DESC,pm.id) n FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" JOIN "Pin" p ON p.id=pm."pinId" AND p."utcDeletedDateTime" IS NULL WHERE pm."utcDeletedDateTime" IS NULL AND m.type='1' AND m."originalUrl" LIKE 'https://%' AND ($1::int IS NULL OR pm."pinId"=$1)) SELECT id,"pinId","originalUrl" FROM candidates WHERE n>1 ORDER BY id LIMIT $2"#,&[&pin,&limit]).await?;
        for r in rows {
            let id: i32 = r.get(0);
            let url: &str = r.get(2);
            if apply {
                db.execute(r#"UPDATE "PinMedium" pm SET "utcDeletedDateTime"=now() FROM "Medium" m WHERE pm.id=$1 AND m.id=pm."mediumId" AND m."originalUrl"=$2 AND EXISTS(SELECT 1 FROM "PinMedium" other JOIN "Medium" o ON o.id=other."mediumId" WHERE other."pinId"=pm."pinId" AND other.id<>pm.id AND other."utcDeletedDateTime" IS NULL AND o.type='1' AND o."originalUrl"=$2)"#,&[&id,&url]).await?;
            }
            changes.push(json!({"pinId":r.get::<_,i32>(1),"duplicate":id}));
        }
    } else if cmd == "media:video-thumbs" {
        let store = if apply {
            Some(media::store(f, false)?)
        } else {
            None
        };
        let rows=db.query(r#"SELECT id,"originalUrl" FROM "Medium" m WHERE type='3' AND "thumbName" IS NULL AND "originalUrl" IS NOT NULL AND ($1::int IS NULL OR EXISTS(SELECT 1 FROM "PinMedium" pm WHERE pm."pinId"=$1 AND pm."mediumId"=m.id)) ORDER BY id LIMIT $2"#,&[&pin,&limit]).await?;
        for r in rows {
            let id: i32 = r.get(0);
            let Some(video) = youtube(r.get(1)) else {
                review.push(id);
                continue;
            };
            if let Some(store) = &store {
                let Ok((name, w, h)) = thumb(store, &video).await else {
                    review.push(id);
                    continue;
                };
                db.execute(r#"UPDATE "Medium" SET "thumbName"=$2,"thumbWidth"=$3,"thumbHeight"=$4 WHERE id=$1 AND "thumbName" IS NULL AND "originalUrl"=$5"#,&[&id,&name,&w,&h,&r.get::<_,&str>(1)]).await?;
            }
            changes.push(json!({"mediumId":id,"video":video}));
        }
    } else {
        let cache = if let Some(file) = f.get("file") {
            input(file)?
        } else {
            Value::Null
        };
        let rows=db.query(r#"SELECT m.id,m.url,m.price::float8 FROM "Merchant" m JOIN "Pin" p ON p.id=m."pinId" WHERE p."utcDeletedDateTime" IS NULL AND m.url LIKE 'https://%' AND ($1::int IS NULL OR p.id=$1) AND ($2 OR m."priceCheckedDateTime" IS NULL OR m."priceCheckedDateTime"<now()-interval '24 hours') ORDER BY m."priceCheckedDateTime" NULLS FIRST,m.id LIMIT $3"#,&[&pin,&f.contains_key("all"),&limit]).await?;
        for r in rows {
            let id: i32 = r.get(0);
            let raw: &str = r.get(1);
            let old: Option<f64> = r.get(2);
            let html = if let Some(s) = cache[raw].as_str() {
                s.to_owned()
            } else {
                if !cache.is_null() || env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
                    review.push(id);
                    continue;
                }
                let Ok(url) = remote::address(raw) else {
                    review.push(id);
                    continue;
                };
                tokio::time::sleep(Duration::from_millis(if raw.contains("amazon.") {
                    6000
                } else {
                    1500
                }))
                .await;
                let Ok((dest, data)) = remote::bounded(url.clone(), 4 * 1024 * 1024).await else {
                    review.push(id);
                    continue;
                };
                if dest.domain() != url.domain() {
                    review.push(id);
                    continue;
                }
                String::from_utf8_lossy(&data).into_owned()
            };
            let Some(next) = listing(&html).filter(|n| accept(old, *n)) else {
                review.push(id);
                continue;
            };
            if apply {
                db.execute(r#"UPDATE "Merchant" SET price=$2::float8,"priceCheckedDateTime"=now(),"priceSeenDateTime"=CASE WHEN $2 IS NULL THEN "priceSeenDateTime" ELSE now() END WHERE id=$1 AND url=$3 AND price::float8 IS NOT DISTINCT FROM $4"#,&[&id,&next,&raw,&old]).await?;
            }
            changes.push(json!({"id":id,"old":old,"new":next}));
        }
    }
    println!(
        "{}",
        json!({"apply":apply,"changes":changes,"review":review})
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offers() {
        assert_eq!(
            listing(
                r#"<script type="application/ld+json">{"offers":{"priceCurrency":"USD","price":"19.99"}}</script>"#
            ),
            Some(Some(19.99))
        );
        assert_eq!(offer(&json!({"priceCurrency":"EUR","price":19})), None);
        assert_eq!(
            offer(&json!({"priceCurrency":"USD","availability":"https://schema.org/OutOfStock"})),
            Some(None)
        );
        assert!(!accept(Some(5.), Some(16.)));
    }
    #[test]
    fn ids() {
        assert_eq!(
            youtube("https://youtu.be/01234567890").as_deref(),
            Some("01234567890")
        );
        assert_eq!(youtube("https://example.org/watch?v=01234567890"), None);
    }
}
pub(super) async fn pictures(
    db: &mut Client,
    f: &Flags,
    pin: Option<i32>,
    limit: i64,
    apply: bool,
) -> Result<()> {
    let store = if apply {
        Some(media::store(f, false)?)
    } else {
        None
    };
    let mut items = vec![];
    let auto = !f.contains_key("file");
    if let Some(file) = f.get("file") {
        let rows = input(file)?;
        for row in rows.as_array().ok_or("Expected image records")? {
            let id = row["pinId"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("Missing pin ID")?;
            if pin.is_none_or(|n| id == n) {
                items.push((id, row.clone()))
            }
        }
    } else {
        for row in db.query(r#"SELECT p.id,p."sourceUrl" FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND p."sourceUrl" LIKE 'https://%' AND ($1::int IS NULL OR p.id=$1) AND (SELECT count(*) FROM "PinMedium" pm WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL)<3 ORDER BY p.id LIMIT $2"#,&[&pin,&limit]).await?{
 items.push((row.get(0),json!({"pageUrl":row.get::<_,&str>(1)})));
 }
    }
    let mut added = vec![];
    let mut review = vec![];
    for (id, mut row) in items.into_iter().take(limit as usize) {
        row["key"] = json!(id.to_string());
        let Ok((proof, bytes)) = media::activity_photos::prepare_entry(&row, auto).await else {
            review.push(id);
            continue;
        };
        let name = format!("{}.webp", proof["sha256"].as_str().ok_or("Missing hash")?);
        let src = proof["imageSourceUrl"].as_str().ok_or("Missing source")?;
        let credit = proof["credit"].as_str().ok_or("Missing credit")?;
        let url = proof["sourceUrl"].as_str().ok_or("Missing credit URL")?;
        let (w, h) = (
            proof["width"].as_i64().ok_or("Missing width")? as i32,
            proof["height"].as_i64().ok_or("Missing height")? as i32,
        );
        let tx = db.transaction().await?;
        if tx
            .query_opt(
                r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
                &[&id],
            )
            .await?
            .is_none()
        {
            continue;
        }
        let skip:bool=tx.query_one(r#"SELECT (count(*)>=3 AND bool_or(m.type='1')) OR coalesce(bool_or(m."thumbName"=$2 OR m."originalUrl"=$3),false) FROM "PinMedium" pm JOIN "Medium" m ON pm."mediumId"=m.id WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL"#,&[&id,&name,&src]).await?.get(0);
        if skip {
            continue;
        }
        if let Some(store) = &store {
            store
                .save(&name, bytes.clone(), "image/webp", false)
                .await?;
            if store.read(&name).await? != bytes {
                return Err("Photo verification failed".into());
            }
            tx.execute(r#"WITH image AS (INSERT INTO "Medium"(type,"originalUrl","authorName","authorUrl","thumbName","thumbWidth","thumbHeight") VALUES('1',$2,$3,$4,$5,$6,$7) RETURNING id) INSERT INTO "PinMedium"("pinId","mediumId") SELECT $1,id FROM image"#,&[&id,&src,&credit,&url,&name,&w,&h]).await?;
            tx.commit().await?;
        }
        added.push(proof);
    }
    println!("{}", json!({"apply":apply,"photos":added,"review":review}));
    Ok(())
}
