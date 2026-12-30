use super::*;
use crate::{auth, author::rights, db_error, media, social::actor};
use axum::{
    extract::{DefaultBodyLimit, Multipart},
    http::Uri,
    routing::{post, put},
};
use deadpool_postgres::Transaction;

mod inventory;
mod translate;
mod ui;
pub(super) use inventory::tracking;
pub(super) use ui::controls;
const INVALID: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const CONFLICT: StatusCode = StatusCode::CONFLICT;
const DENIED: StatusCode = StatusCode::FORBIDDEN;
const COLUMNS: &str = r#""autoTranslate",id,"userId",title,body,url,"imageName","impressionsBought","priceCents","impressionsServed","dailyLimit",plan,"currentPeriodEnd","cancelAtPeriodEnd",status,"rejectionReason","needsRefund","paidDateTime","approvedDateTime","utcCreatedDateTime""#;
pub(super) fn routes() -> Router<App> {
    let mut r = Router::new()
        .route(
            "/api/admin/sponsored-ads/{id}/translations",
            get(translate::read).post(translate::write),
        )
        .route(
            "/api/admin/sponsored-ads/translations",
            get(translate::pending),
        )
        .route("/api/ads", get(inventory::serve))
        .route("/api/ads/click", post(inventory::click))
        .route(
            "/assets/advertiser.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/advertiser.js"),
                )
            }),
        );
    for base in ["/api/admin/sponsored-ads", "/api/advertise/ads"] {
        let item = axum::routing::patch(patch).delete(remove);
        let item = if base.contains("/admin/") {
            item.get(single).post(review)
        } else {
            item
        };
        r = r
            .route(base, get(list).post(create))
            .route(&format!("{base}/{{id}}"), item)
            .route(
                &format!("{base}/{{id}}/image"),
                put(picture).layer(DefaultBodyLimit::max(6 * 1024 * 1024)),
            );
    }
    r
}
async fn guard(tx: &Transaction<'_>, user: i32, admin: bool, verified: bool) -> Result<()> {
    if !rights(tx, user, verified).await? && admin {
        return Err(DENIED);
    }
    Ok(())
}
fn number(v: &Value) -> Result<i32> {
    v.as_i64()
        .and_then(|n| n.try_into().ok())
        .or_else(|| v.as_str()?.parse().ok())
        .ok_or(INVALID)
}
fn package(n: i32) -> Result<i32> {
    match n {
        1000 => Ok(500),
        5000 => Ok(1000),
        10000..=1000000 if n % 1000 == 0 => Ok(n / 1000 * 175),
        _ => Err(INVALID),
    }
}
fn link(s: &str) -> bool {
    Url::parse(s).is_ok_and(|url| {
        url.scheme() == "https"
            && url.password().is_none()
            && url.username().is_empty()
            && url
                .domain()
                .is_some_and(|s| s.trim_end_matches('.').contains('.'))
            && url.as_str().len() <= 2000
    })
}
fn daily(v: &Value) -> Result<Option<i32>> {
    if v.is_null() || v == "" {
        return Ok(None);
    }
    let n = number(v)?;
    if !(1..=1000000).contains(&n) {
        return Err(INVALID);
    }
    Ok(Some(n))
}
fn fields(v: &Value, admin: bool, prior: &Value) -> Result<Value> {
    let creating = prior.is_null();
    let mut row = prior.clone();
    let optional = admin && !creating;
    for key in ["title", "body", "url"] {
        if optional && v.get(key).is_none() {
            continue;
        }
        let s = field(v, key).trim();
        if s.contains('\0')
            || match key {
                "title" => s.is_empty() || s.encode_utf16().count() > 60,
                "body" => s.encode_utf16().count() > 140,
                _ => !link(s),
            }
        {
            return Err(INVALID);
        }
        row[key] = s.into();
    }
    let auto = v
        .get("autoTranslate")
        .or_else(|| prior.get("autoTranslate"))
        .unwrap_or(&Value::Bool(true))
        .as_bool()
        .ok_or(INVALID)?;
    row["autoTranslate"] = auto.into();
    if admin {
        let impressions = v
            .get("impressions")
            .or_else(|| prior.get("impressionsBought"))
            .map(number)
            .transpose()?
            .unwrap_or(1000);
        let price = v
            .get("priceCents")
            .or_else(|| prior.get("priceCents"))
            .map(number)
            .transpose()?
            .unwrap_or(1);
        let status = v
            .get("status")
            .or_else(|| prior.get("status"))
            .map(|v| v.as_str().ok_or(INVALID))
            .transpose()?
            .unwrap_or("active");
        let plan = v
            .get("plan")
            .or_else(|| prior.get("plan"))
            .map(|v| v.as_str().ok_or(INVALID))
            .transpose()?
            .unwrap_or("one_time");
        if !(1000..=1000000).contains(&impressions)
            || impressions % 1000 != 0
            || price < 1
            || !matches!(
                status,
                "draft" | "active" | "in_review" | "paused" | "completed"
            )
            || !matches!(plan, "one_time" | "monthly")
        {
            return Err(INVALID);
        }
        row["impressionsBought"] = impressions.into();
        row["priceCents"] = price.into();
        row["status"] = status.into();
        row["plan"] = plan.into();
        if let Some(d) = v.get("dailyLimit") {
            row["dailyLimit"] = json!(daily(d)?)
        }
        if let Some(reason) = v.get("rejectionReason") {
            row["rejectionReason"] = json!(
                reason
                    .as_str()
                    .map(|s| s.chars().take(300).collect::<String>())
            )
        }
        if let Some(date) = v.get("currentPeriodEnd") {
            if !date.is_null()
                && date.as_str().is_none_or(|s| {
                    DateTime::parse_from_rfc3339(s).is_err() && s.parse::<NaiveDate>().is_err()
                })
            {
                return Err(INVALID);
            }
            row["currentPeriodEnd"] = date.clone()
        }
    } else {
        let (plan, n, cost) = if v["plan"] == "monthly" {
            ("monthly", 15000, 2000)
        } else {
            let n = number(&v["impressions"])?;
            ("one_time", n, package(n)?)
        };
        row["plan"] = plan.into();
        row["impressionsBought"] = n.into();
        row["priceCents"] = cost.into();
        row["status"] = "draft".into();
        row["rejectionReason"] = Value::Null;
    }
    Ok(row)
}
async fn fetch(tx: &Transaction<'_>, id: i32) -> Result<Value> {
    let sql = format!(
        r#"SELECT row_to_json(r) FROM (SELECT {COLUMNS} FROM "SponsoredAd" WHERE id=$1 FOR UPDATE) r"#
    );
    Ok(tx
        .query_opt(&sql, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0))
}
async fn create(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(body): Json<Value>,
) -> Result<Response> {
    let admin = uri.path().contains("/admin/");
    let user = actor(&app, &h, true).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, admin, !admin).await?;
    let owner = if admin && body.get("userId").is_some() {
        number(&body["userId"]).map_err(|_| BAD)?
    } else {
        user
    };
    let f = fields(&body, admin, &Value::Null)?;
    let id:i32=tx.query_one(r#"INSERT INTO "SponsoredAd"("userId",title,body,url,"impressionsBought","priceCents",status,"dailyLimit","autoTranslate",plan,"paidDateTime","approvedDateTime","currentPeriodEnd")
 SELECT $1,v.title,v.body,v.url,v."impressionsBought",v."priceCents",v.status,v."dailyLimit",v."autoTranslate",v.plan,CASE WHEN v.status<>'draft' THEN now() END,CASE WHEN v.status IN ('active','paused','completed') THEN now() END,v."currentPeriodEnd"
 FROM jsonb_populate_record(NULL::"SponsoredAd",$2) v RETURNING id"#,&[&owner,&f]).await.map_err(write_error)?.get(0);
    let row = fetch(&tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    translate::schedule(app, id, &row);
    Ok((StatusCode::CREATED, Json(row)).into_response())
}
fn write_error(e: tokio_postgres::Error) -> StatusCode {
    match e.code().map(|c| &c.code()[..2]) {
        Some("22" | "23") => INVALID,
        _ => db_error(e),
    }
}
async fn patch(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let admin = uri.path().contains("/admin/");
    let user = actor(&app, &h, true).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, admin, false).await?;
    let row = fetch(&tx, id).await?;
    if !admin && row["userId"] != user {
        return Err(MISSING);
    }
    let keys = body.as_object().ok_or(BAD)?;
    let status = field(&row, "status");
    let mut ack = false;
    // A translation-only change never edits campaign terms or clears a
    // pending checkout. Both roles have already passed the access checks.
    if keys.len() == 1 && keys.contains_key("autoTranslate") {
        let auto = body["autoTranslate"].as_bool().ok_or(INVALID)?;
        tx.execute(
            r#"UPDATE "SponsoredAd" SET "autoTranslate"=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
            &[&id, &auto],
        )
        .await
        .map_err(db_error)?;
    } else if !admin && body["paused"].is_boolean() {
        let paused = body["paused"] == true;
        if status != if paused { "active" } else { "paused" } {
            return Err(CONFLICT);
        }
        let new = if paused { "paused" } else { "active" };
        tx.execute(
            r#"UPDATE "SponsoredAd" SET status=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
            &[&id, &new],
        )
        .await
        .map_err(db_error)?;
        ack = true
    } else if !admin && keys.contains_key("dailyLimit") {
        if status == "completed" {
            return Err(CONFLICT);
        }
        tx.execute(
            r#"UPDATE "SponsoredAd" SET "dailyLimit"=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
            &[&id, &daily(&body["dailyLimit"])?],
        )
        .await
        .map_err(db_error)?;
        ack = true
    } else {
        if !admin && (status != "draft" || row["needsRefund"] == true) {
            return Err(CONFLICT);
        }
        let f = fields(&body, admin, &row)?;
        tx.execute(r#"UPDATE "SponsoredAd" a SET title=v.title,body=v.body,url=v.url,"impressionsBought"=v."impressionsBought","priceCents"=v."priceCents",status=v.status,"dailyLimit"=v."dailyLimit","autoTranslate"=v."autoTranslate",plan=v.plan,"currentPeriodEnd"=v."currentPeriodEnd","rejectionReason"=v."rejectionReason",
 "stripeSessionId"=CASE WHEN a.status='draft' THEN NULL ELSE a."stripeSessionId" END, translations=CASE WHEN a.title=v.title AND a.body=v.body THEN a.translations ELSE '{}'::jsonb END,"utcUpdatedDateTime"=now()
 FROM jsonb_populate_record(NULL::"SponsoredAd",$2) v WHERE a.id=$1"#,&[&id,&f]).await.map_err(write_error)?;
    }
    let out = if ack {
        json!({"ok":true})
    } else {
        fetch(&tx, id).await?
    };
    tx.commit().await.map_err(db_error)?;
    if !ack {
        translate::schedule(app, id, &out);
    }
    Ok(Json(out))
}
async fn review(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, true, false).await?;
    let mut out = json!({"ok":true});
    let n=match field(&body,"action"){
 "approve"=>tx.execute(r#"UPDATE "SponsoredAd" SET status='active',"approvedDateTime"=now(),"rejectionReason"=NULL,"utcUpdatedDateTime"=now() WHERE id=$1 AND status='in_review' AND NOT "needsRefund""#,&[&id]).await.map_err(db_error)?,
 "reject"=>{
 let reason=field(&body,"reason").trim().chars().take(300).collect::<String>();
 if reason.is_empty(){return Err(INVALID)}
 // Preserve payment references until a moderator completes and verifies a manual refund.
 let row=tx.query_opt(r#"UPDATE "SponsoredAd" SET status='draft',"rejectionReason"=$2,"paidDateTime"=NULL,"needsRefund"=("stripePaymentIntent" IS NOT NULL OR "stripeSubscriptionId" IS NOT NULL),"utcUpdatedDateTime"=now() WHERE id=$1 AND status='in_review' RETURNING "needsRefund""#,&[&id,&reason]).await.map_err(db_error)?.ok_or(CONFLICT)?;
 out=json!({"refunded":!row.get::<_,bool>(0)});1
 }
 "refunded"=>tx.execute(r#"UPDATE "SponsoredAd" SET "needsRefund"=false,"stripePaymentIntent"=NULL,"stripeSubscriptionId"=NULL,"currentPeriodEnd"=NULL,"cancelAtPeriodEnd"=false,"utcUpdatedDateTime"=now() WHERE id=$1 AND "needsRefund""#,&[&id]).await.map_err(db_error)?,
 _=>return Err(BAD)
 };
    if n == 0 {
        return Err(CONFLICT);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(out))
}
async fn discard(name: &Value) {
    if let Some(s) = name.as_str().filter(|s| s.starts_with("adimg/")) {
        media::discard(s).await
    }
}
async fn remove(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
) -> Result<StatusCode> {
    let admin = uri.path().contains("/admin/");
    let user = actor(&app, &h, true).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, admin, false).await?;
    let row = fetch(&tx, id).await?;
    if row["needsRefund"] == true || (!admin && (row["userId"] != user || row["status"] != "draft"))
    {
        return Err(CONFLICT);
    }
    tx.execute(r#"DELETE FROM "SponsoredAd" WHERE id=$1"#, &[&id])
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    discard(&row["imageName"]).await;
    Ok(StatusCode::NO_CONTENT)
}
async fn picture(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
    mut form: Multipart,
) -> Result<Json<Value>> {
    let admin = uri.path().contains("/admin/");
    let user = actor(&app, &h, true).await?;
    let mut db = app.db().await?;
    {
        let tx = db.transaction().await.map_err(db_error)?;
        guard(&tx, user, admin, false).await?;
        let row = fetch(&tx, id).await?;
        if !admin && row["userId"] != user {
            return Err(MISSING);
        }
        tx.commit().await.map_err(db_error)?;
    }
    drop(db);
    let mut data = None;
    while let Some(f) = form.next_field().await.map_err(|_| BAD)? {
        if f.name() != Some("picture") {
            continue;
        }
        let mime = f.content_type().unwrap_or_default().to_owned();
        let b = f.bytes().await.map_err(|_| BAD)?;
        if !media::photo_mime(&mime, &b) {
            return Err(BAD);
        }
        if b.len() > 5 * 1024 * 1024 {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        data = Some(b);
        break;
    }
    let data = data.ok_or(BAD)?;
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = SLOTS
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    let pic = tokio::task::spawn_blocking(move || media::image_data(data.to_vec(), "ad"))
        .await
        .map_err(db_error)??;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, admin, false).await?;
    let row = fetch(&tx, id).await?;
    if !admin && (row["userId"] != user || row["status"] != "draft") {
        return Err(CONFLICT);
    }
    let name = format!(
        "adimg/{}-{}.{}",
        row["userId"],
        crate::random::uuid()?,
        pic.ext
    );
    let mut opts = object_store::PutOptions::default();
    opts.attributes
        .insert(object_store::Attribute::ContentType, pic.mime.into());
    media::store()?
        .put_opts(&media::key(&name), pic.bytes.into(), opts)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let saved = async {
        tx.execute(
            r#"UPDATE "SponsoredAd" SET "imageName"=$2,"utcUpdatedDateTime"=now() WHERE id=$1"#,
            &[&id, &name],
        )
        .await
        .map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }
    .await;
    if let Err(error) = saved {
        media::discard(&name).await;
        return Err(error);
    }
    discard(&row["imageName"]).await;
    Ok(Json(
        json!({"imageUrl":image_url(&json!({"thumbName":name}))}),
    ))
}
const STATS: &str = r#"WITH impressions AS (SELECT day,sum(count) AS n FROM "AdImpression" WHERE "adKey"=$1 AND day>(now() AT TIME ZONE 'UTC')::date-30 GROUP BY day),
 viewers AS (SELECT day,"viewerKey" FROM "AdUniqueViewer" WHERE "adKey"=$1 AND day>(now() AT TIME ZONE 'UTC')::date-30),
 clicks AS (SELECT ("utcCreatedDateTime" AT TIME ZONE 'UTC')::date AS day,city,region,country FROM "AdClick" WHERE "adKey"=$1 AND "utcCreatedDateTime">now()-interval '30 days'),
 places AS (SELECT city,region,country,count(*) AS clicks FROM clicks GROUP BY city,region,country),
 days AS (SELECT day,coalesce(i.n,0) AS impressions,coalesce(v.n,0) AS uniques,coalesce(c.n,0) AS clicks FROM impressions i FULL JOIN (SELECT day,count(*) AS n FROM viewers GROUP BY day) v USING(day) FULL JOIN (SELECT day,count(*) AS n FROM clicks GROUP BY day) c USING(day))
 SELECT json_build_object('impressions',coalesce((SELECT sum(n) FROM impressions),0),'clicks',(SELECT count(*) FROM clicks),'uniques',(SELECT count(DISTINCT "viewerKey") FROM viewers),'cities',coalesce((SELECT json_agg(p ORDER BY clicks DESC) FROM places p),'[]'::json),'byDay',coalesce((SELECT json_agg(d ORDER BY day) FROM days d),'[]'::json))"#;
async fn stats(tx: &Transaction<'_>, v: &mut Value) -> Result<()> {
    let key = format!("u:{}", v["id"]);
    v["stats"] = tx.query_one(STATS, &[&key]).await.map_err(db_error)?.get(0);
    Ok(())
}
async fn single(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, true, false).await?;
    let mut row = fetch(&tx, id).await?;
    stats(&tx, &mut row).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(row))
}
async fn list(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Query(q): Query<Params>,
) -> Result<Json<Vec<Value>>> {
    let user = actor(&app, &h, false).await?;
    let admin = uri.path().contains("/admin/");
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, admin, false).await?;
    let filter = if admin { q.get("status") } else { None };
    let owner = if admin {
        q.get("userId")
            .map(|s| s.parse::<i32>().map_err(|_| BAD))
            .transpose()?
    } else {
        Some(user)
    };
    let queue = owner.is_none() && filter.is_none();
    let order = if queue {
        r#"a."paidDateTime" NULLS LAST,a.id"#
    } else {
        "a.id DESC"
    };
    let names = if queue {
        r#",u."userName" AS "ownerName",u.email AS "ownerEmail",a."stripePaymentIntent",a."stripeSubscriptionId",coalesce(extract(epoch FROM now()-a."paidDateTime")/3600,0)::float8 AS "waitingHours""#
    } else if admin {
        r#",u."userName" AS "ownerName""#
    } else {
        ""
    };
    let cols = COLUMNS
        .split(',')
        .map(|s| format!("a.{s}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        r#"SELECT row_to_json(r) FROM (SELECT {cols}{names} FROM "SponsoredAd" a JOIN "User" u ON u.id=a."userId"
 WHERE ($1::integer IS NULL OR a."userId"=$1) AND ($2::text IS NULL OR a.status=$2) AND (NOT $3::boolean OR a.status='in_review' OR a."needsRefund") ORDER BY {order}) r"#
    );
    let mut rows = vec![];
    for r in tx
        .query(&sql, &[&owner, &filter, &queue])
        .await
        .map_err(db_error)?
    {
        let mut row: Value = r.get(0);
        if !admin {
            stats(&tx, &mut row).await?
        }
        rows.push(row);
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(rows))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_prices_drafts_and_disallows_private_links() {
        let mut v = json!({"title":"Title","url":"https://test.invalid","impressions":1000,"priceCents":1,"status":"active"});
        let row = fields(&v, false, &Value::Null).unwrap();
        assert_eq!(row["priceCents"], 500);
        assert_eq!(row["status"], "draft");
        v["impressions"] = json!(11000);
        assert_eq!(fields(&v, false, &Value::Null).unwrap()["priceCents"], 1925);
        v["plan"] = "monthly".into();
        assert_eq!(fields(&v, false, &Value::Null).unwrap()["priceCents"], 2000);
        for url in [
            "https://localhost",
            "https://127.0.0.1/a",
            "https://[::1]/",
            "http://test.invalid",
            "https://guest@test.invalid",
        ] {
            assert!(!link(url))
        }
    }
}
