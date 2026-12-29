use super::*;
use sha1::Sha1;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

type Rates = Arc<HashMap<String, f64>>;
type Cache = Mutex<HashMap<String, (Instant, Rates)>>;
static PERFORMANCE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn lift(views: f64, clicks: f64, baseline: f64) -> f64 {
    if baseline <= 0. {
        return 1.;
    }
    ((clicks + 200. * baseline) / ((views + 200.) * baseline)).clamp(0.5, 2.)
}
pub(super) async fn personalize(
    tx: &Transaction<'_>,
    ads: &mut [rank::Ad],
    slot: &str,
    viewer: i32,
) -> Result<()> {
    if ads.is_empty() {
        return Ok(());
    }
    let pref = if viewer <= 0 {
        Value::Null
    } else {
        tx.query_opt(r#"SELECT profile FROM "UserWiki" WHERE "userId"=$1 AND NOT EXISTS (SELECT FROM "AppSetting" WHERE key='personalBag' AND value->'enabled'='false'::jsonb)"#,&[&viewer]).await.map_err(db_error)?.map(|r|r.get(0)).unwrap_or_default()
    };
    let cached = PERFORMANCE
        .lock()
        .unwrap()
        .get(slot)
        .filter(|r| r.0.elapsed() < Duration::from_secs(1800))
        .map(|r| r.1.clone());
    let rates = match cached {
        Some(c) => c,
        None => {
            let rows=tx.query(r#"WITH impressions AS (
 SELECT "adKey",sum(count)::float8 AS views FROM "AdImpression" WHERE slot=$1 AND day>=(now() AT TIME ZONE 'UTC')::date-30 GROUP BY "adKey"
 ), clicks AS (
 SELECT "adKey",count(*)::float8 AS hits FROM "AdClick" c WHERE slot=$1 AND "utcCreatedDateTime">=now()-interval '30 days'
 AND NOT EXISTS(SELECT FROM "User" u WHERE u.id=c."userId" AND u.role='admin') GROUP BY "adKey")
 SELECT "adKey",coalesce(views,0),coalesce(hits,0) FROM impressions FULL JOIN clicks USING("adKey")"#,&[&slot]).await.map_err(db_error)?;
            let views = rows.iter().map(|r| r.get::<_, f64>(1)).sum::<f64>();
            let baseline = if views > 0. {
                rows.iter().map(|r| r.get::<_, f64>(2)).sum::<f64>() / views
            } else {
                0.
            };
            let rates: Rates = Arc::new(
                rows.iter()
                    .map(|r| (r.get(0), lift(r.get(1), r.get(2), baseline)))
                    .collect(),
            );
            PERFORMANCE
                .lock()
                .unwrap()
                .insert(slot.into(), (Instant::now(), rates.clone()));
            rates
        }
    };
    for ad in ads {
        ad.personalize(
            &pref,
            rates.get(field(&ad.data, "key")).copied().unwrap_or(1.),
        )
    }
    Ok(())
}
pub(super) async fn localize(tx: &Transaction<'_>, ads: &mut [Value], lang: &str) -> Result<()> {
    let keys = ads.iter().map(|a| field(a, "key")).collect::<Vec<_>>();
    if lang != "en"
        && keys
            .iter()
            .any(|k| k.starts_with("h:") || k.starts_with("p:"))
    {
        let rows=tx.query(r#"SELECT 'p:'||"pinAdId",title,"sourceHash" FROM "PinAdTranslation" WHERE locale=$1 AND 'p:'||"pinAdId"=ANY($2::text[])
 UNION ALL SELECT 'h:'||"holidayAdId",title,"sourceHash" FROM "HolidayAdTranslation" WHERE locale=$1 AND 'h:'||"holidayAdId"=ANY($2)"#,&[&lang,&keys]).await.map_err(db_error)?;
        let merchant = keys.iter().any(|k| k.starts_with("m:"));
        for row in rows {
            let key: &str = row.get(0);
            if let Some(ad) = ads.iter_mut().find(|a| a["key"] == key)
                && hex::encode(Sha1::digest(field(ad, "title"))) == row.get::<_, &str>(2).trim()
            {
                ad["title"] = row.get::<_, &str>(1).into()
            }
        }
        if !merchant {
            return Ok(());
        }
    }
    let ids = ads
        .iter()
        .filter(|a| field(a, "key").starts_with("m:"))
        .filter_map(|a| a["pinId"].as_i64().map(|n| n as i32))
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(());
    }
    let rows=tx.query(r#"SELECT p.id,m."thumbName",m."originalUrl",t.title,t."fieldHashes"->>'title'
 FROM "Pin" p LEFT JOIN "PinTranslation" t ON t."pinId"=p.id AND t.locale=$2 AND nullif(p."productName",'') IS NULL
 LEFT JOIN LATERAL(SELECT m."thumbName",CASE WHEN m.type='1' THEN m."originalUrl" END AS "originalUrl" FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
 WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL ORDER BY m.type='1' DESC,pm.weight DESC,pm.id LIMIT 1)m ON true WHERE p.id=ANY($1::int[])"#,&[&ids,&lang]).await.map_err(db_error)?;
    for row in rows {
        for ad in ads
            .iter_mut()
            .filter(|a| field(a, "key").starts_with("m:") && a["pinId"] == row.get::<_, i32>(0))
        {
            ad["thumbName"] = json!(row.get::<_, Option<&str>>(1));
            ad["originalUrl"] = json!(row.get::<_, Option<&str>>(2));
            if lang != "en"
                && let (Some(title), Some(hash)) =
                    (row.get::<_, Option<&str>>(3), row.get::<_, Option<&str>>(4))
                && !title.trim().is_empty()
                && hex::encode(Sha1::digest(field(ad, "title"))) == hash
            {
                ad["title"] = title.into()
            }
        }
    }
    Ok(())
}
#[test]
fn ctr_limits() {
    assert_eq!(lift(100., 10., 0.), 1.);
    assert_eq!(lift(0., 0., 0.05), 1.);
    assert_eq!(lift(10000., 0., 0.05), 0.5);
    assert_eq!(lift(10000., 5000., 0.05), 2.);
}
