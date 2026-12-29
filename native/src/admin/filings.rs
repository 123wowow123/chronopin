use super::*;
use axum::routing::post;
use deadpool_postgres::Transaction;
const BAD: S = S::BAD_REQUEST;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/person-campaigns", post(import))
        .route("/api/admin/person-trades", post(import))
}
fn bad(e: tokio_postgres::Error) -> S {
    if e.code()
        .is_some_and(|s| matches!(&s.code()[..2], "22" | "23"))
    {
        BAD
    } else {
        db_error(e)
    }
}
fn list(v: &V, max: usize) -> Result<&[V]> {
    v.as_array()
        .map(Vec::as_slice)
        .filter(|a| a.len() <= max)
        .ok_or(BAD)
}
fn trim(v: &V, max: usize) -> Option<String> {
    v.as_str()
        .map(|s| s.trim().chars().take(max).collect::<String>())
        .filter(|s| !s.is_empty())
}
async fn campaigns(tx: &Transaction<'_>, id: i32, cycles: &[V]) -> Result<()> {
    for c in cycles {
        let cycle = c["cycle"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(BAD)?;
        let mut chars = c["fecCandidateId"].as_str().ok_or(BAD)?.chars();
        if !matches!(chars.next(), Some('H' | 'S'))
            || !chars.next().is_some_and(|c| c.is_ascii_digit())
            || !c["sourceUrl"]
                .as_str()
                .is_some_and(|s| s.starts_with("https://www.fec.gov/"))
        {
            return Err(BAD);
        }
        tx.execute(
            r#"DELETE FROM "PersonCampaign" WHERE "personId"=$1 AND cycle=$2::int"#,
            &[&id, &cycle],
        )
        .await
        .map_err(db_error)?;
        for (rows, sql, max) in [
            (std::slice::from_ref(c), include_str!("campaign0.sql"), 0),
            (
                list(&c["rivals"], 1000)?,
                include_str!("campaign1.sql"),
                120,
            ),
            (list(&c["pacs"], 5000)?, include_str!("campaign2.sql"), 200),
        ] {
            for raw in rows {
                if !raw.is_object() {
                    return Err(BAD);
                }
                let mut data = raw.clone();
                if max > 0 {
                    data["name"] = json!(trim(&raw["name"], max).ok_or(BAD)?);
                }
                data["cycle"] = json!(cycle);
                data["personId"] = json!(id);
                tx.execute(sql, &[&data]).await.map_err(bad)?;
            }
        }
    }
    Ok(())
}
fn date(v: &V) -> Option<chrono::NaiveDate> {
    v.as_str().filter(|s| s.len() == 10)?.parse().ok()
}
fn trade(t: &V) -> Option<V> {
    let owner = match t["owner"].as_str() {
        Some(o @ ("spouse" | "joint" | "dependent")) => o,
        _ => "self",
    };
    let kind = t["txType"]
        .as_str()
        .filter(|s| matches!(*s, "purchase" | "sale" | "partial" | "exchange" | "other"))?;
    let asset = trim(&t["asset"], 300)?;
    let ticker = t["ticker"].as_str().filter(|s| {
        s.len() <= 16
            && s.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
            && s.bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || b".-".contains(&c))
    });
    let asset_type = t["assetType"]
        .as_str()
        .filter(|s| s.len() == 2 && s.bytes().all(|c| c.is_ascii_uppercase()));
    let money = |key: &str| {
        t[key]
            .as_f64()
            .filter(|n| *n >= 0. && *n < i64::MAX as f64)
            .map(|n| n.round() as i64)
    };
    Some(
        json!({"owner":owner,"asset":asset,"ticker":ticker,"assetType":asset_type,"txType":kind,"txDate":date(&t["txDate"])?,"notifiedDate":date(&t["notifiedDate"]),"amountLow":money("amountLow"),"amountHigh":money("amountHigh"),"note":trim(&t["note"],2000)}),
    )
}
async fn import(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(body): Json<V>,
) -> Result<Json<V>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, user, false).await? {
        return Err(S::FORBIDDEN);
    }
    let campaign = uri.path().ends_with("campaigns");
    let mut missing = vec![];
    let mut added = 0u64;
    let mut pending = vec![];
    for f in if campaign {
        list(&body["people"], 50)?
    } else {
        list(&body["filings"], 500)?
    } {
        let bio = f["bioguideId"].as_str();
        let key = if campaign {
            None
        } else {
            f["personId"].as_i64().and_then(|n| i32::try_from(n).ok())
        };
        let trades = if campaign {
            vec![]
        } else {
            if !matches!(
                f["chamber"].as_str(),
                Some("house" | "senate" | "executive")
            ) || trim(&f["filingId"], 40).is_none()
                || !f["sourceUrl"].as_str().is_some_and(|s| {
                    s.starts_with("https://") && crate::media::import::address(s).is_ok()
                })
            {
                return Err(BAD);
            }
            list(&f["trades"], 2000)?
                .iter()
                .filter_map(trade)
                .collect::<Vec<_>>()
        };
        let row=tx.query_opt(r#"SELECT id,name FROM "Person" WHERE id=$1 OR ($1 IS NULL AND "bioguideId"=$2) FOR UPDATE"#,&[&key,&bio]).await.map_err(db_error)?;
        if row.is_none() || campaign && !f["cycles"].is_array() {
            missing.push(
                bio.map(str::to_owned)
                    .unwrap_or_else(|| f["personId"].to_string()),
            );
            continue;
        }
        let row = row.ok_or(BAD)?;
        let id: i32 = row.get(0);
        if campaign {
            campaigns(&tx, id, list(&f["cycles"], 200)?).await?;
            added += 1;
            continue;
        }
        let chamber = f["chamber"].as_str().ok_or(BAD)?;
        let filing = trim(&f["filingId"], 40).ok_or(BAD)?;
        let replace = f["replace"] == true;
        let mut count = 0;
        if replace {
            let existing=tx.query(r#"SELECT jsonb_build_object('owner',owner,'asset',asset,'ticker',ticker,'assetType',"assetType",'txType',"txType",'txDate',"txDate",'notifiedDate',"notifiedDate",'amountLow',"amountLow",'amountHigh',"amountHigh",'note',note) FROM "PersonTrade" WHERE "personId"=$1 AND chamber=$2 AND "filingId"=$3"#,&[&id,&chamber,&filing]).await.map_err(db_error)?;
            count = existing.len() as u64;
            if trades.len() < existing.len()
                || trades.len() == existing.len()
                    && existing.iter().all(|r| trades.contains(&r.get::<_, V>(0)))
            {
                continue;
            }
            tx.execute(
                r#"DELETE FROM "PersonTrade" WHERE "personId"=$1 AND chamber=$2 AND "filingId"=$3"#,
                &[&id, &chamber, &filing],
            )
            .await
            .map_err(db_error)?;
        }
        let source = f["sourceUrl"].as_str().ok_or(BAD)?;
        let day = date(&f["filedDate"]);
        let n=tx.execute(r#"INSERT INTO "PersonTrade" ("personId",chamber,"filingId",owner,asset,ticker,"assetType","txType","txDate","notifiedDate","filedDate","amountLow","amountHigh","sourceUrl",note)
 SELECT $1,$2,$3,owner,asset,ticker,"assetType","txType","txDate","notifiedDate",$4,"amountLow","amountHigh",$5,note FROM jsonb_populate_recordset(NULL::"PersonTrade",$6) ON CONFLICT ON CONSTRAINT "UC_PersonTrade_line" DO NOTHING"#,&[&id,&chamber,&filing,&day,&source,&json!(trades)]).await.map_err(bad)?;
        if n < count {
            return Err(S::CONFLICT);
        }
        added += n;
        if n > 0 && !replace {
            let ids: Vec<i32> = tx
                .query(include_str!("trade_watch.sql"), &[&id, &filing])
                .await
                .map_err(db_error)?
                .iter()
                .map(|r| r.get(0))
                .collect();
            if !ids.is_empty() {
                pending.push((ids,json!({"title":row.get::<_,String>(1),"body":format!("{n} newly disclosed trades"),"url":format!("/person/{id}#trades"),"tag":format!("trade-{id}-{filing}")})))
            }
        }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    for (ids, payload) in pending {
        super::push::send(&app, &ids, &payload).await;
    }
    Ok(Json(if campaign {
        json!({"saved":added,"missing":missing})
    } else {
        json!({"added":added,"missing":missing})
    }))
}
#[test]
fn filing_lines() {
    assert!(trade(&json!({"asset":"x","txType":"sale","txDate":"2026-02-29"})).is_none());
    let line =
        trade(&json!({"asset":" Fund ","txType":"sale","txDate":"2026-02-28","amountLow":12.7}))
            .unwrap();
    assert_eq!(line["amountLow"], 13);
    assert_eq!(line["owner"], "self");
}
