use super::*;
const SOURCE: &str = r#"SELECT row_to_json(r) FROM (SELECT id,title,body,"autoTranslate",translations FROM "SponsoredAd" WHERE id=$1 FOR UPDATE) r"#;
async fn source(tx: &Transaction<'_>, id: i32) -> Result<Value> {
    Ok(tx
        .query_opt(SOURCE, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0))
}
fn hash(v: &Value) -> String {
    hex::encode(Sha256::digest(json!([v["title"], v["body"]]).to_string()))
}
pub(super) fn translation(text: &Value, source: &Value) -> Option<Value> {
    let title = text["title"].as_str()?;
    let body = text["body"].as_str()?;
    if title.trim().is_empty()
        || title.encode_utf16().count() > 240
        || body.encode_utf16().count() > 560
        || field(source, "body").trim().is_empty() != body.trim().is_empty()
    {
        return None;
    }
    Some(json!({"title":title.trim(),"body":body.trim()}))
}
fn export(mut src: Value) -> Value {
    let mut translations = json!({});
    let mut missing = vec![];
    let mut locales = vec![];
    for &(lang, _) in locale::LANGUAGES {
        locales.push(lang);
        if let Some(t) = translation(&src["translations"][lang], &src) {
            translations[lang] = t
        } else {
            missing.push(lang)
        }
    }
    src["translations"] = translations;
    src["sourceHash"] = hash(&src).into();
    src["locales"] = json!(locales);
    src["missingLocales"] = json!(missing);
    src
}
pub(super) async fn read(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, true, false).await?;
    let row = source(&tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(export(row)))
}
pub(super) async fn write(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, true, false).await?;
    let s = field(&v, "sourceHash");
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(INVALID);
    }
    let raw = v["translations"]
        .as_object()
        .filter(|o| !o.is_empty())
        .ok_or(INVALID)?;
    let auto = v
        .get("autoTranslate")
        .map(|v| v.as_bool().ok_or(INVALID))
        .transpose()?;
    let src = source(&tx, id).await?;
    if hash(&src) != s {
        return Err(CONFLICT);
    }
    let mut saved = json!({});
    for (k, value) in raw {
        if !locale::LANGUAGES.iter().any(|(lang, _)| *lang == k) {
            return Err(INVALID);
        }
        saved[k] = translation(value, &src).ok_or(INVALID)?;
    }
    let auto:bool=tx.query_one(r#"UPDATE "SponsoredAd" SET translations=translations||$2::jsonb,"autoTranslate"=coalesce($3,"autoTranslate"),"utcUpdatedDateTime"=now() WHERE id=$1 RETURNING "autoTranslate""#,&[&id,&saved,&auto]).await.map_err(db_error)?.get(0);
    tx.commit().await.map_err(db_error)?;
    Ok(Json(
        json!({"saved":raw.len(),"locales":raw.keys().collect::<Vec<_>>(),"sourceHash":s,"autoTranslate":auto}),
    ))
}
pub(super) async fn pending(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    guard(&tx, user, true, false).await?;
    let limit = q
        .get("limit")
        .map(|s| s.parse::<i64>().map_err(|_| BAD))
        .transpose()?
        .unwrap_or(25);
    let after = q
        .get("after")
        .map(|s| s.parse::<i32>().map_err(|_| BAD))
        .transpose()?
        .unwrap_or(0);
    if !(1..=25).contains(&limit) || after < 0 {
        return Err(BAD);
    }
    let rows=tx.query(r#"SELECT row_to_json(r) FROM (SELECT id,title,body,"autoTranslate",translations FROM "SponsoredAd" WHERE "autoTranslate" AND id>$1 ORDER BY id LIMIT $2) r"#,&[&after,&limit]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    let mut ads = vec![];
    let mut next = Value::Null;
    for (i, row) in rows.into_iter().enumerate() {
        let mut v = export(row.get(0));
        if (i + 1) as i64 == limit {
            next = v["id"].clone()
        }
        if !items(&v, "missingLocales").is_empty() {
            v.as_object_mut()
                .unwrap()
                .retain(|k, _| !matches!(k.as_str(), "autoTranslate" | "translations" | "locales"));
            ads.push(v)
        }
    }
    Ok(Json(json!({"ads":ads,"nextAfter":next})))
}
