use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt, stream};
use web_push_native::{
    Auth, WebPushBuilder, jwt_simple::algorithms::ES256KeyPair, p256::PublicKey,
};
pub(super) fn enabled() -> bool {
    std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
        && ["VAPID_PRIVATE_KEY", "VAPID_PUBLIC_KEY", "VAPID_SUBJECT"]
            .iter()
            .all(|s| std::env::var(s).is_ok_and(|v| !v.trim().is_empty()))
}
fn destination(s: &str) -> bool {
    let Ok(url) = crate::media::import::address(s) else {
        return false;
    };
    url.scheme() == "https"
        && url.domain().is_some_and(|d| {
            matches!(
                d,
                "fcm.googleapis.com"
                    | "push.services.mozilla.com"
                    | "web.push.apple.com"
                    | "updates.push.services.mozilla.com"
                    | "wns.windows.com"
            ) || d.ends_with(".notify.windows.com")
                || d.ends_with(".push.apple.com")
        })
}
fn build(endpoint: &str, key: &str, auth: &str, body: &V) -> Option<reqwest::Request> {
    if !destination(endpoint) {
        return None;
    }
    let vapid = URL_SAFE_NO_PAD
        .decode(std::env::var("VAPID_PRIVATE_KEY").ok()?)
        .ok()?;
    let pair = ES256KeyPair::from_bytes(&vapid).ok()?;
    let subject = std::env::var("VAPID_SUBJECT").ok()?;
    let client = PublicKey::from_sec1_bytes(&URL_SAFE_NO_PAD.decode(key).ok()?).ok()?;
    let secret = URL_SAFE_NO_PAD.decode(auth).ok()?;
    if secret.len() != 16 {
        return None;
    }
    let message = WebPushBuilder::new(
        endpoint.parse().ok()?,
        client,
        Auth::from(<[u8; 16]>::try_from(secret).ok()?),
    )
    .with_vapid(&pair, &subject)
    .build(body.to_string())
    .ok()?;
    reqwest::Request::try_from(message).ok()
}
pub(crate) async fn send(app: &App, ids: &[i32], body: &V) -> usize {
    if ids.is_empty() || !enabled() {
        return 0;
    }
    let Ok(db) = app.pool.get().await else {
        return 0;
    };
    let Ok(rows)=db.query(r#"SELECT endpoint,p256dh,auth,"userId" FROM "PushSubscription" WHERE "userId"=ANY($1)"#,&[&ids]).await else{return 0};
    drop(db);
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return 0;
    };
    let client = &client;
    stream::iter(rows).map(|r|async move{
 let endpoint=r.get::<_,&str>(0);
 let Some(req)=build(endpoint,r.get(1),r.get(2),body)else{return 0usize};
 let Ok(result)=client.execute(req).await else{return 0};
 if matches!(result.status(),S::GONE|S::NOT_FOUND)&&let Ok(db)=app.pool.get().await{
 let _=db.execute(r#"DELETE FROM "PushSubscription" WHERE endpoint=$1 AND "userId"=$2 AND auth=$3"#,&[&endpoint,&r.get::<_,i32>(3),&r.get::<_,&str>(2)]).await;
 }
 usize::from(result.status().is_success())
 }).buffer_unordered(6).fold(0,|n,i|async move{n+i}).await
}
#[test]
fn only_push_providers() {
    assert!(destination("https://fcm.googleapis.com/fcm/send/1"));
    assert!(!destination("https://fcm.googleapis.com.example.org/x"));
    assert!(!destination("https://127.0.0.1/"));
}

#[test]
#[ignore = "requires a VAPID key pair and subject, sends no notification"]
fn provider_check_push() {
    use p256::elliptic_curve::sec1::ToEncodedPoint;
    assert!(enabled(), "missing VAPID configuration");
    let decode = |k: &str| URL_SAFE_NO_PAD.decode(std::env::var(k).unwrap()).unwrap();
    let secret = p256::SecretKey::from_slice(&decode("VAPID_PRIVATE_KEY")).unwrap();
    assert!(secret.public_key().to_encoded_point(false).as_bytes() == decode("VAPID_PUBLIC_KEY"));
    let browser = p256::SecretKey::random(&mut rand::rngs::OsRng);
    let request = build(
        "https://fcm.googleapis.com/fcm/send/fixture",
        &URL_SAFE_NO_PAD.encode(browser.public_key().to_encoded_point(false).as_bytes()),
        &URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>()),
        &serde_json::json!({"title":"Test"}),
    )
    .unwrap();
    assert_eq!(request.method(), reqwest::Method::POST);
    assert!(request.headers().contains_key("authorization"));
    assert!(request.body().is_some());
}
