use super::*;
pub(super) async fn resolve(tx: &Transaction<'_>, v: &V, data: &mut V) -> Result<()> {
    let Some(value) = v.get("company") else {
        return Ok(());
    };
    let name = match value {
        V::Null => "",
        V::String(s) => s.trim(),
        _ => return Err(BAD),
    };
    if name.is_empty() {
        data["companyId"] = V::Null;
        return Ok(());
    }
    if name.chars().count() > 300 {
        return Err(BAD);
    }
    let wiki = v["companyWikiUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(s) = wiki
        && (!http(s)
            || s.len() > 2048
            || !url::Url::parse(s).is_ok_and(|u| {
                u.scheme() == "https" && u.domain().is_some_and(|d| d.ends_with(".wikipedia.org"))
            }))
    {
        return Err(BAD);
    }
    let id:i32=tx.query_one(r#"INSERT INTO "Company" (name,"wikiUrl") VALUES ($1::text::citext,$2) ON CONFLICT (name) DO UPDATE SET "wikiUrl"=coalesce("Company"."wikiUrl",excluded."wikiUrl"),"utcUpdatedDateTime"=CASE WHEN "Company"."wikiUrl" IS NULL AND excluded."wikiUrl" IS NOT NULL THEN now() ELSE "Company"."utcUpdatedDateTime" END RETURNING id"#,&[&name,&wiki]).await.map_err(write_error)?.get(0);
    data["companyId"] = json!(id);
    Ok(())
}
fn valid(points: &V) -> bool {
    points.as_array().is_some_and(|a| {
        (2..=5000).contains(&a.len())
            && a.iter().all(|p| {
                p.as_array().is_some_and(|p| {
                    p.len() == 2
                        && p[0].as_f64().is_some_and(|x| x.abs() <= 90.)
                        && p[1].as_f64().is_some_and(|x| x.abs() <= 540.)
                })
            })
    })
}
pub(super) async fn save(tx: &Transaction<'_>, id: i32, v: &V) -> Result<()> {
    let Some(f) = v.get("flightPath") else {
        return Ok(());
    };
    if f.is_null() {
        tx.execute(r#"DELETE FROM "PinFlightPath" WHERE "pinId"=$1"#, &[&id])
            .await
            .map_err(db_error)?;
        return Ok(());
    }
    if !valid(&f["points"]) {
        return Err(BAD);
    }
    let label = f["label"].as_str().map(str::trim);
    let source = f["sourceUrl"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if source.is_some_and(|s| !http(s) || s.len() > 500)
        || label.is_some_and(|s| s.chars().count() > 200)
    {
        return Err(BAD);
    }
    let estimated = match f.get("estimated") {
        Some(n) => n.as_bool().ok_or(BAD)?,
        None => true,
    };
    tx.execute(r#"INSERT INTO "PinFlightPath" ("pinId",label,"sourceUrl",estimated,points) VALUES ($1,$2,$3,$4,$5) ON CONFLICT ("pinId") DO UPDATE SET label=excluded.label,"sourceUrl"=excluded."sourceUrl",estimated=excluded.estimated,points=excluded.points,"utcUpdatedDateTime"=now()"#,&[&id,&label,&source,&estimated,&f["points"]]).await.map_err(write_error)?;
    Ok(())
}
#[test]
fn dateline() {
    assert!(valid(&json!([[50, 179], [48, 181]])));
    assert!(!valid(&json!([[50, 179], [91, 180]])));
    assert!(!valid(&json!([[1, 3]])));
    assert!(!valid(&json!([[0, 0], [0, 541]])));
}
