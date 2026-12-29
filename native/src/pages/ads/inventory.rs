use super::*;
use axum::extract::ConnectInfo;
use std::net::{IpAddr, SocketAddr};

fn capacity(slot: &str) -> Result<i64> {
    match slot {
        "timeline-row" => Ok(7),
        "timeline-side" | "drawer" => Ok(5),
        "pin-strip" => Ok(2),
        "pin-side" => Ok(10),
        "map-strip" => Ok(6),
        "card-grid" => Ok(8),
        _ => Err(BAD),
    }
}
fn visitor(peer: SocketAddr, h: &HeaderMap) -> IpAddr {
    let trusted = std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect::<Vec<_>>();
    crate::extra::client_ip(peer.ip(), h, &trusted)
}
fn bot(h: &HeaderMap) -> bool {
    let ua = h
        .get(header::USER_AGENT)
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "bot",
        "crawler",
        "spider",
        "slurp",
        "headlesschrome",
        "preview",
    ]
    .iter()
    .any(|v| ua.contains(v))
}
fn valid_key(key: &str) -> bool {
    key.split_once(':').is_some_and(|(kind, num)| {
        matches!(kind, "u" | "ad" | "m" | "p" | "h" | "s")
            && !num.is_empty()
            && num.bytes().all(|c| c.is_ascii_digit())
    })
}
fn empty() -> Json<Value> {
    Json(json!({"store":"US","ads":[]}))
}
const VIEWER: &str = r#"SELECT coalesce(u.role='admin',false),extract(year FROM age(u.birthday))::int,
 EXISTS(SELECT FROM "AdFreeSubscription" WHERE "userId"=u.id AND (status IN ('active','past_due','trialing') OR (status='canceled' AND "currentPeriodEnd">now())))
 OR EXISTS(SELECT FROM "PrepaidPlan" WHERE "userId"=u.id AND plan IN ('adfree','bundle') AND "utcStartDateTime"<=now() AND "utcEndDateTime">now())
 OR EXISTS(SELECT FROM "HeavyUserPlan" WHERE "userId"=u.id AND ((plan='subscription' AND status IN ('active','past_due','trialing')) OR "currentPeriodEnd">now()))
 FROM "User" u WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL"#;
const LIVE: &str = r#"SELECT a.id,a.title::text,a.body::text,a.url::text,a."imageName"::text,a."autoTranslate",a.translations
 FROM "SponsoredAd" a WHERE a.status='active' AND NOT a."needsRefund" AND a."impressionsServed"<a."impressionsBought"
 AND NOT ('u:'||a.id=ANY($1::text[])) AND (a."dailyLimit" IS NULL OR a."dailyLimit">coalesce((SELECT sum(i.count) FROM "AdImpression" i WHERE i."adKey"='u:'||a.id AND i.day=(now() AT TIME ZONE 'UTC')::date),0))
 ORDER BY EXISTS(SELECT FROM "AdUniqueViewer" v WHERE v."adKey"='u:'||a.id AND v."viewerKey"=$2),random() LIMIT $3 FOR UPDATE OF a SKIP LOCKED"#;
const OTHER: &str = r#"WITH candidates AS (
 SELECT 'ad:'||a.id AS key,a.kind::text,a.program::text,a.url::text,a.program::text AS title,NULL::int AS "pinId",NULL::float8 AS price,NULL::text AS "imageUrl",NULL::text AS brand,NULL::float8 AS rating,NULL::text AS urgency,a.categories[1]::text AS category,a.weight::float8 AS weight
 FROM "Ad" a WHERE active AND weight>0 AND store='US' AND coalesce($1::int,13)>=a."minAge"
 UNION ALL SELECT 'p:'||a.id,'product',NULL,a.url,a.title,a."pinId",a.price,a.image,a.brand,a.rating,a.urgency,NULL,CASE WHEN a."pinId"=ANY($2::int[]) THEN 18 ELSE 1.5 END
 FROM "PinAd" a JOIN "Pin" p ON p.id=a."pinId" WHERE p."utcDeletedDateTime" IS NULL AND a.status='ok' AND a.image IS NOT NULL
 UNION ALL SELECT 'm:'||m.id,'product',NULL,m.url,coalesce(nullif(p."productName",''),p.title),m."pinId",m.price,NULL,m.brand,m.rating,NULL,NULL,CASE WHEN m."pinId"=ANY($2::int[]) THEN 4 ELSE 1 END
 FROM "Merchant" m JOIN "Pin" p ON p.id=m."pinId" WHERE p."utcDeletedDateTime" IS NULL AND m.url~*'^https?://(www\.|smile\.)?amazon\.com/' AND m.url!~*'/gp/video/')
 SELECT to_jsonb(c)-'weight' FROM candidates c WHERE NOT(key=ANY($3::text[])) AND ($4::text IS NULL OR key=$4) ORDER BY random()^(1.0/weight) DESC LIMIT $5"#;
async fn other(
    tx: &Transaction<'_>,
    age: Option<i32>,
    pins: &[i32],
    avoid: &[&str],
    only: Option<&str>,
    n: i64,
) -> Result<Vec<Value>> {
    let mut ads = vec![];
    let tags = tx
        .query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='amazonTags'"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get::<_, Value>(0))
        .unwrap_or_default();
    for row in tx
        .query(OTHER, &[&age, &pins, &avoid, &only, &n])
        .await
        .map_err(db_error)?
    {
        let mut ad: Value = row.get(0);
        let Ok(mut url) = Url::parse(field(&ad, "url")) else {
            continue;
        };
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            continue;
        }
        if matches!(
            url.domain(),
            Some("www.amazon.com" | "amazon.com" | "smile.amazon.com")
        ) && !field(&tags, "US").is_empty()
        {
            let keep = url
                .query_pairs()
                .filter(|(k, _)| k != "tag")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect::<Vec<_>>();
            url.query_pairs_mut()
                .clear()
                .extend_pairs(keep)
                .append_pair("tag", field(&tags, "US"));
            ad["url"] = url.to_string().into();
        }
        ad["currency"] = if ad["price"].is_null() {
            Value::Null
        } else {
            "USD".into()
        };
        ad["store"] = "US".into();
        for key in ["thumbName", "originalUrl", "body", "holiday"] {
            ad[key] = Value::Null
        }
        ads.push(ad);
    }
    Ok(ads)
}
pub(super) async fn serve(
    State(app): State<App>,
    h: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(q): Query<Params>,
) -> Result<Json<Value>> {
    let slot = q.get("slot").ok_or(BAD)?;
    let max = capacity(slot)?;
    if bot(&h) || !auth::same_origin(&app, &h) {
        return Ok(empty());
    }
    let n = q
        .get("n")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|n| *n != 0)
        .unwrap_or(max)
        .clamp(1, max);
    let avoid = q
        .get("not")
        .into_iter()
        .flat_map(|s| s.split(','))
        .filter(|s| valid_key(s))
        .take(100)
        .collect::<Vec<_>>();
    let lang = q
        .get("lang")
        .map(String::as_str)
        .filter(|s| locale::LANGUAGES.iter().any(|(v, _)| v == s))
        .unwrap_or("en");
    let viewer = auth::viewer(&app, &h).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let (admin, age, key) = if viewer > 0 {
        let r = tx
            .query_opt(VIEWER, &[&viewer])
            .await
            .map_err(db_error)?
            .ok_or(DENIED)?;
        let age: Option<i32> = r.get(1);
        if r.get::<_, bool>(2) || age.is_some_and(|a| a < 13) {
            return Ok(empty());
        }
        (r.get::<_, bool>(0), age, Some(format!("u{viewer}")))
    } else {
        let ip = visitor(peer, &h);
        (
            false,
            None,
            app.secret.as_deref().map(|s| {
                format!(
                    "i{}",
                    &hex::encode(Sha256::digest(format!("{s}:ad:{ip}")))[..24]
                )
            }),
        )
    };
    if q.contains_key("placement") {
        let settings = tx
            .query_opt(
                r#"SELECT value FROM "AppSetting" WHERE key='adPlacements'"#,
                &[],
            )
            .await
            .map_err(db_error)?
            .map(|r| r.get::<_, Value>(0))
            .unwrap_or_default();
        if !settings[slot.as_str()]
            .as_bool()
            .unwrap_or(slot != "timeline-row")
        {
            return Ok(empty());
        }
    }
    tx.execute(r#"UPDATE "SponsoredAd" SET "impressionsServed"=0,"currentPeriodEnd"="currentPeriodEnd"+interval '1 month'*greatest(1,ceil(extract(epoch FROM now()-"currentPeriodEnd")/2629800)::int),status=CASE WHEN status='completed' THEN 'active' ELSE status END,"utcUpdatedDateTime"=now() WHERE plan='monthly' AND "stripeSubscriptionId" IS NULL AND NOT "cancelAtPeriodEnd" AND "currentPeriodEnd"<=now() AND status IN ('active','paused','completed')"#,&[]).await.map_err(db_error)?;
    let mut ads = vec![];
    for row in tx
        .query(LIVE, &[&avoid, &key, &n])
        .await
        .map_err(db_error)?
    {
        let id: i32 = row.get(0);
        let dest: &str = row.get(3);
        if !link(dest) {
            continue;
        }
        let image = image_url(&json!({"thumbName":row.get::<_,Option<&str>>(4)}));
        let mut ad = json!({"key":format!("u:{id}"),"kind":"sponsored","program":"sponsored","url":dest,"title":row.get::<_,&str>(1),"body":row.get::<_,&str>(2),"imageUrl":image,"store":"US","currency":null,"price":null,"brand":null,"rating":null,"urgency":null,"pinId":null,"category":null,"thumbName":null,"originalUrl":null,"holiday":null});
        if row.get::<_, bool>(5)
            && let Some(t) = translate::translation(&row.get::<_, Value>(6)[lang], &ad)
        {
            ad["title"] = t["title"].clone();
            ad["body"] = t["body"].clone();
        }
        if !admin {
            tx.execute(r#"UPDATE "SponsoredAd" SET "impressionsServed"="impressionsServed"+1,status=CASE WHEN "impressionsServed"+1>="impressionsBought" THEN 'completed' ELSE status END WHERE id=$1"#,&[&id]).await.map_err(db_error)?;
            if let Some(k) = &key {
                tx.execute(r#"INSERT INTO "AdUniqueViewer"(day,"adKey","viewerKey") VALUES ((now() AT TIME ZONE 'UTC')::date,$1,$2) ON CONFLICT DO NOTHING"#,&[&field(&ad,"key"),k]).await.map_err(db_error)?;
            }
        }
        ads.push(ad);
    }
    if ads.len() < n as usize {
        let pins = q
            .get(if slot == "map-strip" { "pins" } else { "pin" })
            .into_iter()
            .flat_map(|s| s.split(','))
            .filter_map(|s| s.parse::<i32>().ok())
            .filter(|n| *n > 0)
            .take(40)
            .collect::<Vec<_>>();
        ads.extend(other(&tx, age, &pins, &avoid, None, n - ads.len() as i64).await?);
    }
    if !admin {
        for ad in &ads {
            tx.execute(r#"INSERT INTO "AdImpression"(day,"adKey",kind,slot,store,tag,"signedIn",count) VALUES((now() AT TIME ZONE 'UTC')::date,$1,$2,$3,'US','',$4,1) ON CONFLICT(day,"adKey",slot,store,"signedIn",tag) DO UPDATE SET count="AdImpression".count+1"#,&[&field(ad,"key"),&field(ad,"kind"),slot,&(viewer>0)]).await.map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"store":"US","ads":ads})))
}
pub(super) async fn click(
    State(app): State<App>,
    h: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(v): Json<Value>,
) -> Result<StatusCode> {
    let done = StatusCode::NO_CONTENT;
    if bot(&h) {
        return Ok(done);
    }
    if !auth::same_origin(&app, &h) {
        return Err(DENIED);
    }
    let slot = field(&v, "slot");
    capacity(slot)?;
    let key = field(&v, "key");
    if !valid_key(key) {
        return Err(BAD);
    }
    let user = auth::viewer(&app, &h).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let age = if user > 0 {
        let row = tx
            .query_opt(VIEWER, &[&user])
            .await
            .map_err(db_error)?
            .ok_or(DENIED)?;
        let age: Option<i32> = row.get(1);
        if row.get::<_, bool>(0) || row.get::<_, bool>(2) || age.is_some_and(|a| a < 13) {
            return Ok(done);
        }
        age
    } else {
        None
    };
    let ad = if let Some(id) = key.strip_prefix("u:") {
        let id = id.parse::<i32>().map_err(|_| BAD)?;
        tx.query_opt(r#"SELECT url::text FROM "SponsoredAd" WHERE id=$1 AND status IN ('active','completed')"#,&[&id]).await.map_err(db_error)?.map(|r|json!({"kind":"sponsored","program":"sponsored","url":r.get::<_,&str>(0)}))
    } else {
        other(&tx, age, &[], &[], Some(key), 1).await?.pop()
    };
    let Some(ad) = ad else { return Ok(done) };
    let pin = number(&v["pinId"]).ok().filter(|n| *n > 0);
    let from = number(&ad["pinId"]).ok();
    let ip = visitor(peer, &h);
    let page = v["page"]
        .as_str()
        .filter(|s| s.starts_with('/'))
        .map(|s| s.chars().take(500).collect::<String>());
    let uid = (user > 0).then_some(user);
    tx.query_one(
        "SELECT pg_advisory_xact_lock(4921,hashtext($1))",
        &[&format!(
            "{key}:{}",
            uid.map(|id| id.to_string())
                .unwrap_or_else(|| ip.to_string())
        )],
    )
    .await
    .map_err(db_error)?;
    tx.execute(r#"INSERT INTO "AdClick"("adKey",kind,program,"adPinId",slot,"pinId",store,url,"userId",ip,page,tag)
 SELECT $1::varchar,$2::varchar,$3::varchar,$4::int,$5::varchar,(SELECT id FROM "Pin" WHERE id=$6),'US',$7,$8::integer,$9::inet,$10,''
 WHERE NOT EXISTS(SELECT FROM "AdClick" WHERE "adKey"=$1 AND ("userId"=$8 OR ($8 IS NULL AND "userId" IS NULL AND ip=$9)) AND "utcCreatedDateTime">now()-interval '30 seconds')"#,&[&key,&field(&ad,"kind"),&ad["program"].as_str(),&from,&slot,&pin,&field(&ad,"url"),&uid,&ip,&page]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(done)
}
