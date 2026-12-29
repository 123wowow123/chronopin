// Read only the deployed catalogs. Network I/O for photo metadata happens before
// the write transaction. Recheck existing records after acquiring the seed lock.
use super::*;
use futures_util::{StreamExt, TryStreamExt, stream};
use std::{collections::HashSet, path::PathBuf};
type Existing = HashMap<String, (i32, Vec<String>)>;
fn catalog(name: &str) -> Result<Vec<Value>> {
    let file = PathBuf::from(std::env::var_os("CHRONOPIN_ROOT").unwrap_or_else(|| ".".into()))
        .join("src/server/data")
        .join(name);
    serde_json::from_reader(std::io::BufReader::new(
        std::fs::File::open(file).map_err(db_error)?,
    ))
    .map_err(db_error)
}
fn city(r: &Value) -> &str {
    guides::PLACES
        .get(field(r, "regionSlug"))
        .map(|p| p.0.as_str())
        .unwrap_or_default()
}
fn title(r: &Value) -> String {
    let name = field(r, "name");
    if r["kind"] != "opening" {
        return format!("{name} — {} restaurant guide", city(r));
    }
    let opening = if r["dateConfidence"] == "confirmed" || r["openingConfirmed"] == true {
        "Opens"
    } else {
        "Plans an Opening"
    };
    format!("{name} {opening} in {}", field(r, "neighborhood"))
}
async fn existing(tx: &Transaction<'_>, sources: &[String]) -> Result<Existing> {
    let rows=tx.query(r#"SELECT p."sourceUrl",p.id,ARRAY(SELECT coalesce(m."thumbName"::text,'') FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL)
 FROM "Pin" p WHERE p."sourceUrl"=ANY($1::text[])"#,&[&sources]).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|row| (row.get(0), (row.get(1), row.get(2))))
        .collect())
}
fn pending<'a>(r: &'a Value, old: &Existing) -> Vec<&'a Value> {
    let mut seen = HashSet::new();
    if let Some((_, images)) = old.get(field(r, "sourceUrl")) {
        if !images.is_empty() && r.get("galleryImages").is_none() {
            return vec![];
        }
        seen.extend(images.iter().cloned());
    }
    std::iter::once(r)
        .chain(items(r, "galleryImages"))
        .filter(|p| !field(p, "image").is_empty() && seen.insert(field(p, "image").to_owned()))
        .collect()
}
async fn attach(
    tx: &Transaction<'_>,
    id: i32,
    src: &str,
    credit: &str,
    source: &str,
    (w, h): (i32, i32),
) -> Result<()> {
    tx.execute(r#"WITH medium AS (INSERT INTO "Medium"("type","thumbName","thumbWidth","thumbHeight","originalUrl","originalWidth","originalHeight","authorName","authorUrl") VALUES('1',$1,$2,$3,$1,$2,$3,$4,$5) RETURNING id)
 INSERT INTO "PinMedium"("pinId","mediumId") SELECT $6,id FROM medium"#,&[&src,&w,&h,&credit,&source,&id]).await.map_err(db_error)?;
    Ok(())
}
async fn insert(tx: &Transaction<'_>, r: &Value, user: i32) -> Result<i32> {
    let special = r.get("pinSourceUrl").is_some();
    let name = field(r, "name");
    let area = field(r, "neighborhood");
    let region = city(r);
    let address = field(r, "address");
    let title = title(r);
    let mut tags = vec![area, region, "Food", "Restaurant"];
    let mut summary = String::new();
    let (source, report, desc, reason, confidence, day, loc) = if special {
        let source = field(r, "pinSourceUrl");
        let report = r["websiteUrl"].as_str().unwrap_or(source);
        let mut desc = items(r, "specials")
            .iter()
            .map(|s| {
                [field(s, "title"), field(s, "description")]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(": ")
            })
            .collect::<Vec<_>>()
            .join(" · ");
        if desc.is_empty() {
            desc = format!("{name} in {area}, {region}.")
        }
        let _ = write!(
            summary,
            r#"<p>{} in {}.<cite data-ref="{}"></cite></p>"#,
            esc(name),
            esc(area),
            esc(report)
        );
        if let Some(credit) = r["photo"]["credit"].as_str() {
            let _ = write!(summary, "<p>{}.</p>", esc(credit));
        }
        (
            source,
            report,
            desc,
            "Verified restaurant guide profile.",
            "confirmed",
            field(r, "checkedAt"),
            &r["location"],
        )
    } else {
        tags.extend([
            field(r, "cuisine"),
            if r["kind"] == "top" {
                "Top Restaurants"
            } else {
                "Restaurant Opening"
            },
        ]);
        for (k, url) in [("detailSummary", "reportUrl"), ("recognition", "sourceUrl")] {
            if !field(r, k).is_empty() {
                let _ = write!(
                    summary,
                    r#"<p>{}<cite data-ref="{}"></cite></p>"#,
                    esc(field(r, k)),
                    esc(field(r, url))
                );
            }
        }
        if !field(r, "imageCredit").is_empty() {
            let _ = write!(summary, "<p>{}.</p>", esc(&credit(r)));
        }
        (
            field(r, "sourceUrl"),
            field(r, "reportUrl"),
            field(r, "description").to_owned(),
            field(r, "dateConfidenceReasoning"),
            field(r, "dateConfidence"),
            field(r, "day"),
            r,
        )
    };
    let reference = if r["kind"] == "opening" {
        format!("{name} opening reporting")
    } else {
        format!("{name} official website")
    };
    let date = day
        .parse::<NaiveDate>()
        .map_err(|_| BAD)?
        .and_hms_opt(0, 0, 0)
        .ok_or(BAD)?
        .and_utc();
    let company:i32=tx.query_one(r#"INSERT INTO "Company"(name) VALUES($1) ON CONFLICT(name) DO UPDATE SET name="Company".name RETURNING id"#,&[&name]).await.map_err(db_error)?.get(0);
    let id:i32=tx.query_one(r#"INSERT INTO "Pin"(title,description,"sourceUrl","longFormSummary",address,location,"companyId","productName","dateConfidence","dateConfidenceReasoning","utcStartDateTime","allDay","userId")
 VALUES ($1,$2,$3,$4,$5,CASE WHEN $6::float8 IS NULL OR $7::float8 IS NULL THEN NULL ELSE ST_SetSRID(ST_MakePoint($7,$6),4326)::geography END,$8,$9,$10,$11,$12,true,$13) RETURNING id"#,
 &[&title,&desc,&source,&summary,&address,&loc["latitude"].as_f64(),&loc["longitude"].as_f64(),&company,&name,&confidence,&reason,&date,&user]).await.map_err(db_error)?.get(0);
    tx.execute(r#"INSERT INTO "PinTag"("pinId",name,kind,source) SELECT DISTINCT $1::integer,n::citext,CASE WHEN n='Food' THEN 'category' ELSE 'topic' END,'user' FROM unnest($2::text[]) n WHERE n<>''"#,&[&id,&tags]).await.map_err(db_error)?;
    tx.execute(r#"INSERT INTO "PinReference"("pinId",url,title,confidence,reasoning) VALUES($1,$2,$3,90,$4)"#,&[&id,&report,&reference,&reason]).await.map_err(db_error)?;
    if special {
        let review = &r["review"];
        if let Some(score) = review["score"].as_f64().filter(|s| *s > 0.) {
            tx.execute(r#"INSERT INTO "PinRating"("pinId",score,"scoreMax",source,url) VALUES($1,$2::float8,5,$3,$4)"#,&[&id,&score,&field(review,"provider"),&field(review,"sourceUrl")]).await.map_err(db_error)?;
        }
        let pic = &r["photo"];
        if let Some(src) = pic["src"].as_str() {
            attach(
                tx,
                id,
                src,
                field(pic, "credit"),
                field(pic, "sourceUrl"),
                (1200, 800),
            )
            .await?
        }
    }
    Ok(id)
}
fn credit(p: &Value) -> String {
    [field(p, "imageCredit"), field(p, "imageNote")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) async fn run(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let who = authorized(&app, &h).await?;
    if !v.is_object() {
        return Err(BAD);
    }
    let flag = |key: &str, default: bool| {
        v.get(key)
            .map(|s| s.as_bool().ok_or(BAD))
            .unwrap_or(Ok(default))
    };
    let dry = flag("dryRun", false)?;
    let specials = flag("specials", true)?;
    let user = v
        .get("userId")
        .map(|n| n.as_i64().and_then(|n| i32::try_from(n).ok()).ok_or(BAD))
        .transpose()?;
    let regions = v
        .get("regions")
        .map(|r| {
            r.as_array()
                .filter(|a| {
                    !a.is_empty()
                        && a.iter()
                            .all(|v| v.as_str().is_some_and(|s| guides::PLACES.contains_key(s)))
                })
                .ok_or(BAD)
        })
        .transpose()?;
    let filter = |p: &Value| regions.is_none_or(|a| a.contains(&p["regionSlug"]));
    let mut locations = catalog("regionalRestaurants.json")?;
    locations.retain(filter);
    let mut venues = vec![];
    if specials {
        venues = catalog("restaurantSpecials.json")?;
        venues.retain(filter);
        if regions.is_none() {
            venues.extend(
                catalog("restaurantMenus.json")?
                    .into_iter()
                    .filter(|p| !items(p, "specials").is_empty()),
            )
        }
        for p in &venues {
            validate::profile(p, true, p["regionSlug"].as_str())?
        }
    }
    let sources = locations
        .iter()
        .map(|p| field(p, "sourceUrl").to_owned())
        .collect::<Vec<_>>();
    let (user, old) = {
        let mut db = app.pool.get().await.map_err(db_error)?;
        let tx = db.transaction().await.map_err(db_error)?;
        let user:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE "utcDeletedDateTime" IS NULL AND CASE WHEN $1::integer IS NULL THEN "userName"='FoodDesk' ELSE id=$1 END"#,&[&user]).await.map_err(db_error)?.ok_or(BAD)?.get(0);
        let old = existing(&tx, &sources).await?;
        tx.commit().await.map_err(db_error)?;
        (user, old)
    };
    let mut added = vec![];
    let mut media = vec![];
    let mut count = 0;
    if dry {
        let mut missing = vec![];
        for p in &locations {
            if let Some((id, _)) = old.get(field(p, "sourceUrl")) {
                if !pending(p, &old).is_empty() {
                    media.push(json!({"id":id,"title":title(p)}));
                }
            } else {
                missing.push(title(p))
            }
        }
        return Ok(Json(
            json!({"dryRun":true,"pinsAdded":[],"pinsWouldAdd":missing,"mediaAttached":media,"venuesAdded":0,"venuesValidated":venues.len()}),
        ));
    }
    let photos = locations
        .iter()
        .flat_map(|r| pending(r, &old))
        .map(|p| field(p, "image").to_owned())
        .collect::<HashSet<_>>();
    let sizes = stream::iter(photos)
        .map(|src| async move {
            let size = dimensions(&json!(src))
                .await
                .map_err(|_| StatusCode::BAD_GATEWAY)?;
            Ok::<_, StatusCode>((src, size))
        })
        .buffer_unordered(6)
        .try_collect::<HashMap<_, _>>()
        .await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, who).await?;
    tx.query_one("SELECT pg_advisory_xact_lock(731906)", &[])
        .await
        .map_err(db_error)?;
    let old = existing(&tx, &sources).await?;
    for r in &locations {
        let photos = pending(r, &old);
        let id = if let Some((id, _)) = old.get(field(r, "sourceUrl")) {
            if !photos.is_empty() {
                media.push(json!({"id":id,"title":title(r)}));
            }
            *id
        } else {
            let id = insert(&tx, r, user).await?;
            added.push(json!({"id":id,"title":title(r)}));
            id
        };
        for p in photos {
            let src = field(p, "image");
            attach(
                &tx,
                id,
                src,
                &credit(p),
                field(p, "imageSourceUrl"),
                *sizes.get(src).ok_or(StatusCode::CONFLICT)?,
            )
            .await?;
        }
    }
    for p in &venues {
        let mut profile = p.clone();
        profile.as_object_mut().ok_or(BAD)?.remove("regionSlug");
        let source = field(p, "pinSourceUrl");
        count+=tx.execute(r#"INSERT INTO "RestaurantSpecialVenue"("sourceKey","regionSlug",profile,enabled,"userId") VALUES($1,$2,$3,true,$4) ON CONFLICT("sourceKey") DO NOTHING"#,&[&source_key(source),&p["regionSlug"].as_str(),&profile,&user]).await.map_err(db_error)?;
        if tx.query_opt(r#"SELECT id FROM "Pin" WHERE regexp_replace(btrim("sourceUrl"),'^https?://','','i')=regexp_replace(btrim($1),'^https?://','','i') AND "utcDeletedDateTime" IS NULL LIMIT 1"#,&[&source]).await.map_err(db_error)?.is_none(){
 let id=insert(&tx,p,user).await?;
 added.push(json!({"id":id,"title":title(p)}));
 }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    Ok(Json(
        json!({"dryRun":false,"pinsAdded":added,"pinsWouldAdd":[],"mediaAttached":media,"venuesAdded":count,"venuesValidated":venues.len()}),
    ))
}
