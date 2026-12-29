use super::*;
use axum::{
    body::Bytes,
    http::{HeaderValue, Uri},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Client;
use std::time::Duration;
use url::Url;
type Params = HashMap<String, String>;
const INVALID: StatusCode = StatusCode::UNAUTHORIZED;
const ISSUER: &str = "https://appleid.apple.com";
#[derive(Clone, Copy)]
struct Provider {
    name: &'static str,
    prefix: &'static str,
    column: &'static str,
    authorize: &'static str,
    token: &'static str,
    profile: &'static str,
    scope: &'static str,
}
const PROVIDERS: [Provider; 5] = [
    Provider {
        name: "google",
        prefix: "GOOGLE",
        column: "googleId",
        authorize: "https://accounts.google.com/o/oauth2/v2/auth",
        token: "https://oauth2.googleapis.com/token",
        profile: "https://openidconnect.googleapis.com/v1/userinfo",
        scope: "openid email profile",
    },
    Provider {
        name: "facebook",
        prefix: "FACEBOOK",
        column: "facebookId",
        authorize: "https://www.facebook.com/dialog/oauth",
        token: "https://graph.facebook.com/oauth/access_token",
        profile: "https://graph.facebook.com/me?fields=id,first_name,last_name,email,picture.type(large)",
        scope: "email,public_profile",
    },
    Provider {
        name: "apple",
        prefix: "APPLE",
        column: "appleId",
        authorize: "https://appleid.apple.com/auth/authorize",
        token: "https://appleid.apple.com/auth/token",
        profile: "https://appleid.apple.com/auth/keys",
        scope: "name email",
    },
    Provider {
        name: "alibaba",
        prefix: "ALIBABA",
        column: "alibabaId",
        authorize: "https://signin.alibabacloud.com/oauth2/v1/auth",
        token: "https://oauth.alibabacloud.com/v1/token",
        profile: "https://oauth.alibabacloud.com/v1/userinfo",
        scope: "openid profile",
    },
    Provider {
        name: "alibabacn",
        prefix: "ALIBABA_CN",
        column: "alibabaId",
        authorize: "https://signin.aliyun.com/oauth2/v1/auth",
        token: "https://oauth.aliyun.com/v1/token",
        profile: "https://oauth.aliyun.com/v1/userinfo",
        scope: "openid profile",
    },
];
impl Provider {
    fn var(self, key: &str) -> Result<String> {
        std::env::var(format!("{}_{key}", self.prefix))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or(OFF)
    }
    fn enabled(self) -> bool {
        self.var("ID").is_ok_and(|v| v != "id")
            && if self.name == "apple" {
                ["KEY", "KEY_ID", "TEAM_ID"]
                    .iter()
                    .all(|k| self.var(k).is_ok())
            } else {
                self.var("SECRET").is_ok_and(|v| v != "secret")
            }
    }
    fn callback(self, app: &App) -> String {
        format!("{}/auth/{}/callback", app.origin, self.name)
    }
    fn secret(self) -> Result<String> {
        if self.name != "apple" {
            return self.var("SECRET");
        }
        apple_secret(
            &self.var("TEAM_ID")?,
            &self.var("KEY_ID")?,
            &self.var("ID")?,
            &self.var("KEY")?,
        )
    }
}
fn apple_secret(team: &str, kid: &str, client: &str, pem: &str) -> Result<String> {
    let mut header = Header::new(Algorithm::ES256);
    header.kid = Some(kid.to_owned());
    let now = chrono::Utc::now().timestamp();
    let claims = json!({"iss":team,"iat":now,"exp":now+300,"aud":ISSUER,"sub":client});
    let key = EncodingKey::from_ec_pem(pem.replace("\\n", "\n").as_bytes()).map_err(|_| OFF)?;
    encode(&header, &claims, &key).map_err(|_| OFF)
}

pub(super) fn enabled() -> Vec<&'static str> {
    PROVIDERS
        .into_iter()
        .filter(|p| p.enabled())
        .map(|p| p.name)
        .collect()
}
pub(super) fn routes() -> Router<App> {
    let mut r = Router::new();
    for p in PROVIDERS {
        let path = format!("/auth/{}", p.name);
        let cb = get(callback);
        r = r.route(&path, get(start)).route(
            &format!("{path}/callback"),
            if p.name == "apple" {
                cb.post(callback)
            } else {
                cb
            },
        );
    }
    r
}
fn provider(uri: &Uri) -> Result<Provider> {
    PROVIDERS
        .into_iter()
        .find(|p| uri.path().split('/').nth(2) == Some(p.name))
        .ok_or(INVALID)
}
fn redirect(to: &str, cookies: &[&str]) -> Result<Response> {
    let mut r = (StatusCode::SEE_OTHER, [PRIVATE], ()).into_response();
    r.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(to).map_err(|_| INVALID)?,
    );
    for cookie in cookies {
        r.headers_mut().append(
            header::SET_COOKIE,
            HeaderValue::from_str(cookie).map_err(|_| INVALID)?,
        );
    }
    Ok(r)
}
async fn start(State(app): State<App>, uri: Uri) -> Result<Response> {
    let p = provider(&uri)?;
    if !p.enabled() || app.secret.is_none() {
        return redirect("/login?oauth=unavailable", &[]);
    }
    let state = URL_SAFE_NO_PAD.encode(account::random::<32>()?);
    let mut target = Url::parse(p.authorize).map_err(|_| OFF)?;
    target.query_pairs_mut().extend_pairs([
        ("client_id", p.var("ID")?.as_str()),
        ("redirect_uri", &p.callback(&app)),
        ("response_type", "code"),
        ("scope", p.scope),
        ("state", &state),
    ]);
    let mut binding = format!("{}:{state}", p.name);
    let attrs = if p.name == "apple" {
        let nonce = URL_SAFE_NO_PAD.encode(account::random::<32>()?);
        target.query_pairs_mut().append_pair("nonce", &nonce);
        binding.push(':');
        binding.push_str(&nonce);
        target
            .query_pairs_mut()
            .append_pair("response_mode", "form_post");
        "None; Secure"
    } else if app.origin.starts_with("https:") {
        "Lax; Secure"
    } else {
        "Lax"
    };
    redirect(
        target.as_str(),
        &[&format!(
            "oauth_state={binding}; HttpOnly; Path=/auth; Max-Age=600; SameSite={attrs}"
        )],
    )
}
fn landing(path: Option<String>, created: bool) -> String {
    let path = crate::pages::login_landing(path.as_deref().unwrap_or("/"), None);
    if created {
        format!(
            "/signup/details?redirect={}",
            url::form_urlencoded::byte_serialize(path.as_bytes()).collect::<String>()
        )
    } else {
        path
    }
}
async fn callback(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    h: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let p = provider(&uri)?;
    callback_for(p, app, uri, h, body, peer).await
}
async fn callback_for(
    p: Provider,
    app: App,
    uri: Uri,
    h: HeaderMap,
    body: Bytes,
    peer: SocketAddr,
) -> Result<Response> {
    let data = if body.is_empty() {
        uri.query().unwrap_or_default().as_bytes()
    } else {
        &body
    };
    let fields: Params = url::form_urlencoded::parse(data).into_owned().collect();
    // Apple posts from a third-party site. Clearing the cookies in that
    // response requires the same cross-site attributes used at sign-in.
    let (expire, clear) = if p.name == "apple" {
        (
            "oauth_state=; HttpOnly; Path=/auth; Max-Age=0; SameSite=None; Secure",
            "after_login=; HttpOnly; Path=/; Max-Age=0; SameSite=None; Secure",
        )
    } else {
        (
            "oauth_state=; HttpOnly; Path=/auth; Max-Age=0",
            "after_login=; HttpOnly; Path=/; Max-Age=0",
        )
    };
    let handle_clear = if p.name == "apple" {
        "handle=; HttpOnly; Path=/; Max-Age=0; SameSite=None; Secure"
    } else {
        "handle=; HttpOnly; Path=/; Max-Age=0; SameSite=Lax"
    };
    let result = async {
        if body.len() > 32768 || fields.contains_key("error") {
            return Err(INVALID);
        }
        let state = fields
            .get("state")
            .filter(|s| s.len() == 43)
            .ok_or(INVALID)?;
        let binding = cookie(&h, "oauth_state").ok_or(INVALID)?;
        let expected = format!("{}:{state}", p.name);
        let nonce = if p.name == "apple" {
            binding
                .strip_prefix(&expected)
                .and_then(|s| s.strip_prefix(':'))
                .filter(|n| n.len() == 43)
                .ok_or(INVALID)?
        } else if binding == expected {
            ""
        } else {
            return Err(INVALID);
        };
        if !p.enabled() || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err(INVALID);
        }
        let secret = app.secret.as_deref().ok_or(OFF)?;
        let ip = crate::region_limit::visitor(peer.ip(), &h);
        throttle::claim(&app, "oauth", &ip.to_string(), 25, 900).await?;
        let info = exchange(p, &app, &fields, nonce).await?;
        let (id, role, password, new) =
            link(&app, p, info, cookie(&h, "handle").as_deref()).await?;
        let (_, token) = session(&app, secret, id, role, fingerprint(secret, &password))?;
        redirect(
            &landing(cookie(&h, "after_login"), new),
            &[expire, clear, handle_clear, &token],
        )
    }
    .await;
    result.or_else(|_| redirect("/login?oauth=failed", &[expire, clear, handle_clear]))
}
async fn get_json(r: reqwest::RequestBuilder) -> Result<Value> {
    let answer: Value = r
        .send()
        .await
        .map_err(|_| OFF)?
        .error_for_status()
        .map_err(|_| INVALID)?
        .json()
        .await
        .map_err(|_| INVALID)?;
    if !answer["error"].is_null() {
        return Err(INVALID);
    }
    Ok(answer)
}
async fn apple_keys(
    client: &Client,
    endpoint: &str,
    jwt: &str,
) -> Result<std::sync::Arc<jsonwebtoken::jwk::JwkSet>> {
    type Cached = (Instant, std::sync::Arc<jsonwebtoken::jwk::JwkSet>);
    static KEYS: tokio::sync::Mutex<Option<Cached>> = tokio::sync::Mutex::const_new(None);
    let header = jsonwebtoken::decode_header(jwt).map_err(|_| INVALID)?;
    let kid = header.kid.ok_or(INVALID)?;
    let mut cache = KEYS.lock().await;
    if let Some((when, keys)) = cache.as_ref()
        && when.elapsed() < Duration::from_secs(600)
        && (keys.find(&kid).is_some() || when.elapsed() < Duration::from_secs(30))
    {
        return Ok(keys.clone());
    }
    let keys: jsonwebtoken::jwk::JwkSet =
        serde_json::from_value(get_json(client.get(endpoint)).await?).map_err(|_| INVALID)?;
    let keys = std::sync::Arc::new(keys);
    *cache = Some((Instant::now(), keys.clone()));
    Ok(keys)
}
async fn exchange(p: Provider, app: &App, fields: &Params, nonce: &str) -> Result<Value> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| OFF)?;
    let code = fields
        .get("code")
        .filter(|s| !s.is_empty())
        .ok_or(INVALID)?;
    let id = p.var("ID")?;
    let form = [
        ("client_id", &id),
        ("client_secret", &p.secret()?),
        ("code", code),
        ("redirect_uri", &p.callback(app)),
        ("grant_type", &"authorization_code".to_string()),
    ];
    let token = get_json(client.post(p.token).form(&form)).await?;
    if p.name == "apple" {
        let jwt = token["id_token"].as_str().ok_or(INVALID)?;
        let keys = apple_keys(&client, p.profile, jwt).await?;
        let mut claims = apple_claims(jwt, &keys, &id, nonce)?;
        if let Some(user) = fields
            .get("user")
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        {
            claims["given_name"] = user["name"]["firstName"].clone();
            claims["family_name"] = user["name"]["lastName"].clone();
        }
        return Ok(claims);
    }
    get_json(
        client
            .get(p.profile)
            .bearer_auth(token["access_token"].as_str().ok_or(INVALID)?),
    )
    .await
}
fn apple_claims(
    token: &str,
    keys: &jsonwebtoken::jwk::JwkSet,
    id: &str,
    nonce: &str,
) -> Result<Value> {
    let header = jsonwebtoken::decode_header(token).map_err(|_| INVALID)?;
    let key = keys.find(&header.kid.ok_or(INVALID)?).ok_or(INVALID)?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[id]);
    validation.set_issuer(&[ISSUER]);
    validation.set_required_spec_claims(&["sub", "aud", "iss", "exp"]);
    validation.leeway = 0;
    let claims = decode::<Value>(
        token,
        &DecodingKey::from_jwk(key).map_err(|_| INVALID)?,
        &validation,
    )
    .map_err(|_| INVALID)?
    .claims;
    if claims["sub"].as_str().is_none_or(str::is_empty)
        || claims["nonce"].as_str() != Some(nonce)
        || nonce.is_empty()
    {
        return Err(INVALID);
    }
    Ok(claims)
}
fn public_name(info: &Value, ali: bool) -> (String, String) {
    let name = |s: Option<&str>| {
        s.unwrap_or("")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect::<String>()
    };
    if ali {
        let label = name(info["name"].as_str());
        let show = info["type"] == "user"
            && !label.contains(['@', ':'])
            && !matches!(
                label.to_ascii_lowercase().as_str(),
                "admin" | "administrator" | "root" | "owner" | "account" | "user" | "ram"
            );
        return (if show { label } else { String::new() }, String::new());
    }
    (
        name(
            info["given_name"]
                .as_str()
                .or_else(|| info["first_name"].as_str()),
        ),
        name(
            info["family_name"]
                .as_str()
                .or_else(|| info["last_name"].as_str()),
        ),
    )
}
fn signup_handle(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim().strip_prefix('@')?;
    if value.is_empty()
        || value.len() > 254
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    Some(format!("@{value}"))
}
fn provider_picture(info: &Value) -> Option<&str> {
    let raw = info["picture"]
        .as_str()
        .or_else(|| info["picture"]["data"]["url"].as_str())?;
    let url = Url::parse(raw).ok()?;
    (raw.len() <= 1000
        && url.scheme() == "https"
        && url.domain().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(raw)
}
async fn link(
    app: &App,
    p: Provider,
    info: Value,
    requested: Option<&str>,
) -> Result<(i32, String, String, bool)> {
    let ali = p.name.starts_with("alibaba");
    let (first, last) = public_name(&info, ali);
    let profile = matches!(p.name, "google" | "facebook");
    let photo = profile.then(|| provider_picture(&info)).flatten();
    let locale = info["locale"].as_str().filter(|v| {
        profile
            && !v.is_empty()
            && v.len() <= 5
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    });
    let sub = info[if p.name == "facebook" { "id" } else { "sub" }]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(INVALID)?;
    let sub = if p.name == "alibabacn" {
        format!("cn:{sub}")
    } else {
        if ali && sub.starts_with("cn:") {
            return Err(INVALID);
        }
        sub.to_owned()
    };
    let email = if ali || (p.name == "apple" && info["email"].is_null()) {
        None
    } else {
        Some(
            info["email"]
                .as_str()
                .filter(|s| s.contains('@') && s.len() <= 254)
                .ok_or(INVALID)?,
        )
    };
    let verified = !ali
        && (p.name == "facebook"
            || info["email_verified"] == true
            || info["email_verified"] == "true");
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let column = p.column;
    // A provider ID can arrive on simultaneous callbacks before any matching
    // account exists. Older schemas only index these columns.
    tx.query_one(
        "SELECT pg_advisory_xact_lock(7204,hashtext($1))",
        &[&format!("{column}:{sub}")],
    )
    .await
    .map_err(db_error)?;
    // Resolve a provider subject first. An email match requires a trusted assertion
    // and may never replace a different linked identity.
    let find = format!(
        r#"SELECT id,"{column}",email::text,"emailVerifiedDateTime" IS NOT NULL FROM "User" WHERE "utcDeletedDateTime" IS NULL AND ("{column}"=$1 OR ($2::boolean AND email=$3::text::citext)) ORDER BY ("{column}"=$1) DESC NULLS LAST LIMIT 1 FOR UPDATE"#
    );
    let matched = tx
        .query_opt(&find, &[&sub, &verified, &email])
        .await
        .map_err(db_error)?;
    let created = matched.is_none();
    let row = if let Some(existing) = matched {
        let linked: Option<String> = existing.get(1);
        if linked.as_ref().is_some_and(|s| s != &sub) {
            return Err(INVALID);
        }
        let confirm = verified
            && existing
                .get::<_, Option<String>>(2)
                .is_some_and(|s| email.is_some_and(|e| s.eq_ignore_ascii_case(e)));
        let clear = linked.is_none() && !existing.get::<_, bool>(3);
        if linked.is_none() && !confirm {
            return Err(INVALID);
        }
        let sql = format!(
            r#"UPDATE "User" SET "{column}"=$1,"emailVerifiedDateTime"=CASE WHEN $2 THEN coalesce("emailVerifiedDateTime",now()) ELSE "emailVerifiedDateTime" END,password=CASE WHEN $3 THEN NULL ELSE password END,salt=CASE WHEN $3 THEN NULL ELSE salt END WHERE id=$4 RETURNING id,role,password"#
        );
        tx.query_one(&sql, &[&sub, &confirm, &clear, &existing.get::<_, i32>(0)])
            .await
            .map_err(db_error)?
    } else {
        if !ali && (!verified || email.is_none()) {
            return Err(INVALID);
        }
        let mut handle = format!(
            "@user{}",
            u64::from_be_bytes(account::random::<8>()?) % 100000000000
        );
        if let Some(requested) = signup_handle(requested) {
            tx.query_one(
                "SELECT pg_advisory_xact_lock(7205,hashtext(lower($1)))",
                &[&requested],
            )
            .await
            .map_err(db_error)?;
            if tx.query_opt(r#"SELECT FROM "User" WHERE "userName"=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,&[&requested]).await.map_err(db_error)?.is_none(){handle=requested;}
        }
        let sql = format!(
            r#"INSERT INTO "User" ("{column}",provider,email,"userName","firstName","lastName","emailVerifiedDateTime") VALUES ($1,$2,$3::text::citext,$4::text::citext,$5,$6,CASE WHEN $7::boolean THEN now() END) RETURNING id,role,password"#
        );
        tx.query_one(
            &sql,
            &[&sub, &p.name, &email, &handle, &first, &last, &verified],
        )
        .await
        .map_err(db_error)?
    };
    // Provider updates may fill blank profile fields only. Never replace
    // names, pictures or locales a returning reader has chosen.
    if !created || photo.is_some() || locale.is_some() {
        tx.execute(r#"UPDATE "User" SET
         "firstName"=CASE WHEN "firstName"='' THEN $2::text ELSE "firstName" END,
         "lastName"=CASE WHEN "lastName"='' THEN $3::text ELSE "lastName" END,
         "pictureUrl"=coalesce(nullif("pictureUrl",''),$4::text),
         locale=coalesce(locale::text,$5::text)
         WHERE id=$1 AND (("firstName"='' AND $2::text<>'') OR ("lastName"='' AND $3::text<>'') OR (nullif("pictureUrl",'') IS NULL AND $4::text IS NOT NULL) OR (locale IS NULL AND $5::text IS NOT NULL))"#,&[&row.get::<_,i32>(0),&first,&last,&photo,&locale]).await.map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    Ok((
        row.get(0),
        row.get::<_, Option<String>>(1)
            .unwrap_or_else(|| "user".into()),
        row.get::<_, Option<String>>(2).unwrap_or_default(),
        created,
    ))
}
#[test]
fn local_redirects_only() {
    for path in [
        "/auth/logout",
        "/api/main",
        "/anything/..//evil.test",
        "/signup",
    ] {
        assert_eq!(landing(Some(path.into()), false), "/")
    }
    assert_eq!(landing(Some("/ja/logout".into()), false), "/ja");
    for path in [
        "//example.com",
        "/\\example.com",
        "https://example.com",
        "/\r\n",
    ] {
        assert_eq!(landing(Some(path.into()), false), "/")
    }
    assert_eq!(
        landing(Some("/me".into()), true),
        "/signup/details?redirect=%2Fme"
    );
}

#[cfg(test)]
mod provider_cycle;

#[cfg(test)]
mod apple_tests {
    use super::*;
    use rsa::{
        RsaPrivateKey,
        pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding},
        traits::PublicKeyParts,
    };
    #[test]
    fn apple_signs_client_assertion_with_services_id() {
        let key = p256::SecretKey::random(&mut rand::rngs::OsRng);
        let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap();
        let public = key.public_key().to_public_key_pem(LineEnding::LF).unwrap();
        let token = apple_secret("TEAM", "KEY", "test.web", &pem.replace('\n', "\\n")).unwrap();
        let mut v = Validation::new(Algorithm::ES256);
        v.set_issuer(&["TEAM"]);
        v.set_audience(&[ISSUER]);
        let proof = decode::<Value>(
            &token,
            &DecodingKey::from_ec_pem(public.as_bytes()).unwrap(),
            &v,
        )
        .unwrap();
        assert_eq!(proof.header.kid.as_deref(), Some("KEY"));
        assert_eq!(proof.claims["sub"], "test.web");
        assert_eq!(
            proof.claims["exp"].as_i64().unwrap() - proof.claims["iat"].as_i64().unwrap(),
            300
        );
    }
    #[test]
    fn apple_checks_provider_signature_and_identity() {
        let key = RsaPrivateKey::new(&mut rand::rngs::OsRng, 2048).unwrap();
        let keys=serde_json::from_value(json!({"keys":[{"kid":"test-key","kty":"RSA","alg":"RS256","use":"sig","n":URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),"e":URL_SAFE_NO_PAD.encode(key.e().to_bytes_be())}]})).unwrap();
        let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap();
        let signer = EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap();
        let mut h = Header::new(Algorithm::RS256);
        h.kid = Some("test-key".into());
        let now = chrono::Utc::now().timestamp();
        let good = json!({"iss":ISSUER,"sub":"person","aud":"test.web","exp":now+300,"nonce":"test-nonce"});
        let jwt = encode(&h, &good, &signer).unwrap();
        assert_eq!(
            apple_claims(&jwt, &keys, "test.web", "test-nonce").unwrap()["sub"],
            "person"
        );
        for (k, x) in [
            ("iss", json!("https://example.invalid")),
            ("aud", json!("other")),
            ("exp", json!(now - 5)),
            ("sub", json!("")),
            ("nonce", json!("other-browser")),
            ("nonce", Value::Null),
        ] {
            let mut claims = good.clone();
            claims[k] = x;
            assert!(
                apple_claims(
                    &encode(&h, &claims, &signer).unwrap(),
                    &keys,
                    "test.web",
                    "test-nonce"
                )
                .is_err()
            );
        }
        assert!(apple_claims(&format!("{jwt}x"), &keys, "test.web", "test-nonce").is_err());
    }
    #[tokio::test]
    #[ignore = "requires private PostGIS test network"]
    async fn apple_account_cycle() {
        let url = std::env::var("DATABASE_URL").unwrap();
        assert_eq!(
            Url::parse(&url).unwrap().host_str(),
            Some("cp-rust-test-db")
        );
        let app = App {
            pool: deadpool_postgres::Pool::builder(deadpool_postgres::Manager::new(
                url.parse().unwrap(),
                tokio_postgres::NoTls,
            ))
            .build()
            .unwrap()
            .into(),
            origin: "https://example.invalid".into(),
            redis: None,
            secret: None,
        };
        let p = PROVIDERS[2];
        let seed = URL_SAFE_NO_PAD.encode(account::random::<12>().unwrap());
        let mut claims = json!({"sub":seed,"email":format!("{seed}@privaterelay.appleid.example"),"email_verified":false,"given_name":"Test"});
        assert_eq!(
            link(&app, p, claims.clone(), None).await.unwrap_err(),
            INVALID
        );
        claims["email_verified"] = json!("true");
        let (id, role, _, created) = link(&app, p, claims.clone(), Some(&format!("@person{seed}")))
            .await
            .unwrap();
        assert!(created);
        assert_eq!(role, "user");
        let (same, _, _, created) = link(
            &app,
            p,
            json!({"sub":seed,"given_name":"Changed","family_name":"Reader"}),
            Some("@different"),
        )
        .await
        .unwrap();
        assert_eq!(id, same);
        assert!(!created);
        let r = app
            .pool
            .get()
            .await
            .unwrap()
            .query_one(
                r#"SELECT "firstName","lastName","userName"::text FROM "User" WHERE id=$1"#,
                &[&id],
            )
            .await
            .unwrap();
        assert_eq!(r.get::<_, &str>(0), "Test");
        assert_eq!(r.get::<_, &str>(1), "Reader");
        assert_eq!(r.get::<_, &str>(2), format!("@person{seed}"));
        claims["sub"] = json!(format!("other{seed}"));
        assert_eq!(link(&app, p, claims, None).await.unwrap_err(), INVALID);
    }
}

#[test]
fn selected_handle_and_profile() {
    assert_eq!(
        signup_handle(Some("@Reader-123")).as_deref(),
        Some("@Reader-123")
    );
    for invalid in ["reader", "@invalid.name", "@@", "@", "@<bad>"] {
        assert!(signup_handle(Some(invalid)).is_none())
    }
    for invalid in ["ROOT", "owner", "name@example.invalid", "role:session"] {
        assert_eq!(
            public_name(&json!({"type":"user","name":invalid}), true).0,
            ""
        )
    }
    assert_eq!(
        public_name(&json!({"type":"user","name":"Lin"}), true).0,
        "Lin"
    );
    assert_eq!(
        public_name(&json!({"type":"role","name":"Lin"}), true).0,
        ""
    );
    assert!(provider_picture(&json!({"picture":"file:///tmp/a"})).is_none());
    assert_eq!(
        provider_picture(&json!({"picture":{"data":{"url":"https://img.example/photo"}}})),
        Some("https://img.example/photo")
    );
}

#[cfg(test)]
mod discovery_checks {
    use super::*;

    #[tokio::test]
    #[ignore = "connects to Apple's and Google's public OpenID endpoints"]
    async fn provider_check_discovery() {
        let client = Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        for (provider, issuer) in [
            (PROVIDERS[2], ISSUER),
            (PROVIDERS[0], "https://accounts.google.com"),
        ] {
            let discovery =
                get_json(client.get(format!("{issuer}/.well-known/openid-configuration")))
                    .await
                    .unwrap();
            assert_eq!(discovery["issuer"], issuer);
            assert_eq!(discovery["authorization_endpoint"], provider.authorize);
            assert_eq!(discovery["token_endpoint"], provider.token);
            if provider.name == "apple" {
                assert_eq!(discovery["jwks_uri"], provider.profile);
                assert!(
                    discovery["response_modes_supported"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("form_post"))
                );
                let keys: jsonwebtoken::jwk::JwkSet =
                    serde_json::from_value(get_json(client.get(provider.profile)).await.unwrap())
                        .unwrap();
                assert!(
                    keys.keys
                        .iter()
                        .any(|k| k.common.key_id.is_some() && DecodingKey::from_jwk(k).is_ok())
                );
            } else {
                assert_eq!(discovery["userinfo_endpoint"], provider.profile);
            }
        }
    }
}
