use super::*;
use axum::{body::Bytes, extract::ConnectInfo, routing::post};
use regex::Regex;
use std::{
    net::{IpAddr, SocketAddr},
    sync::LazyLock,
    time::{Duration, Instant},
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/place", get(place))
        .route("/api/pins/{id}/shop", get(shop))
        .route("/api/pins/{id}/shop-click", post(click))
}
fn value(v: &V, k: &str) -> Option<String> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
}
fn score(name: &str, rating: &V, count: &V, url: &V) -> V {
    if !rating.is_number() {
        return V::Null;
    }
    json!({"source":name,"rating":rating,"ratingMax":5,"count":count,"url":url})
}
fn open_now(raw: &str) -> Option<bool> {
    let raw = raw.trim().to_lowercase();
    if raw.contains("permanently closed") || raw.contains("temporarily closed") {
        return Some(false);
    }
    match raw.split(|c: char| !c.is_alphanumeric()).next()? {
        "open" | "closes" => Some(true),
        "opens" | "closed" => Some(false),
        _ => None,
    }
}
fn business(v: &V, g: &V, y: &V) -> Option<V> {
    let mut scores = vec![];
    let mut google = score(
        "Google",
        &g["rating"],
        &g["userRatingCount"],
        &g["googleMapsUri"],
    );
    if google.is_null() {
        google = score(
            "Google",
            &v["googleRating"],
            &v["googleRatingCount"],
            &json!(
                value(v, "googlePlaceId")
                    .map(|id| format!("https://www.google.com/maps/place/?q=place_id:{id}"))
            ),
        )
    }
    let yelp = score("Yelp", &y["rating"], &y["review_count"], &y["url"]);
    for s in [google, yelp] {
        if !s.is_null() {
            scores.push(s)
        }
    }
    let hours = &g["currentOpeningHours"];
    let open = if v["fresh"] == true && v["googleRating"].is_number() {
        v["googleHours"].as_str().and_then(open_now)
    } else {
        None
    };
    let hours = if hours.is_object() {
        json!({"openNow":hours["openNow"],"closing":null,"week":hours["weekdayDescriptions"].as_array().cloned().unwrap_or_default()})
    } else if let Some(open) = open.or_else(|| y["hours"][0]["is_open_now"].as_bool()) {
        json!({"openNow":open,"closing":null,"week":[]})
    } else {
        V::Null
    };
    let reservation = if let Some(link) = value(v, "reservationUrl") {
        json!({"url":link,"provider":value(v,"reservationProvider")})
    } else if y["transactions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|t| t == "restaurant_reservation"))
        && y["url"].is_string()
    {
        json!({"url":y["url"],"provider":"Yelp"})
    } else {
        V::Null
    };
    if scores.is_empty() && reservation.is_null() && hours.is_null() {
        return None;
    }
    Some(
        json!({"scores":scores,"sources":scores.iter().map(|v|&v["source"]).collect::<Vec<_>>(),"hours":hours,"busy":null,"reservation":reservation}),
    )
}
fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|s| !s.is_empty())
}
async fn live(v: &V, google: bool) -> V {
    let (field, key, root) = if google {
        (
            "googlePlaceId",
            "GOOGLE_PLACES_API_KEY",
            "https://places.googleapis.com/v1/places/",
        )
    } else {
        (
            "yelpBusinessId",
            "YELP_API_KEY",
            "https://api.yelp.com/v3/businesses/",
        )
    };
    let (Some(id), Some(_)) = (value(v, field), env(key)) else {
        return V::Null;
    };
    let mut url = url::Url::parse(root).expect("static provider URL");
    url.path_segments_mut().unwrap().pop_if_empty().push(&id);
    external::json(url.as_str(), 3600).await.unwrap_or_default()
}
async fn place(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let row=rows(&app,r#"SELECT l."googlePlaceId",l."yelpBusinessId",l."reservationUrl",l."reservationProvider",l."googleRating"::float8,l."googleRatingCount",l."googleHours",l."checkedAt">now()-interval '1 hour' AS fresh
 FROM "Pin" p LEFT JOIN "PinPlace" l ON l."pinId"=p.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id]).await?.pop().ok_or(MISSING)?;
    if ["googlePlaceId", "yelpBusinessId", "reservationUrl"]
        .iter()
        .all(|k| value(&row, k).is_none())
    {
        return Ok(S::NO_CONTENT.into_response());
    }
    let (g, y) = tokio::join!(live(&row, true), live(&row, false));
    Ok(match business(&row, &g, &y) {
        Some(data) => ([("cache-control", "private, max-age=300")], Json(data)).into_response(),
        None => S::NO_CONTENT.into_response(),
    })
}
fn words(raw: &str) -> Vec<String> {
    static FRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\s*/\s*(\d+)").unwrap());
    let s = raw
        .replace(['™', '®', '©', '℠'], " ")
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    FRACTION
        .replace_all(&s, "${1}fraction$2")
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .map(|s| s.trim_matches('.'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn exact(product: &str, title: &str) -> bool {
    static EXCLUSIONS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(for|fits|compatible|replacement|case|cover|band|strap|charger|cable|protector|skin|sticker|decal|stand|mount|holder|adapter|box only|empty box|no box|parts|broken|repair|lot|bundle|toys?|diecast|die cast|miniatures?|replica|figures?|figurines?|rc|remote control|kids|children|hot wheels|matchbox|lego|plush)\b|\b1(?: |fraction)(12|18|24|32|36|43|64)\b").unwrap()
    });
    let product = words(product);
    let title = words(title);
    let wanted = product
        .iter()
        .filter(|s| {
            !matches!(
                s.as_str(),
                "a" | "an" | "and" | "the" | "of" | "x" | "with" | "edition"
            )
        })
        .collect::<Vec<_>>();
    if wanted.is_empty() || !wanted.into_iter().all(|s| title.contains(s)) {
        return false;
    }
    let full = format!(" {} ", product.join(" "));
    EXCLUSIONS
        .find_iter(&title.join(" "))
        .all(|m| full.contains(&format!(" {} ", m.as_str())))
}
fn best(product: &str, body: &V) -> Option<V> {
    let mut exacts = vec![];
    for v in body["itemSummaries"].as_array()? {
        let Some(title) = v["title"].as_str().filter(|s| exact(product, s)) else {
            continue;
        };
        let Some(price) = v["price"]["value"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or_else(|| v["price"]["value"].as_f64())
            .filter(|n| *n > 0. && n.is_finite())
        else {
            continue;
        };
        let Some(link) = value(v, "itemAffiliateWebUrl")
            .or_else(|| value(v, "itemWebUrl"))
            .filter(|s| s.starts_with("https://"))
        else {
            continue;
        };
        exacts.push((price,json!({"store":"eBay","price":price,"currency":v["price"]["currency"].as_str().unwrap_or("USD"),"url":link,"title":title})))
    }
    exacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let floor = exacts.get(exacts.len() / 2)?.0 / 2.;
    exacts.into_iter().find(|i| i.0 >= floor).map(|i| i.1)
}
static TOKEN: tokio::sync::Mutex<Option<(Instant, String)>> = tokio::sync::Mutex::const_new(None);
pub(super) async fn token() -> Option<String> {
    let mut current = TOKEN.lock().await;
    if let Some((time, token)) = &*current
        && *time > Instant::now()
    {
        return Some(token.clone());
    }
    if cfg!(test) || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let result = external::CLIENT
        .post("https://api.ebay.com/identity/v1/oauth2/token")
        .basic_auth(env("EBAY_CLIENT_ID")?, Some(env("EBAY_CLIENT_SECRET")?))
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body("grant_type=client_credentials&scope=https%3A%2F%2Fapi.ebay.com%2Foauth%2Fapi_scope")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    if result.content_length().is_some_and(|n| n > 30000) {
        return None;
    }
    let v = result.json::<V>().await.ok()?;
    let token = value(&v, "access_token")?;
    *current = Some((
        Instant::now()
            + Duration::from_secs(
                v["expires_in"]
                    .as_u64()
                    .unwrap_or(7200)
                    .min(86400)
                    .saturating_sub(60),
            ),
        token.clone(),
    ));
    Some(token)
}
pub(super) async fn expire() {
    *TOKEN.lock().await = None
}
async fn shop(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    if env("EBAY_CLIENT_ID").is_none() || env("EBAY_CLIENT_SECRET").is_none() {
        return Ok(S::NO_CONTENT.into_response());
    }
    let row=rows(&app,r#"SELECT "productName",EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name='AI Models') AS ai,
 EXISTS(SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name='Automotive' AND t.kind='category') AS vehicle,
 EXISTS(SELECT 1 FROM "Merchant" m WHERE m."pinId"=p.id AND m.url ~* '^https?://([^/]+\.)?ebay\.com/') AS listed FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&id]).await?.pop().ok_or(MISSING)?;
    static KIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(tamiya|mini 4wd|1/\d{1,2}|1:\d{1,2}|diecast|die-cast|hot wheels|matchbox|lego|rc|kit|toy)\b").unwrap()
    });
    let Some(product) = value(&row, "productName").filter(|s| {
        row["ai"] != true && row["listed"] != true && (row["vehicle"] != true || KIT.is_match(s))
    }) else {
        return Ok(S::NO_CONTENT.into_response());
    };
    let url=url::Url::parse_with_params("https://api.ebay.com/buy/browse/v1/item_summary/search",&[("q",product.trim()),("limit","50"),("filter","buyingOptions:{FIXED_PRICE},conditionIds:{1000|1500},priceCurrency:USD,deliveryCountry:US")]).map_err(db_error)?;
    let data = external::json(url.as_str(), 3600).await.unwrap_or_default();
    Ok(match best(product.trim(), &data) {
        Some(item) => (
            [("cache-control", "private, max-age=300")],
            Json(json!({"matches":[item]})),
        )
            .into_response(),
        None => S::NO_CONTENT.into_response(),
    })
}
async fn click(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Result<S> {
    static BOT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)bot\b|crawler|spider|slurp|headlesschrome").unwrap());
    if h.get(header::USER_AGENT)
        .and_then(|s| s.to_str().ok())
        .is_some_and(|ua| BOT.is_match(ua))
    {
        return Ok(S::NO_CONTENT);
    }
    if !auth::same_origin(&app, &h) {
        return Err(S::FORBIDDEN);
    }
    let input = alerts::read(&h, &body)?;
    let store = value(&input, "store")
        .filter(|s| !s.contains('\0'))
        .ok_or(BAD)?
        .trim()
        .chars()
        .take(80)
        .collect::<String>();
    let url = value(&input, "url")
        .filter(|s| {
            !s.contains('\0')
                && s.encode_utf16().count() <= 2000
                && url::Url::parse(s)
                    .is_ok_and(|v| v.has_host() && matches!(v.scheme(), "https" | "http"))
        })
        .ok_or(BAD)?;
    let search = input["search"] == true;
    let price = input["price"].as_f64().filter(|p| *p > 0. && *p < 1e10);
    let currency = price.map(|_| {
        input["currency"]
            .as_str()
            .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
            .unwrap_or("USD")
    });
    let trusted = std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse::<IpAddr>().ok())
        .collect::<Vec<_>>();
    let ip = client_ip(peer.ip(), &h, &trusted);
    let viewer = auth::viewer(&app, &h).await?;
    let user = (viewer > 0).then_some(viewer);
    let db = app.pool.get().await.map_err(db_error)?;
    db.execute(r#"INSERT INTO "ShopClick" ("pinId",store,url,search,price,currency,"userId",ip)
 SELECT p.id,$2::varchar,$3::text,$4::boolean,$5::float8::numeric,$6::varchar,$7::int,$8::inet FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL
 AND NOT EXISTS(SELECT 1 FROM "User" u WHERE u.id=$7 AND u.role='admin')
 AND NOT EXISTS(SELECT 1 FROM "ShopClick" c WHERE c."pinId"=$1 AND c.store=$2 AND (c."userId"=$7 OR ($7 IS NULL AND c."userId" IS NULL AND c.ip=$8)) AND c."utcCreatedDateTime">now()-interval '30 seconds')"#,&[&id,&store,&url,&search,&price,&currency,&user,&ip]).await.map_err(db_error)?;
    Ok(S::NO_CONTENT)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listings_skip_parts_and_outliers() {
        assert!(!exact("Pixel Watch 5", "Case for Pixel Watch 5"));
        assert!(!exact("Valve 4", "Valve 1/4 inch"));
        let v=best("Product",&json!({"itemSummaries":([1,14,20].map(|price|json!({"title":"Product","itemWebUrl":"https://example.invalid","price":{"value":price}})))})).unwrap();
        assert_eq!(v["price"], 14.);
    }
    #[test]
    fn stale_open_status_ignored() {
        let mut row = json!({"googleRating":4.6,"googleHours":"Open until 10 PM","fresh":false});
        assert!(business(&row, &V::Null, &V::Null).unwrap()["hours"].is_null());
        row["fresh"] = true.into();
        assert_eq!(
            business(&row, &V::Null, &V::Null).unwrap()["hours"]["openNow"],
            true
        );
    }
}
