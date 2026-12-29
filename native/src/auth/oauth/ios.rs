//! AuthenticationServices sends a single-use authorization code to the app.
//! Keep the private key and all Apple tokens server-side. The app receives
//! only a Chronopin bearer token, never a web session cookie.
use super::*;
use axum::{Extension, extract::DefaultBodyLimit, http::Method};

const BUNDLE: &str = "com.chronopin.app";
const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;

#[derive(Clone, Copy)]
struct Ios {
    apple: Provider,
    enabled: bool,
}

pub(super) fn routes(apple: Provider) -> Router<App> {
    let enabled = std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
        && apple.var("IOS_ID").as_deref() == Ok(BUNDLE)
        && apple.secret(BUNDLE).is_ok();
    Router::new()
        .route(
            "/api/auth/apple/ios",
            get(availability).post(authorize).delete(authorize),
        )
        .layer(DefaultBodyLimit::max(8192))
        .layer(Extension(Ios { apple, enabled }))
}

async fn availability(State(app): State<App>, Extension(ios): Extension<Ios>) -> impl IntoResponse {
    (
        [PRIVATE],
        Json(json!({"enabled": ios.enabled && app.secret.is_some()})),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    code: String,
    nonce: String,
}

impl Proof {
    fn validate(&self) -> Result<()> {
        if self.nonce.len() != CHALLENGE_LEN
            || !self
                .nonce
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || !(1..=4096).contains(&self.code.len())
            || !self.code.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        Ok(())
    }
}

async fn authorize(
    State(app): State<App>,
    Extension(ios): Extension<Ios>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    method: Method,
    mut headers: HeaderMap,
    Json(proof): Json<Proof>,
) -> Result<Response> {
    if !ios.enabled {
        return Err(OFF);
    }
    if !same_origin(&app, &headers) {
        return Err(FORBIDDEN);
    }
    let secret = app.secret.as_deref().ok_or(OFF)?;
    proof.validate()?;
    let ip = crate::client_ip::canonical(peer.ip(), &headers);
    throttle::claim(&app, "oauth", &ip.to_string(), 25, 900).await?;
    let deleting = if method == Method::DELETE {
        // Never authorize deletion with an ambient browser cookie.
        headers.remove(header::COOKIE);
        Some(crate::social::actor(&app, &headers, true).await?)
    } else {
        None
    };
    let apple = ios.apple;
    let client = oauth_client()?;
    let assertion = apple.secret(BUNDLE)?;
    let tokens = exchange_code(apple, &client, BUNDLE, &assertion, &proof.code, None).await?;
    let info = apple_identity(apple, &client, &tokens, BUNDLE, &proof.nonce).await?;
    if let Some(id) = deleting {
        // Check the subject directly. Calling link here could attach a new
        // identity or create an account on a failed deletion request.
        let sub = info["sub"].as_str().ok_or(INVALID)?;
        let token = tokens["refresh_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(OFF)?;
        let endpoint = Url::parse(apple.token)
            .and_then(|url| url.join("revoke"))
            .map_err(|_| OFF)?;
        let revoke = client.post(endpoint).form(&[
            ("client_id", BUNDLE),
            ("client_secret", assertion.as_str()),
            ("token", token),
            ("token_type_hint", "refresh_token"),
        ]);
        remove(&app, id, sub, revoke).await?;
        return Ok((StatusCode::NO_CONTENT, [PRIVATE]).into_response());
    }
    let (id, role, password, _) = link(&app, apple, info, None).await?;
    let (token, _) = session(&app, secret, id, role, fingerprint(secret, &password))?;
    Ok(([PRIVATE], Json(json!({"token":token, "id":id}))).into_response())
}

// Unlike an administrator's reversible suspension, self-deletion is permanent.
// Never discard a Stripe customer mapping while it may continue to renew.
async fn remove(app: &App, id: i32, sub: &str, revoke: reqwest::RequestBuilder) -> Result<()> {
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    tx.query_opt(
        r#"SELECT 1 FROM "User" WHERE id=$1 AND "appleId"=$2 AND role='user'
           AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
        &[&id, &sub],
    )
    .await
    .map_err(db_error)?
    .ok_or(FORBIDDEN)?;
    for table in [
        "AdFreeSubscription",
        "PremiumSubscription",
        "HeavyUserPlan",
        "SponsoredAd",
    ] {
        let sql = format!(
            r#"SELECT 1 FROM "{table}" WHERE "userId"=$1
            AND "stripeSubscriptionId" IS NOT NULL AND NOT "cancelAtPeriodEnd"
            AND status NOT IN ('canceled','incomplete_expired','completed') LIMIT 1"#
        );
        if tx
            .query_opt(&sql, &[&id])
            .await
            .map_err(db_error)?
            .is_some()
        {
            return Err(StatusCode::CONFLICT);
        }
    }
    account::erase_personal_data(&tx, id).await?;
    // Apple's successful revocation has an empty body. Never commit an
    // account deletion on a redirect, error, or timeout.
    let response = revoke
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|_| OFF)?;
    if response.status() != StatusCode::OK {
        return Err(OFF);
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    crate::timeline::invalidate(app).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_bounded_code_and_native_nonce() {
        let mut proof = Proof {
            code: "one.use+code=".into(),
            nonce: challenge().unwrap(),
        };
        assert_eq!(proof.validate(), Ok(()));
        for value in [String::new(), " ".into(), "a\nb".into(), "a".repeat(4097)] {
            proof.code = value;
            assert_eq!(proof.validate(), Err(StatusCode::BAD_REQUEST));
        }
        proof.code = "code".into();
        for value in ["a".repeat(42), "a".repeat(44), "+".repeat(43)] {
            proof.nonce = value;
            assert_eq!(proof.validate(), Err(StatusCode::BAD_REQUEST));
        }
        assert!(serde_json::from_value::<Proof>(json!({"code":"ok","nonce":"n","id":2})).is_err());
    }
}
