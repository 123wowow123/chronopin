use super::*;
use axum::{
    body::Bytes,
    http::{HeaderValue, Uri},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Client;
use std::time::Duration;
use url::Url;

mod ios;

type Params = HashMap<String, String>;
const INVALID: StatusCode = StatusCode::UNAUTHORIZED;
const ISSUER: &str = "https://appleid.apple.com";
const MAX_CALLBACK_BYTES: usize = 32 * 1024;
// State and nonce are both 32 random bytes encoded as unpadded base64url.
const CHALLENGE_LEN: usize = 43;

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
const APPLE: Provider = Provider {
    name: "apple",
    prefix: "APPLE",
    column: "appleId",
    authorize: "https://appleid.apple.com/auth/authorize",
    token: "https://appleid.apple.com/auth/token",
    profile: "https://appleid.apple.com/auth/keys",
    scope: "name email",
};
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
    APPLE,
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

    fn is_apple(self) -> bool {
        self.name == "apple"
    }

    fn enabled(self) -> bool {
        if !self.var("ID").is_ok_and(|id| id != "id") {
            return false;
        }
        if self.is_apple() {
            ["KEY", "KEY_ID", "TEAM_ID"]
                .iter()
                .all(|key| self.var(key).is_ok())
        } else {
            self.var("SECRET").is_ok_and(|secret| secret != "secret")
        }
    }

    fn callback(self, app: &App) -> String {
        format!("{}/auth/{}/callback", app.origin, self.name)
    }

    fn secret(self, id: &str) -> Result<String> {
        if !self.is_apple() {
            return self.var("SECRET");
        }
        apple_secret(
            &self.var("TEAM_ID")?,
            &self.var("KEY_ID")?,
            id,
            &self.var("KEY")?,
        )
    }

    // Apple binds both state and nonce to the browser. Other providers
    // have no nonce and must match the full provider:state cookie.
    fn verify_state<'a>(self, fields: &Params, binding: &'a str) -> Result<&'a str> {
        let state = fields
            .get("state")
            .filter(|s| s.len() == CHALLENGE_LEN)
            .ok_or(INVALID)?;
        let expected = format!("{}:{state}", self.name);
        if self.is_apple() {
            binding
                .strip_prefix(&expected)
                .and_then(|suffix| suffix.strip_prefix(':'))
                .filter(|nonce| nonce.len() == CHALLENGE_LEN)
                .ok_or(INVALID)
        } else if binding == expected {
            Ok("")
        } else {
            Err(INVALID)
        }
    }

    // Apple posts from a third-party site. Expiration must use the same
    // cross-site attributes as sign-in, including on failed callbacks.
    fn expired_cookies(self) -> [&'static str; 3] {
        if self.is_apple() {
            [
                "oauth_state=; HttpOnly; Path=/auth; Max-Age=0; SameSite=None; Secure",
                "after_login=; HttpOnly; Path=/; Max-Age=0; SameSite=None; Secure",
                "handle=; HttpOnly; Path=/; Max-Age=0; SameSite=None; Secure",
            ]
        } else {
            [
                "oauth_state=; HttpOnly; Path=/auth; Max-Age=0",
                "after_login=; HttpOnly; Path=/; Max-Age=0",
                "handle=; HttpOnly; Path=/; Max-Age=0; SameSite=Lax",
            ]
        }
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
    let mut router = ios::routes(APPLE);
    for provider in PROVIDERS {
        let path = format!("/auth/{}", provider.name);
        let mut methods = get(callback);
        if provider.is_apple() {
            methods = methods.post(callback);
        }
        router = router
            .route(&path, get(start))
            .route(&format!("{path}/callback"), methods);
    }
    router
}

fn provider(uri: &Uri) -> Result<Provider> {
    let name = uri.path().split('/').nth(2).ok_or(INVALID)?;
    PROVIDERS
        .into_iter()
        .find(|p| p.name == name)
        .ok_or(INVALID)
}

fn challenge() -> Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(crate::random::bytes::<32>()?))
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
    let state = challenge()?;
    let mut target = Url::parse(p.authorize).map_err(|_| OFF)?;
    target.query_pairs_mut().extend_pairs([
        ("client_id", p.var("ID")?.as_str()),
        ("redirect_uri", &p.callback(&app)),
        ("response_type", "code"),
        ("scope", p.scope),
        ("state", &state),
    ]);
    let mut binding = format!("{}:{state}", p.name);
    let attrs = if p.is_apple() {
        let nonce = challenge()?;
        target
            .query_pairs_mut()
            .append_pair("nonce", &nonce)
            .append_pair("response_mode", "form_post");
        binding.push(':');
        binding.push_str(&nonce);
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
    let expired = p.expired_cookies();
    let result = async {
        let fields = callback_fields(&uri, &body)?;
        let binding = cookie(&h, "oauth_state").ok_or(INVALID)?;
        let nonce = p.verify_state(&fields, &binding)?;
        if !p.enabled() || std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err(INVALID);
        }
        let secret = app.secret.as_deref().ok_or(OFF)?;
        let ip = crate::client_ip::canonical(peer.ip(), &h);
        throttle::claim(&app, "oauth", &ip.to_string(), 25, 900).await?;
        let info = exchange(p, &app, &fields, nonce).await?;
        let (id, role, password, new) =
            link(&app, p, info, cookie(&h, "handle").as_deref()).await?;
        let (_, token) = session(&app, secret, id, role, fingerprint(secret, &password))?;
        let [state, after_login, handle] = expired;
        redirect(
            &landing(cookie(&h, "after_login"), new),
            &[state, after_login, handle, &token],
        )
    }
    .await;
    result.or_else(|_| redirect("/login?oauth=failed", &expired))
}

fn callback_fields(uri: &Uri, body: &[u8]) -> Result<Params> {
    if body.len() > MAX_CALLBACK_BYTES {
        return Err(INVALID);
    }
    let data = if body.is_empty() {
        uri.query().unwrap_or_default().as_bytes()
    } else {
        body
    };
    let fields: Params = url::form_urlencoded::parse(data).into_owned().collect();
    if fields.contains_key("error") {
        return Err(INVALID);
    }
    Ok(fields)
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

fn oauth_client() -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| OFF)
}

async fn exchange_code(
    p: Provider,
    client: &Client,
    id: &str,
    secret: &str,
    code: &str,
    callback: Option<&str>,
) -> Result<Value> {
    let mut form = vec![
        ("client_id", id),
        ("client_secret", secret),
        ("code", code),
        ("grant_type", "authorization_code"),
    ];
    // Apple's native AuthenticationServices request has no redirect URI.
    if let Some(uri) = callback {
        form.push(("redirect_uri", uri));
    }
    get_json(client.post(p.token).form(&form)).await
}

async fn apple_identity(
    p: Provider,
    client: &Client,
    token: &Value,
    id: &str,
    nonce: &str,
) -> Result<Value> {
    let jwt = token["id_token"].as_str().ok_or(INVALID)?;
    let keys = apple_keys(client, p.profile, jwt).await?;
    apple_claims(jwt, &keys, id, nonce)
}

async fn exchange(p: Provider, app: &App, fields: &Params, nonce: &str) -> Result<Value> {
    let client = oauth_client()?;
    let code = fields
        .get("code")
        .filter(|s| !s.is_empty())
        .ok_or(INVALID)?;
    let id = p.var("ID")?;
    let token = exchange_code(
        p,
        &client,
        &id,
        &p.secret(&id)?,
        code,
        Some(&p.callback(app)),
    )
    .await?;
    if p.is_apple() {
        let mut claims = apple_identity(p, &client, &token, &id, nonce).await?;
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
    let email = if ali || (p.is_apple() && info["email"].is_null()) {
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
    let mut db = app.db().await?;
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
            u64::from_be_bytes(crate::random::bytes::<8>()?) % 100000000000
        );
        if let Some(requested) = signup_handle(requested) {
            tx.query_one(
                "SELECT pg_advisory_xact_lock(7205,hashtext(lower($1)))",
                &[&requested],
            )
            .await
            .map_err(db_error)?;
            let taken = tx
                .query_opt(
                    r#"SELECT FROM "User" WHERE "userName"=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,
                    &[&requested],
                )
                .await
                .map_err(db_error)?;
            if taken.is_none() {
                handle = requested;
            }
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
        tx.execute(
            r#"UPDATE "User" SET
                 "firstName"=CASE WHEN "firstName"='' THEN $2::text ELSE "firstName" END,
                 "lastName"=CASE WHEN "lastName"='' THEN $3::text ELSE "lastName" END,
                 "pictureUrl"=coalesce(nullif("pictureUrl",''),$4::text),
                 locale=coalesce(locale::text,$5::text)
               WHERE id=$1 AND (
                 ("firstName"='' AND $2::text<>'')
                 OR ("lastName"='' AND $3::text<>'')
                 OR (nullif("pictureUrl",'') IS NULL AND $4::text IS NOT NULL)
                 OR (locale IS NULL AND $5::text IS NOT NULL)
               )"#,
            &[&row.get::<_, i32>(0), &first, &last, &photo, &locale],
        )
        .await
        .map_err(db_error)?;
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

#[cfg(test)]
mod apple_tests;
#[cfg(test)]
mod discovery_checks;
#[cfg(test)]
mod provider_cycle;
#[cfg(test)]
mod tests;
