use crate::{App, db_error, social::actor};
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode as S, Uri},
    routing::post,
};
use serde_json::{Value as V, json};
use std::time::Duration;
type Result<T> = std::result::Result<T, S>;
const BAD: S = S::BAD_REQUEST;
const OFF: S = S::SERVICE_UNAVAILABLE;
const CONFLICT: S = S::CONFLICT;
const MISSING: S = S::NOT_FOUND;
mod events;
pub fn routes() -> Router<App> {
    let mut r = Router::new().route("/api/billing/webhook", post(events::receive));
    for prefix in [
        "billing",
        "billing/heavy",
        "premium",
        "bundle",
        "advertise/ads/{id}",
    ] {
        r = r.route(&format!("/api/{prefix}/checkout"), post(session));
        if prefix != "bundle" {
            r = r.route(&format!("/api/{prefix}/portal"), post(session))
        }
    }
    r
}
fn env(name: &str) -> Result<String> {
    std::env::var(name)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or(OFF)
}
fn encode(key: &str, v: &V, out: &mut Vec<(String, String)>) {
    match v {
        V::Object(o) => {
            for (k, v) in o {
                encode(
                    &if key.is_empty() {
                        k.clone()
                    } else {
                        format!("{key}[{k}]")
                    },
                    v,
                    out,
                )
            }
        }
        V::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                encode(&format!("{key}[{i}]"), v, out)
            }
        }
        V::Null => {}
        V::String(s) => out.push((key.into(), s.clone())),
        _ => out.push((key.into(), v.to_string())),
    }
}
async fn stripe(path: &str, input: Option<V>) -> Result<V> {
    if env("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(OFF);
    }
    let key = env("STRIPE_SECRET_KEY")?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| OFF)?;
    let url = format!("https://api.stripe.com/v1/{path}");
    let req = if let Some(body) = input {
        let mut values = vec![];
        encode("", &body, &mut values);
        client.post(url).form(&values)
    } else {
        client.get(url)
    };
    req.bearer_auth(key)
        .send()
        .await
        .map_err(|_| OFF)?
        .error_for_status()
        .map_err(|_| S::BAD_GATEWAY)?
        .json()
        .await
        .map_err(|_| S::BAD_GATEWAY)
}
fn ad_price(ad: &V) -> Result<i64> {
    let invalid = S::UNPROCESSABLE_ENTITY;
    let u = url::Url::parse(ad["url"].as_str().ok_or(invalid)?).map_err(|_| invalid)?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.domain().is_none_or(|s| !s.contains('.'))
        || u.as_str().len() > 2000
        || ad["title"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty() || s.encode_utf16().count() > 60)
        || ad["body"]
            .as_str()
            .is_some_and(|s| s.encode_utf16().count() > 140)
    {
        return Err(invalid);
    }
    if ad["plan"] == "monthly" {
        return Ok(2000);
    }
    match ad["impressionsBought"].as_i64() {
        Some(1000) => Ok(500),
        Some(5000) => Ok(1000),
        Some(n @ 10000..=1000000) if n % 1000 == 0 => Ok(n / 1000 * 175),
        _ => Err(invalid),
    }
}
async fn session(State(app): State<App>, h: HeaderMap, uri: Uri, body: Bytes) -> Result<Json<V>> {
    let id = actor(&app, &h, true).await?;
    let path = uri.path();
    let portal = path.ends_with("/portal");
    let v: V = serde_json::from_slice(&body).unwrap_or(V::Null);
    let wechat = v["method"] == "wechat";
    let (kind, meta, home, success, mut amount) = if path.starts_with("/api/advertise/") {
        ("ad", "sponsoredAdId", "/profile/ads", "", 0i64)
    } else if path.contains("/heavy/") {
        (
            "heavy",
            "heavyUserId",
            "/heavy-use",
            "/heavy-use?paid=1",
            400,
        )
    } else if path.starts_with("/api/bundle/") {
        (
            "bundle",
            "bundleUserId",
            "/premium",
            "/premium?paid=bundle",
            2100,
        )
    } else if path.starts_with("/api/premium/") {
        (
            "premium",
            "premiumUserId",
            "/premium",
            "/premium?paid=1",
            2000,
        )
    } else {
        (
            "adfree",
            "userId",
            "/profile",
            "/profile?adfree=thanks",
            300,
        )
    };
    let db = app.db().await?;
    let user:V=db.query_one(r#"SELECT json_build_object('email',u.email,'verified',u."emailVerifiedDateTime" IS NOT NULL OR u.provider IN ('alibaba','alibabacn'),'premium',p."stripeCustomerId",'adfree',a."stripeCustomerId",'heavy',h."stripeCustomerId",'heavyActive',h.plan='subscription' AND h.status IN ('active','trialing','past_due') AND NOT h."cancelAtPeriodEnd") FROM "User" u LEFT JOIN "AdFreeSubscription" a ON a."userId"=u.id LEFT JOIN "PremiumSubscription" p ON p."userId"=u.id LEFT JOIN "HeavyUserPlan" h ON h."userId"=u.id WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.get(0);
    let mut customer = user[kind].clone();
    let mut subscription = !wechat;
    let mut target = id;
    let mut ad_version = V::Null;
    let mut success = success.to_string();
    let mut metadata = json!({meta:id.to_string()});
    if kind == "ad" {
        target = path
            .split('/')
            .nth(4)
            .and_then(|s| s.parse().ok())
            .ok_or(BAD)?;
        let ad: V = db
            .query_opt(
                r#"SELECT to_jsonb(a) FROM "SponsoredAd" a WHERE id=$1 AND "userId"=$2"#,
                &[&target, &id],
            )
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?
            .get(0);
        customer = ad["stripeCustomerId"].clone();
        if !portal {
            if user["verified"] != true {
                return Err(S::FORBIDDEN);
            }
            ad_version = ad["utcUpdatedDateTime"].clone();
            if ad["status"] != "draft" || ad["needsRefund"] == true {
                return Err(CONFLICT);
            }
            amount = ad_price(&ad)?;
            subscription = ad["plan"] == "monthly" && !wechat;
            success = format!("/profile/ads?paid={target}");
            metadata[meta] = json!(target.to_string());
        }
    } else if !portal && kind == "heavy" {
        if user["heavyActive"] == true {
            return Err(CONFLICT);
        }
        match v["plan"].as_str() {
            Some("subscription") if !wechat => {}
            Some("month") => {
                amount = 500;
                subscription = false
            }
            _ => return Err(BAD),
        }
        metadata["heavyPlan"] = v["plan"].clone();
        if wechat {
            metadata["heavyMethod"] = json!("wechat")
        }
    } else if !portal {
        let access = db
            .query_one(include_str!("../sql/access.sql"), &[&id])
            .await
            .map_err(db_error)?;
        let adfree: bool = access.get(0);
        let premium: bool = access.get(1);
        if kind == "bundle" {
            customer = if user["premium"].is_null() {
                user["adfree"].clone()
            } else {
                user["premium"].clone()
            }
        }
        let already_active = (kind != "adfree" && premium) || (kind != "premium" && adfree);
        if already_active
            && (!wechat
                || db
                    .query_opt(
                        r#"SELECT 1 FROM "PrepaidPlan" WHERE "userId"=$1 AND plan IN ($2,'bundle') AND "utcEndDateTime">now() LIMIT 1"#,
                        &[&id, &kind],
                    )
                    .await
                    .map_err(db_error)?
                    .is_none())
        {
            return Err(CONFLICT);
        }
        if wechat {
            metadata = json!({"prepaidUserId":id.to_string(),"prepaidPlan":kind})
        }
    }
    drop(db);
    let origin = &app.origin;
    let response = if portal {
        if customer.is_null() {
            return Err(MISSING);
        }
        stripe(
            "billing_portal/sessions",
            Some(json!({"customer":customer,"return_url":format!("{origin}{home}")})),
        )
        .await?
    } else {
        let cny = wechat || (kind != "ad" && v["currency"] == "cny");
        let mut price = json!({"currency":if cny{"cny"}else{"usd"},"unit_amount":if cny{amount*7}else{amount},"product_data":{"name":format!("Chronopin {kind}")}});
        if subscription {
            price["recurring"] = json!({"interval":"month"})
        }
        let mut form = json!({"mode":if subscription{"subscription"}else{"payment"},"client_reference_id":target.to_string(),"line_items":[{"quantity":1,"price_data":price}],"metadata":metadata,"success_url":format!("{origin}{success}"),"cancel_url":format!("{origin}{home}")});
        form[if subscription {
            "subscription_data"
        } else {
            "payment_intent_data"
        }] = json!({"metadata":metadata});
        if !customer.is_null() {
            form["customer"] = customer
        } else {
            form["customer_email"] = user["email"].clone()
        }
        if wechat {
            form["payment_method_types"] = json!(["wechat_pay"]);
            form["payment_method_options"] = json!({"wechat_pay":{"client":"web"}})
        }
        stripe("checkout/sessions", Some(form)).await?
    };
    if kind == "ad" && !portal {
        let session = response["id"].as_str().ok_or(OFF)?;
        let count=app.db().await?.execute(r#"UPDATE "SponsoredAd" SET "stripeSessionId"=$1 WHERE id=$2 AND "userId"=$3 AND status='draft' AND "needsRefund" IS NOT TRUE AND to_jsonb("utcUpdatedDateTime")=$4"#,&[&session,&target,&id,&ad_version]).await.map_err(db_error)?;
        if count != 1 {
            return Err(CONFLICT);
        }
    }
    Ok(Json(json!({"url":response["url"].as_str().ok_or(OFF)?})))
}
#[test]
fn prices_and_fields() {
    let ad =
        json!({"title":"A","url":"https://example.org","impressionsBought":20000,"priceCents":1});
    assert_eq!(ad_price(&ad), Ok(3500));
    let mut out = vec![];
    encode(
        "",
        &json!({"line_items":[{"price_data":{"unit_amount":300}}]}),
        &mut out,
    );
    assert_eq!(
        out[0],
        (
            "line_items[0][price_data][unit_amount]".to_owned(),
            "300".to_owned()
        )
    );
}

#[tokio::test]
#[ignore = "Stripe sandbox read, requires STRIPE_SECRET_KEY in test mode"]
async fn provider_check_stripe() {
    let key = env("STRIPE_SECRET_KEY").expect("missing Stripe test credential");
    assert!(
        key.starts_with("sk_test_") || key.starts_with("rk_test_"),
        "test key required"
    );
    let result = stripe("balance", None)
        .await
        .expect("Stripe test-mode balance read failed");
    assert!(result["object"] == "balance" && result["livemode"] == false);
}
