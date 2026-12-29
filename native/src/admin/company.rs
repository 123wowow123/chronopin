use super::*;
use axum::{extract::Path, routing::put};
const BAD: S = S::BAD_REQUEST;
const MISSING: S = S::NOT_FOUND;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/industry-forecasts", put(industry))
        .route("/api/admin/company-segments", put(segments))
        .route("/api/companies/{id}/executives", put(company))
        .route("/api/companies/{id}/parent", put(company))
}
mod forecasts {
    use chrono::NaiveDate;
    use serde_json::{Value, json};
    use std::collections::BTreeSet;
    use tokio_postgres::Transaction;
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
    include!("../industry_shared.rs");
    pub(super) fn compare(prev: &Value, next: &Value) -> bool {
        check_change(prev, next).is_ok()
    }
}
async fn industry(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let id = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, id, false).await? {
        return Err(S::FORBIDDEN);
    }
    let saved = if v["snapshot"].is_array() && v.as_object().is_some_and(|o| o.len() == 2) {
        let slug = v["slug"].as_str().ok_or(BAD)?;
        let Some(row) = tx
            .query_opt(
                r#"SELECT snapshot FROM "IndustryForecast" WHERE slug=$1 FOR UPDATE"#,
                &[&slug],
            )
            .await
            .map_err(db_error)?
        else {
            return Ok(Json(json!({"saved":false})));
        };
        let prev = row.get::<_, Option<V>>(0).unwrap_or(json!([]));
        if !forecasts::compare(&prev, &v["snapshot"]) {
            return Err(BAD);
        }
        tx.execute(
            r#"UPDATE "IndustryForecast" SET snapshot=$2,"checkedAt"=now() WHERE slug=$1"#,
            &[&slug, &v["snapshot"]],
        )
        .await
        .map_err(db_error)?
            == 1
    } else {
        forecasts::save(&tx, &v, None, false)
            .await
            .map_err(|_| BAD)?;
        true
    };
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"saved":saved})))
}
fn required(v: &V) -> Result<String> {
    Ok(v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .ok_or(BAD)?
        .chars()
        .take(200)
        .collect())
}
async fn segments(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    let name = required(&v["company"])?;
    let id: i32 = tx
        .query_opt(
            r#"SELECT id FROM "Company" WHERE name=$1::text::citext FOR UPDATE"#,
            &[&name],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0);
    let mut rows = vec![];
    for raw in v["rows"].as_array().ok_or(BAD)? {
        let day = raw["periodEnd"]
            .as_str()
            .filter(|s| s.len() == 10 && s.parse::<chrono::NaiveDate>().is_ok())
            .ok_or(BAD)?;
        let pin = raw["pinId"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(BAD)?;
        tx.query_opt(r#"SELECT id FROM "Pin" WHERE id=$1 AND "companyId"=$2 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&pin,&id]).await.map_err(db_error)?.ok_or(BAD)?;
        rows.push(json!({"period":required(&raw["period"])?,"periodEnd":day,"amountBillions":raw["amountBillions"].as_f64().ok_or(BAD)?,"segment":required(&raw["segment"])?,"pinId":pin,"companyId":id}));
    }
    tx.execute(
        r#"DELETE FROM "CompanySegmentRevenue" WHERE "companyId"=$1"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    tx.execute(r#"INSERT INTO "CompanySegmentRevenue" SELECT * FROM jsonb_populate_recordset(NULL::"CompanySegmentRevenue",$1)"#,&[&json!(rows)]).await.map_err(|_|BAD)?;
    let list = tx
        .query(
            &format!(
                "SELECT row_to_json(r) FROM ({}) r",
                crate::admin_reads::SEGMENTS
            ),
            &[&id],
        )
        .await
        .map_err(db_error)?
        .iter()
        .map(|r| r.get::<_, V>(0))
        .collect::<Vec<_>>();
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"rows":list})))
}
fn rank(title: &str) -> usize {
    let t = title.to_lowercase();
    let words = t.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
    if words.contains(&"ceo") || t.contains("chief executive") {
        1
    } else if words.contains(&"president") && !["vice", "svp", "evp"].iter().any(|s| t.contains(s))
    {
        2
    } else if words.contains(&"cfo") || t.contains("chief financial") {
        3
    } else if words.contains(&"coo") || t.contains("chief operating") {
        4
    } else if words.contains(&"cto")
        || t.contains("chief technology")
        || t.contains("chief technical")
    {
        5
    } else {
        6
    }
}
fn amount(v: &V) -> Option<i64> {
    v.as_f64()
        .filter(|n| (0.0..1e12).contains(n))
        .map(|n| n.round() as i64)
}
fn year(v: &V) -> Option<i64> {
    v.as_i64().filter(|n| (1991..2100).contains(n))
}
fn executive(id: i32, v: &V) -> Result<V> {
    let title = required(&v["title"])?;
    let estimated = v["estimated"] == true;
    let note = if estimated {
        v["estimateNote"]
            .as_str()
            .map(|s| s.trim().chars().take(1000).collect::<String>())
    } else {
        None
    };
    let url = v["sourceUrl"].as_str().filter(|s| {
        url::Url::parse(s).is_ok_and(|u| {
            u.scheme() == "https"
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
    });
    let history=v["payHistory"].as_array().into_iter().flatten().take(4).filter_map(|e|Some(json!({"year":year(&e["year"])?,"total":amount(&e["total"]).filter(|n|*n>0)?,"stockAwards":amount(&e["stockAwards"])}))).collect::<Vec<_>>();
    let mut data = json!({"companyId":id,"name":required(&v["name"])?,"title":title,"rank":rank(&title),"currency":v["currency"].as_str().filter(|s|s.len()==3&&s.bytes().all(|b|b.is_ascii_alphabetic())).unwrap_or("USD"),"fiscalYear":year(&v["fiscalYear"]),"sourceUrl":url,"estimated":estimated,"estimateNote":note,"origin":if v["origin"]=="sec"{"sec"}else{"hand"},"payHistory":if history.is_empty(){None}else{Some(history)}});
    for field in [
        "salary",
        "totalCompensation",
        "bonus",
        "stockAwards",
        "optionAwards",
        "incentivePay",
        "pensionChange",
        "otherCompensation",
    ] {
        data[field] = json!(amount(&v[field]))
    }
    Ok(data)
}
async fn company(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Path(id): Path<i32>,
    Json(b): Json<V>,
) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    if id <= 0 {
        return Err(BAD);
    }
    let parent = uri.path().ends_with("/parent");
    if parent {
        tx.query_one("SELECT pg_advisory_xact_lock(7031,0)", &[])
            .await
            .map_err(db_error)?;
    }
    tx.query_opt(r#"SELECT id FROM "Company" WHERE id=$1 FOR UPDATE"#, &[&id])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    let reply = if parent {
        let value = b.get("parent").ok_or(BAD)?;
        let next = if value.is_null() {
            V::Null
        } else {
            let name = required(value)?;
            let wiki = b["wikiUrl"].as_str().filter(|s| {
                url::Url::parse(s).is_ok_and(|u| {
                    u.scheme() == "https"
                        && u.domain().is_some_and(|d| d.ends_with(".wikipedia.org"))
                })
            });
            tx.query_one(r#"INSERT INTO "Company" (name,"wikiUrl") VALUES($1::text::citext,$2) ON CONFLICT(name) DO UPDATE SET "wikiUrl"=coalesce("Company"."wikiUrl",excluded."wikiUrl") RETURNING json_build_object('id',id,'name',name)"#,&[&name,&wiki]).await.map_err(db_error)?.get(0)
        };
        let target = next["id"].as_i64().map(|n| n as i32);
        if tx.query_opt(r#"WITH RECURSIVE ancestors AS (SELECT id,"parentCompanyId" FROM "Company" WHERE id=$1 UNION SELECT c.id,c."parentCompanyId" FROM "Company" c JOIN ancestors a ON a."parentCompanyId"=c.id) SELECT 1 FROM ancestors WHERE id=$2"#,&[&target,&id]).await.map_err(db_error)?.is_some(){return Err(S::CONFLICT)}
        tx.execute(r#"UPDATE "Company" SET "parentCompanyId"=$2,"utcParentCheckedDateTime"=now() WHERE id=$1"#,&[&id,&target]).await.map_err(db_error)?;
        json!({"parent":next})
    } else {
        let rows = b
            .as_array()
            .filter(|rows| rows.len() <= 30)
            .ok_or(BAD)?
            .iter()
            .map(|r| executive(id, r))
            .collect::<Result<Vec<_>>>()?;
        let names = rows
            .iter()
            .map(|r| r["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        tx.execute(
            r#"DELETE FROM "CompanyExecutive" WHERE "companyId"=$1 AND NOT (name=ANY($2::text[]))"#,
            &[&id, &names],
        )
        .await
        .map_err(db_error)?;
        for row in &rows {
            tx.execute(include_str!("executive.sql"), &[row])
                .await
                .map_err(db_error)?;
        }
        json!({"saved":rows.len()})
    };
    tx.commit().await.map_err(db_error)?;
    Ok(Json(reply))
}
#[test]
fn ordering() {
    assert_eq!(rank("Executive Vice President, Chief Financial Officer"), 3);
    assert_eq!(rank("President and CEO"), 1);
    assert_eq!(rank("Independent Director"), 6);
}
