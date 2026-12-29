use super::*;
fn prefix() -> String {
    format!(
        "{}/outcome-photos/",
        std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
            .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into())
            .trim_end_matches('/')
    )
}
fn text<'a>(r: &'a V, key: &str, max: usize) -> Result<&'a str> {
    r[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= max)
        .ok_or(BAD)
}
fn validate(r: &V) -> Result<V> {
    let label = text(r, "label", 200)?;
    let person = text(r, "person", 200)?;
    let author = text(r, "authorName", 300)?;
    let credit = text(r, "authorUrl", 4000)?;
    let kind = r["kind"].as_str().unwrap_or("person");
    if !matches!(kind, "logo" | "person" | "cover") || import::address(credit)?.scheme() != "https"
    {
        return Err(BAD);
    }
    let mut row =
        json!({"label":label,"person":person,"authorName":author,"authorUrl":credit,"kind":kind});
    if let Some(source) = r["imageSource"].as_str().filter(|s| !s.is_empty()) {
        if import::address(source)?.scheme() != "https" {
            return Err(BAD);
        }
        row["imageSource"] = json!(source);
    } else {
        let src = text(r, "imageUrl", 4000)?;
        let file = src.strip_prefix(&prefix()).ok_or(BAD)?;
        if file.is_empty()
            || file.contains("..")
            || !file
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err(BAD);
        }
        row["imageUrl"] = json!(src);
    }
    Ok(row)
}
async fn picture(id: i32, source: &str, person: bool) -> Result<String> {
    let _permit = SLOTS.acquire().await.map_err(|_| OFF)?;
    let (_, data) = import::bounded(import::address(source)?, 15 * MB).await?;
    let pic = tokio::task::spawn_blocking(move || {
        image_data(data, if person { "person" } else { "editor" })
    })
    .await
    .map_err(|_| BAD)??;
    let file = format!("{id}-{}.{}", uuid()?, pic.ext);
    let mut opts = PutOptions::default();
    opts.attributes
        .insert(Attribute::ContentType, pic.mime.into());
    store()?
        .put_opts(
            &key(&format!("outcome-photos/{file}")),
            pic.bytes.into(),
            opts,
        )
        .await
        .map_err(|_| OFF)?;
    Ok(format!("{}{file}", prefix()))
}
async fn allowed(db: &tokio_postgres::Client, id: i32, user: i32) -> Result<()> {
    let r=db.query_opt(r#"SELECT coalesce(p."userId"=$2 OR u.role='admin',false) FROM "Pin" p JOIN "User" u ON u.id=$2 AND u."utcDeletedDateTime" IS NULL WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id,&user]).await.map_err(db_error)?.ok_or(MISSING)?;
    if r.get::<_, bool>(0) {
        Ok(())
    } else {
        Err(S::FORBIDDEN)
    }
}
pub(super) async fn save(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    allowed(&db, id, user).await?;
    drop(db);
    let rows = v["photos"]
        .as_array()
        .filter(|a| (1..=30).contains(&a.len()))
        .ok_or(BAD)?
        .iter()
        .map(validate)
        .collect::<Result<Vec<_>>>()?;
    let mut saved = vec![];
    for mut r in rows {
        if let Some(src) = r["imageSource"].as_str() {
            let Ok(link) = picture(id, src, r["kind"] == "person").await else {
                continue;
            };
            r["imageUrl"] = json!(link);
        }
        saved.push(r)
    }
    if saved.is_empty() {
        return Err(S::UNPROCESSABLE_ENTITY);
    }
    let mut db = app.pool.get().await.map_err(db_error)?;
    allowed(&db, id, user).await?;
    let tx = db.transaction().await.map_err(db_error)?;
    for r in saved {
        tx.execute(r#"INSERT INTO "PinOutcomePhoto" ("pinId",label,person,kind,"imageUrl","imageSource","authorName","authorUrl") SELECT $1,label,person,kind,"imageUrl","imageSource","authorName","authorUrl" FROM jsonb_populate_record(NULL::"PinOutcomePhoto",$2) ON CONFLICT ("pinId",label) DO UPDATE SET person=excluded.person,kind=excluded.kind,"imageUrl"=excluded."imageUrl","imageSource"=excluded."imageSource","authorName"=excluded."authorName","authorUrl"=excluded."authorUrl""#,&[&id,&r]).await.map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(&app).await;
    crate::api::read_resource(&app, id, "outcome-photos").await
}
#[test]
fn credits_and_storage() {
    let mut v = json!({"label":"A","person":"A","imageUrl":format!("{}file.jpg",prefix()),"authorUrl":"https://example.org/a"});
    assert!(validate(&v).is_err());
    v["authorName"] = json!("Photo agency");
    assert!(validate(&v).is_ok());
    v["imageUrl"] = json!(format!("{}../secret", prefix()));
    assert!(validate(&v).is_err());
}
