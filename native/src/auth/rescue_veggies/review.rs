use super::*;
use axum::{
    extract::Path,
    response::{Html, Redirect},
};
use std::io::Write;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/admin/rescue-veggies", get(page))
        .route("/api/admin/rescue-veggies", get(list))
        .route("/api/admin/rescue-veggies/training", get(training))
        .route("/api/admin/rescue-veggies/{id}", get(image).post(decide))
}

async fn admin(app: &App, h: &HeaderMap, write: bool) -> Result<(i32, deadpool_postgres::Object)> {
    if write && h.get("x-review-action").and_then(|s| s.to_str().ok()) != Some("review") {
        return Err(StatusCode::FORBIDDEN);
    }
    let user = crate::social::actor(app, h, write).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, user, false).await? {
        return Err(StatusCode::FORBIDDEN);
    }
    tx.commit().await.map_err(db_error)?;
    Ok((user, db))
}
async fn page(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    match admin(&app, &h, false).await {
        Err(StatusCode::UNAUTHORIZED) => {
            return Ok((
                [PRIVATE],
                Redirect::temporary("/login?next=/admin/rescue-veggies"),
            )
                .into_response());
        }
        Err(code) => return Err(code),
        Ok(_) => {}
    }
    Ok(([PRIVATE,("x-robots-tag","noindex, nofollow"),("referrer-policy","no-referrer"),("content-security-policy","default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")],Html(include_str!("review.html"))).into_response())
}
#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    offset: i64,
    status: Option<String>,
    pest: Option<String>,
}
fn state(s: &str) -> bool {
    matches!(s, "approved" | "pending" | "rejected")
}
fn valid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
async fn list(State(app): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Result<Response> {
    let (_, db) = admin(&app, &h, false).await?;
    let status = p.status.as_deref().unwrap_or("pending");
    let pest = p.pest.as_deref().unwrap_or("");
    if !state(status) || p.offset < 0 || (!pest.is_empty() && !PESTS.contains(&pest)) {
        return Err(INVALID);
    }
    let data:Value=db.query_one(r#"
 WITH matches AS (SELECT receipt,received,pest,feedback,decision,identification,revision,box FROM "RescueVeggiesMatch"
 WHERE $1='' OR coalesce(identification,pest)=$1)
 SELECT jsonb_build_object('counts',(SELECT jsonb_object_agg(decision,n) FROM (SELECT decision,count(*) n FROM matches GROUP BY decision)c),
 'rows',(SELECT jsonb_agg(x) FROM (SELECT * FROM matches WHERE decision=$2 ORDER BY received DESC, receipt LIMIT 12 OFFSET $3)x))"#,&[&pest,&status,&p.offset]).await.map_err(db_error)?.get(0);
    Ok(([PRIVATE], Json(json!({"data":data,"pests":PESTS}))).into_response())
}
async fn image(State(app): State<App>, h: HeaderMap, Path(id): Path<String>) -> Result<Response> {
    let (_, db) = admin(&app, &h, false).await?;
    if !valid(&id) {
        return Err(INVALID);
    }
    let bytes: Vec<u8> = db
        .query_opt(
            r#"SELECT jpeg FROM "RescueVeggiesMatch" WHERE receipt=$1::text::uuid"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(StatusCode::NOT_FOUND)?
        .get(0);
    Ok((
        [
            PRIVATE,
            ("content-type", "image/jpeg"),
            ("x-content-type-options", "nosniff"),
            ("cross-origin-resource-policy", "same-origin"),
        ],
        bytes,
    )
        .into_response())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    revision: i32,
    decision: String,
    identification: Option<String>,
}
async fn decide(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(r): Json<Review>,
) -> Result<Response> {
    let (user, db) = admin(&app, &h, true).await?;
    if !valid(&id)
        || !state(&r.decision)
        || r.identification
            .as_deref()
            .is_some_and(|v| !PESTS.contains(&v))
        || (r.decision == "approved" && r.identification.is_none())
    {
        return Err(INVALID);
    }
    let count=db.execute(r#"UPDATE "RescueVeggiesMatch" SET identification=$1,decision=$2,revision=revision+1,
 history=history||jsonb_build_array(jsonb_build_object('reviewer',$3::integer,'at',now(),'decision',$2::text,'label',$1::text))
 WHERE receipt=$4::text::uuid AND revision=$5 AND EXISTS (SELECT FROM "User" WHERE id=$3 AND role='admin' AND "utcDeletedDateTime" IS NULL)"#,&[&r.identification,&r.decision,&user,&id,&r.revision]).await.map_err(db_error)?;
    if count != 1 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(([PRIVATE], StatusCode::NO_CONTENT).into_response())
}
async fn training(State(app): State<App>, h: HeaderMap, Query(p): Query<Page>) -> Result<Response> {
    let (_, db) = admin(&app, &h, false).await?;
    let pest = p.pest.as_deref().unwrap_or("");
    if p.offset < 0 || (!pest.is_empty() && !PESTS.contains(&pest)) {
        return Err(INVALID);
    }
    let rows=db.query(r#"SELECT receipt::text, identification, jpeg, box FROM "RescueVeggiesMatch"
 WHERE decision='approved' AND ($1='' OR identification=$1) ORDER BY received DESC,receipt LIMIT 12 OFFSET $2"#,&[&pest,&p.offset]).await.map_err(db_error)?;
    if rows.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for row in rows {
        let label: &str = row.get(1);
        if !PESTS.contains(&label) {
            return Err(INVALID);
        }
        let id: &str = row.get(0);
        zip.start_file(format!("{label}/{id}.jpg"), opts)
            .map_err(|_| OFF)?;
        zip.write_all(row.get::<_, &[u8]>(2)).map_err(|_| OFF)?;
        if let Some(coords) = row.get::<_, Option<Vec<i32>>>(3) {
            let bounds: Vec<_> = coords.iter().map(|v| f64::from(*v) / 10000.0).collect();
            let annotation = json!({"label":label,"source":"user","normalized_xyxy":bounds});
            zip.start_file(format!("{label}/{id}.json"), opts)
                .map_err(|_| OFF)?;
            zip.write_all(annotation.to_string().as_bytes())
                .map_err(|_| OFF)?;
        }
    }
    let bytes = zip.finish().map_err(|_| OFF)?.into_inner();
    Ok((
        [
            PRIVATE,
            ("content-type", "application/zip"),
            (
                "content-disposition",
                "attachment; filename=approved-matches.zip",
            ),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
pub(super) async fn exercise(
    client: &reqwest::Client,
    target: &str,
    db: &deadpool_postgres::Object,
) {
    db.batch_execute(r#"CREATE TABLE "User"(id int primary key,role text,password text,"utcDeletedDateTime" timestamptz,"emailVerifiedDateTime" timestamptz,email text,provider text);
 INSERT INTO "User" (id,role) VALUES(1,'admin'),(2,'reader')"#).await.unwrap();
    let root = target.split("/api/").next().unwrap();
    let api = format!("{root}/api/admin/rescue-veggies");
    let page = format!("{root}/admin/rescue-veggies");
    let id = "a6293e86-7e42-4aa4-8459-455ae4ea89ed";
    let photo = format!("{api}/{id}");
    let training = format!("{api}/training");
    let secret = "temporary-inbox-test";
    let fake = App {
        pool: deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
            tokio_postgres::Config::new(),
            tokio_postgres::NoTls,
        ))
        .build()
        .unwrap()
        .into(),
        redis: None,
        origin: "http://localhost".into(),
        secret: Some(secret.into()),
    };
    let token = |n| {
        session(
            &fake,
            secret,
            n,
            "admin".to_owned(),
            fingerprint(secret, ""),
        )
        .unwrap()
        .0
    };
    let key = token(1);
    let get = |u: &str| client.get(u).bearer_auth(&key);
    for url in [&api, &photo, &training, &page] {
        assert_eq!(
            client
                .get(url)
                .bearer_auth(token(2))
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        if url != &page {
            assert_eq!(client.get(url).send().await.unwrap().status(), 401)
        }
    }
    assert_eq!(get(&page).send().await.unwrap().status(), 200);
    let img = get(&photo).send().await.unwrap();
    assert_eq!(img.headers()["cache-control"], "private, no-store");
    assert!(img.bytes().await.unwrap().starts_with(&[255, 216]));
    let list = get(&api)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(
        list["data"]["rows"][0]["box"],
        json!([100, 200, 7500, 9800])
    );
    assert_eq!(list["data"]["rows"][0]["pest"], "hornworm");
    assert!(list["data"]["rows"][0].get("jpeg").is_none());
    let review = |n: i32, s: &str, label: &str| {
        client
            .post(&photo)
            .bearer_auth(&key)
            .header("x-review-action", "review")
            .json(&json!({"revision":n,"decision":s,"identification":label}))
    };
    assert_eq!(
        review(0, "approved", "bee")
            .header("origin", "https://other.invalid")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        review(0, "approved", "invalid")
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(
        review(0, "pending", "bee").send().await.unwrap().status(),
        204
    );
    assert_eq!(get(&training).send().await.unwrap().status(), 404);
    assert_eq!(
        review(0, "approved", "bee").send().await.unwrap().status(),
        409
    );
    assert_eq!(
        review(1, "approved", "bee").send().await.unwrap().status(),
        204
    );
    let zip = get(&training).send().await.unwrap().bytes().await.unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    assert_eq!(zip.len(), 2);
    let annotation: Value = serde_json::from_reader(zip.by_index(1).unwrap()).unwrap();
    assert_eq!(
        annotation["normalized_xyxy"],
        json!([0.01, 0.02, 0.75, 0.98])
    );
    assert_eq!(annotation["label"], "bee");
    assert_eq!(
        zip.by_index(0).unwrap().name().unwrap(),
        format!("bee/{id}.jpg")
    );
    assert_eq!(
        review(2, "rejected", "bee").send().await.unwrap().status(),
        204
    );
    assert_eq!(get(&training).send().await.unwrap().status(), 404);
    let r = db
        .query_one(
            r#"SELECT pest,identification,jsonb_array_length(history) FROM "RescueVeggiesMatch""#,
            &[],
        )
        .await
        .unwrap();
    assert_eq!(r.get::<_, String>(0), "hornworm");
    assert_eq!(r.get::<_, String>(1), "bee");
    assert_eq!(r.get::<_, i32>(2), 3);
}
