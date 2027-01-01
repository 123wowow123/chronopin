use super::*;
use axum::extract::ConnectInfo;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;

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
use super::super::metrics::bot;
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
#[path = "identity.rs"]
mod ad_identity;
#[path = "context.rs"]
mod context;
#[path = "display.rs"]
mod display;
#[path = "preview.rs"]
mod preview;
#[path = "rank.rs"]
mod rank;
#[path = "season.rs"]
mod season;
mod tracking;
pub(in crate::pages) use tracking::tracking;
const US_TAG: &str = "chronopin04-20";
const EBAY: &str = "5338380156";
const AWIN: &str = "3115479";
const STORES: [(&str, &str); 22] = [
    ("US", "amazon.com"),
    ("CA", "amazon.ca"),
    ("MX", "amazon.com.mx"),
    ("BR", "amazon.com.br"),
    ("GB", "amazon.co.uk"),
    ("IE", "amazon.ie"),
    ("DE", "amazon.de"),
    ("FR", "amazon.fr"),
    ("IT", "amazon.it"),
    ("ES", "amazon.es"),
    ("NL", "amazon.nl"),
    ("BE", "amazon.com.be"),
    ("SE", "amazon.se"),
    ("PL", "amazon.pl"),
    ("TR", "amazon.com.tr"),
    ("AE", "amazon.ae"),
    ("SA", "amazon.sa"),
    ("EG", "amazon.eg"),
    ("IN", "amazon.in"),
    ("JP", "amazon.co.jp"),
    ("SG", "amazon.sg"),
    ("AU", "amazon.com.au"),
];
fn market(country: Option<&str>, lang: &str) -> &'static str {
    let code = country.map(str::to_ascii_uppercase);
    match code.as_deref() {
        Some("AT" | "CH" | "LU" | "LI") => "DE",
        Some("NZ") => "AU",
        Some(code) => STORES
            .iter()
            .find(|(s, _)| *s == code)
            .map(|r| r.0)
            .unwrap_or("US"),
        None => match lang {
            "ja" => "JP",
            "de" => "DE",
            "fr" => "FR",
            "it" => "IT",
            "es" => "ES",
            "pt" => "BR",
            "hi" => "IN",
            _ => "US",
        },
    }
}
fn global(store: &str) -> bool {
    matches!(
        store,
        "CA" | "GB" | "DE" | "FR" | "IT" | "ES" | "NL" | "PL" | "SE"
    )
}
fn associate<'a>(store: &str, tags: &'a Value) -> Option<&'a str> {
    if store == "US" {
        return Some(US_TAG);
    }
    if !STORES.iter().any(|(s, _)| *s == store) {
        return None;
    }
    tags.as_object()
        .into_iter()
        .flatten()
        .filter(|(s, _)| s.eq_ignore_ascii_case(store))
        .filter_map(|(_, v)| v.as_str())
        .find(|s| {
            (3..=40).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        .or_else(|| global(store).then_some(US_TAG))
}
async fn tags(tx: &Transaction<'_>) -> Result<Value> {
    Ok(tx
        .query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='amazonTags'"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get::<_, Value>(0))
        .unwrap_or_default())
}
async fn storefront(
    tx: &Transaction<'_>,
    candidate: &'static str,
    tags: &Value,
) -> Result<&'static str> {
    if candidate != "US"
        && associate(candidate, tags).is_some()
        && tx
            .query_opt(
                r#"SELECT 1 FROM "Ad" WHERE active AND weight>0 AND store=$1 LIMIT 1"#,
                &[&candidate],
            )
            .await
            .map_err(db_error)?
            .is_some()
    {
        return Ok(candidate);
    }
    Ok("US")
}
fn append(url: &mut Url, values: &[(&str, &str)]) {
    let old = url
        .query_pairs()
        .filter(|(k, _)| !values.iter().any(|(name, _)| *name == k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect::<Vec<_>>();
    url.query_pairs_mut()
        .clear()
        .extend_pairs(old)
        .extend_pairs(values.iter().copied());
}
fn attribution(link: &str, source: &str, tags: &Value) -> Option<(String, String)> {
    let mut url = Url::parse(link).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.domain()?;
    let tag = match host {
        "ebay.com" | "www.ebay.com" | "m.ebay.com" => {
            append(
                &mut url,
                &[
                    ("mkcid", "1"),
                    ("mkrid", "711-53200-19255-0"),
                    ("siteid", "0"),
                    ("campid", EBAY),
                    ("toolid", "10001"),
                    ("mkevt", "1"),
                ],
            );
            EBAY
        }
        h if (h == "awin1.com" || h.ends_with(".awin1.com"))
            && url
                .query_pairs()
                .any(|(k, v)| k == "awinaffid" && v == AWIN) =>
        {
            AWIN
        }
        h if STORES.iter().any(|(_, domain)| {
            h == *domain
                || h.strip_suffix(domain)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        }) =>
        {
            let tag = associate(source, tags)?;
            append(&mut url, &[("tag", tag)]);
            tag
        }
        h => {
            let merchant = match h.strip_prefix("www.").unwrap_or(h) {
                "brkox.com" => "129093",
                "tidewe.com" => "78182",
                "worldbusinessesforsale.com" => "116725",
                _ => return Some((link.into(), String::new())),
            };
            let mut tracker = Url::parse("https://www.awin1.com/cread.php").ok()?;
            append(
                &mut tracker,
                &[
                    ("awinmid", merchant),
                    ("awinaffid", AWIN),
                    ("ued", url.as_str()),
                ],
            );
            url = tracker;
            AWIN
        }
    };
    Some((url.into(), tag.into()))
}
fn present(ad: &mut Value, store: &str, tags: &Value) -> bool {
    let source = field(ad, "store");
    let Some((url, tag)) = attribution(field(ad, "url"), source, tags) else {
        return false;
    };
    if source != store {
        ad["price"] = Value::Null;
        ad["urgency"] = Value::Null;
    }
    ad["url"] = url.into();
    ad["_tag"] = tag.into();
    ad["currency"] = if ad["price"].is_null() {
        Value::Null
    } else {
        "USD".into()
    };
    ad["store"] = store.into();
    true
}

struct SelectionContext<'a> {
    viewer: i32,
    age: Option<i32>,
    slot: &'a str,
    store: &'a str,
    lang: &'a str,
    tags: &'a Value,
}

async fn other(
    tx: &Transaction<'_>,
    selection: SelectionContext<'_>,
    pins: &[i32],
    avoid: &[&str],
    only: Option<&str>,
    n: i64,
) -> Result<Vec<Value>> {
    let SelectionContext {
        viewer,
        age,
        slot,
        store,
        lang,
        tags,
    } = selection;
    let mut ads = vec![];
    let mut context = if pins.is_empty() {
        vec![]
    } else {
        rank::contexts(tx, Some(pins)).await.map_err(db_error)?
    };
    if slot == "map-strip" {
        rank::Pin::merge(&mut context)
    }
    let products = store == "US" || global(store);
    let holidays = if products {
        season::pool(tx, slot, pins, only).await?
    } else {
        vec![]
    };
    let mut pool = if only.is_some_and(|key| key.starts_with("h:")) {
        vec![]
    } else {
        rank::inventory(tx, age, only, &[], store, products)
            .await
            .map_err(db_error)?
    };
    if only.is_none() {
        context::personalize(tx, &mut pool, slot, viewer).await?
    }
    let avoided = pool
        .iter()
        .chain(&holidays)
        .filter(|ad| avoid.contains(&field(&ad.data, "key")))
        .map(|ad| ad.product.clone())
        .collect::<std::collections::HashSet<_>>();
    let n = n as usize;
    let mut chosen = season::pick(&holidays, 1, &avoided, &[], rand::random);
    let seasonal = !chosen.is_empty();
    chosen.extend(rank::choose(
        &pool,
        &context,
        n.saturating_sub(chosen.len()),
        &chosen,
        &avoided,
        rand::random,
    ));
    if seasonal && chosen.len() < n {
        chosen.extend(season::pick(
            &holidays,
            n - chosen.len(),
            &avoided,
            &chosen,
            rand::random,
        ));
    }
    for candidate in chosen {
        let mut ad = candidate.data.clone();
        let shown = if only.is_some() {
            field(&ad, "store")
        } else {
            store
        }
        .to_owned();
        if !present(&mut ad, &shown, tags) {
            continue;
        }
        season::label(&mut ad, lang);
        for key in ["thumbName", "originalUrl", "body"] {
            ad[key] = Value::Null
        }
        ads.push(ad);
    }
    if only.is_none() {
        context::localize(tx, &mut ads, lang).await?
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
    let placement = q.contains_key("placement");
    let bottom = placement && slot == "pin-bottom";
    let max = if bottom { 1 } else { capacity(slot)? };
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
    let country = tokio::time::timeout(
        std::time::Duration::from_millis(1500),
        crate::extra::geo_code(crate::client_ip::resolve(peer.ip(), &h)),
    )
    .await
    .ok()
    .flatten()
    .or_else(|| {
        h.get("accept-language")
            .and_then(|v| v.to_str().ok())
            .and_then(crate::extra::language_country)
    });
    let viewer = auth::viewer(&app, &h).await?;
    let mut db = app.db().await?;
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
        let ip = crate::client_ip::resolve(peer.ip(), &h);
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
    if placement {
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
        if matches!(slot.as_str(), "timeline-side" | "pin-side" | "pin-bottom")
            && std::env::var("CHRONOPIN_ADSENSE_ENABLED").as_deref() == Ok("1")
            && std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
            && !h.get("sec-gpc").is_some_and(|v| v == "1")
            && !h.get("dnt").is_some_and(|v| v == "1")
            && let Some(row) = tx
                .query_opt(
                    r#"SELECT value FROM "AppSetting" WHERE key='adsenseSlots'"#,
                    &[],
                )
                .await
                .map_err(db_error)?
            && let Some(unit) = display::unit(&row.get(0), slot)
        {
            return Ok(Json(json!({"store":"US","ads":[],"unit":unit})));
        }
        if bottom {
            return Ok(empty());
        }
    }
    let tags = tags(&tx).await?;
    let store = storefront(&tx, market(country.as_deref(), lang), &tags).await?;
    let mut ads = vec![];
    if store == "US" {
        tx.execute(r#"UPDATE "SponsoredAd" SET "impressionsServed"=0,"currentPeriodEnd"="currentPeriodEnd"+interval '1 month'*greatest(1,ceil(extract(epoch FROM now()-"currentPeriodEnd")/2629800)::int),status=CASE WHEN status='completed' THEN 'active' ELSE status END,"utcUpdatedDateTime"=now() WHERE plan='monthly' AND "stripeSubscriptionId" IS NULL AND NOT "cancelAtPeriodEnd" AND "currentPeriodEnd"<=now() AND status IN ('active','paused','completed')"#,&[]).await.map_err(db_error)?;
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
            if !present(&mut ad, store, &tags) {
                continue;
            }
            if !admin {
                tx.execute(r#"UPDATE "SponsoredAd" SET "impressionsServed"="impressionsServed"+1,status=CASE WHEN "impressionsServed"+1>="impressionsBought" THEN 'completed' ELSE status END WHERE id=$1"#,&[&id]).await.map_err(db_error)?;
                if let Some(k) = &key {
                    tx.execute(r#"INSERT INTO "AdUniqueViewer"(day,"adKey","viewerKey") VALUES ((now() AT TIME ZONE 'UTC')::date,$1,$2) ON CONFLICT DO NOTHING"#,&[&field(&ad,"key"),k]).await.map_err(db_error)?;
                }
            }
            ads.push(ad);
        }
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
        ads.extend(
            other(
                &tx,
                SelectionContext {
                    viewer,
                    age,
                    slot,
                    store,
                    lang,
                    tags: &tags,
                },
                &pins,
                &avoid,
                None,
                n - ads.len() as i64,
            )
            .await?,
        );
    }
    for ad in &mut ads {
        let tag = ad
            .as_object_mut()
            .unwrap()
            .remove("_tag")
            .unwrap_or_default();
        if !admin {
            tx.execute(r#"INSERT INTO "AdImpression"(day,"adKey",kind,slot,store,tag,"signedIn",count) VALUES((now() AT TIME ZONE 'UTC')::date,$1,$2,$3,$5,$6,$4,1) ON CONFLICT(day,"adKey",slot,store,"signedIn",tag) DO UPDATE SET count="AdImpression".count+1"#,&[&field(ad,"key"),&field(ad,"kind"),slot,&(viewer>0),&store,&tag.as_str().unwrap_or("")]).await.map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    preview::enrich(&mut ads).await;
    if placement {
        let labels = display::decorate(&mut ads, lang);
        return Ok(Json(json!({"store":store,"ads":ads,"labels":labels})));
    }
    Ok(Json(json!({"store":store,"ads":ads})))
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
    let mut db = app.db().await?;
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
    let tags = tags(&tx).await?;
    let ad = if let Some(id) = key.strip_prefix("u:") {
        let id = id.parse::<i32>().map_err(|_| BAD)?;
        tx.query_opt(r#"SELECT url::text FROM "SponsoredAd" WHERE id=$1 AND status IN ('active','completed')"#,&[&id]).await.map_err(db_error)?.map(|r|json!({"kind":"sponsored","program":"sponsored","url":r.get::<_,&str>(0),"store":"US"})).and_then(|mut a|present(&mut a,"US",&tags).then_some(a))
    } else {
        other(
            &tx,
            SelectionContext {
                viewer: user,
                age,
                slot,
                store: "US",
                lang: "en",
                tags: &tags,
            },
            &[],
            &[],
            Some(key),
            1,
        )
        .await?
        .pop()
    };
    let Some(ad) = ad else { return Ok(done) };
    let source = field(&ad, "store");
    let requested = field(&v, "store");
    let cross = source == "US"
        && ((ad["kind"] == "product" && global(requested))
            || Url::parse(field(&ad, "url")).ok().is_some_and(|u| {
                matches!(u.domain(), Some("ebay.com" | "www.ebay.com" | "m.ebay.com"))
            }));
    let store = if cross
        && STORES.iter().any(|(s, _)| *s == requested)
        && associate(requested, &tags).is_some()
    {
        requested
    } else {
        source
    };
    let pin = number(&v["pinId"]).ok().filter(|n| *n > 0);
    let from = number(&ad["pinId"]).ok();
    let ip = crate::client_ip::resolve(peer.ip(), &h);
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
 SELECT $1::varchar,$2::varchar,$3::varchar,$4::int,$5::varchar,(SELECT id FROM "Pin" WHERE id=$6),$11,$7,$8::integer,$9::inet,$10,$12
 WHERE NOT EXISTS(SELECT FROM "AdClick" WHERE "adKey"=$1 AND ("userId"=$8 OR ($8 IS NULL AND "userId" IS NULL AND ip=$9)) AND "utcCreatedDateTime">now()-interval '30 seconds')"#,&[&key,&field(&ad,"kind"),&ad["program"].as_str(),&from,&slot,&pin,&field(&ad,"url"),&uid,&ip,&page,&store,&field(&ad,"_tag")]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(done)
}
#[cfg(test)]
mod regional {
    use super::*;
    #[test]
    fn country_beats_language() {
        assert_eq!(market(Some("ch"), "fr"), "DE");
        assert_eq!(market(Some("NZ"), "ja"), "AU");
        assert_eq!(market(Some("PR"), "es"), "US");
        assert_eq!(market(None, "ja"), "JP");
        assert_eq!(market(None, "en"), "US");
        let tags = json!({"gb":"local-21","JP":"../bad","US":"override-20"});
        assert_eq!(associate("US", &tags), Some(US_TAG));
        assert_eq!(associate("DE", &tags), Some(US_TAG));
        assert_eq!(associate("GB", &tags), Some("local-21"));
        assert_eq!(associate("JP", &tags), None);
    }
    #[test]
    fn tracks_only_recognized_hosts() {
        let tags = json!({"GB":"local-21"});
        let (link, tag) = attribution(
            "https://www.amazon.co.uk/prime?tag=old&keep=1#member",
            "GB",
            &tags,
        )
        .unwrap();
        assert_eq!(tag, "local-21");
        assert_eq!(
            link,
            "https://www.amazon.co.uk/prime?keep=1&tag=local-21#member"
        );
        let fake = "https://www.amazon.com.fake.invalid/p";
        assert_eq!(
            attribution(fake, "US", &tags),
            Some((fake.into(), String::new()))
        );
        let (link, tag) =
            attribution("https://www.ebay.com/sch?campid=old&q=one", "US", &tags).unwrap();
        assert_eq!(tag, EBAY);
        assert!(link.contains("campid=5338380156"));
        assert!(!link.contains("old"));
        let (link, tag) = attribution("https://tidewe.com/c?p=1", "US", &tags).unwrap();
        assert_eq!(tag, AWIN);
        assert!(
            link.starts_with(
                "https://www.awin1.com/cread.php?awinmid=78182&awinaffid=3115479&ued="
            )
        );
        assert_eq!(attribution(&link, "US", &tags).unwrap().0, link);
    }
    #[test]
    fn foreign_products_hide_us_deals() {
        let mut ad = json!({"store":"US","url":"https://amazon.com/dp/0000000001","price":123,"urgency":"left:5"});
        assert!(present(&mut ad, "GB", &json!({"GB":"local-21"})));
        assert_eq!(ad["store"], "GB");
        assert_eq!(ad["_tag"], US_TAG);
        assert!(ad["price"].is_null() && ad["currency"].is_null() && ad["urgency"].is_null());
    }
}
