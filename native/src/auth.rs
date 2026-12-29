use crate::{App, cookie, db_error};
use axum::{
    Json, Router,
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{LazyLock, Mutex},
    time::Instant,
};
use subtle::ConstantTimeEq;
type Result<T> = std::result::Result<T, StatusCode>;
const OFF: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const PRIVATE: (&str, &str) = ("cache-control", "private, no-store");
mod account;
pub(crate) use account::batch;
mod digest;
mod oauth;
mod throttle;
pub(crate) fn providers() -> Vec<&'static str> {
    oauth::enabled()
}
pub(crate) mod birth;
pub fn routes() -> Router<App> {
    Router::new()
        .merge(account::routes())
        .merge(oauth::routes())
        .merge(digest::routes())
        .route("/auth/local", post(login))
        .route(
            "/api/users/{id}/password",
            axum::routing::put(change_password),
        )
        .route("/api/users/me/birth", get(birth::read).put(birth::write))
        .route("/api/users/me", get(me))
        .route("/logout", get(logout).post(logout))
}
#[derive(Serialize, Deserialize, Clone)]
struct Claims {
    id: i32,
    role: String,
    iat: i64,
    exp: i64,
    ph: String,
}
fn fingerprint(secret: &str, password: &str) -> String {
    let mut mac =
        Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("valid HMAC key length");
    mac.update(if password.is_empty() {
        b"no-password"
    } else {
        password.as_bytes()
    });
    hex::encode(&mac.finalize().into_bytes()[..8])
}
fn claims(raw: &str, secret: &str) -> Option<Claims> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    decode::<Claims>(
        raw,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .ok()
    .map(|token| token.claims)
    .filter(|c| c.id > 0)
}
pub async fn viewer(app: &App, h: &HeaderMap) -> Result<i32> {
    let token = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
        .map(str::to_owned)
        .or_else(|| cookie(h, "token"));
    let (Some(raw), Some(secret)) = (token, app.secret.as_deref()) else {
        return Ok(0);
    };
    let Some(c) = claims(&raw, secret) else {
        return Ok(0);
    };
    let db = app.pool.get().await.map_err(db_error)?;
    let row = db
        .query_opt(
            r#"SELECT password::text FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
            &[&c.id],
        )
        .await
        .map_err(db_error)?;
    let Some(row) = row else { return Ok(0) };
    let pw = row.get::<_, Option<String>>(0).unwrap_or_default();
    Ok(
        if fingerprint(secret, &pw)
            .as_bytes()
            .ct_eq(c.ph.as_bytes())
            .into()
        {
            c.id
        } else {
            0
        },
    )
}
pub fn same_origin(app: &App, headers: &HeaderMap) -> bool {
    let origin = headers.get("origin").or_else(|| headers.get("referer"));
    let matches = origin.is_none_or(|h| {
        h.to_str()
            .ok()
            .and_then(|u| url::Url::parse(u).ok())
            .is_some_and(|u| u.origin().ascii_serialization() == *app.origin)
    });
    matches
        && headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "same-origin" || v == "none")
}
fn check_password(raw: &str, stored: &str, salt: &str) -> bool {
    let (n, hash) = if let Some(s) = stored.strip_prefix("pbkdf2$") {
        let Some((n, h)) = s.split_once('$') else {
            return false;
        };
        (n.parse::<u32>().unwrap_or_default(), h)
    } else {
        (10000, stored)
    };
    if !(10000..=2000000).contains(&n)
        || raw.is_empty()
        || raw.encode_utf16().count() > 256
        || salt.is_empty()
    {
        return false;
    }
    let Ok(bytes) = STANDARD.decode(salt) else {
        return false;
    };
    let mut key = [0; 64];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(raw.as_bytes(), &bytes, n, &mut key);
    STANDARD
        .encode(key)
        .as_bytes()
        .ct_eq(hash.as_bytes())
        .into()
}
type Limits = HashMap<String, (Instant, u32)>;
static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) fn limit(key: String, max: u32, window: u64) -> Result<()> {
    let mut limits = LIMITS.lock().map_err(|_| OFF)?;
    if limits.len() >= 10000 {
        limits.retain(|_, (t, _)| t.elapsed().as_secs() < 3600);
    }
    if limits.len() >= 10000 {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    let slot = limits.entry(key).or_insert((Instant::now(), 0));
    if slot.0.elapsed().as_secs() >= window {
        *slot = (Instant::now(), 0)
    }
    if slot.1 >= max {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    slot.1 += 1;
    Ok(())
}
async fn login(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    if !same_origin(&app, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let secret = app.secret.as_deref().ok_or(OFF)?;
    let email = body["email"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
        .chars()
        .take(254)
        .collect::<String>();
    let raw = body["password"].as_str().unwrap_or_default().to_owned();
    let ip = crate::region_limit::visitor(peer.ip(), &h);
    throttle::claim(&app, "ip", &ip.to_string(), 25, 900).await?;
    throttle::claim(&app, "email", &email, 15, 900).await?;
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_opt(r#"SELECT id,password::text,salt::text,role::text FROM "User" WHERE email=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,&[&email]).await.map_err(db_error)?;
    drop(db);
    let pw = row
        .as_ref()
        .and_then(|r| r.get::<_, Option<String>>(1))
        .unwrap_or_default();
    let salt = row
        .as_ref()
        .and_then(|r| r.get::<_, Option<String>>(2))
        .unwrap_or_default();
    let ph = fingerprint(secret, &pw);
    let valid = tokio::task::spawn_blocking(move || {
        if pw.is_empty() || salt.is_empty() {
            let _ = check_password(&raw, "pbkdf2$210000$invalid", "WlpaWlpaWlpaWlpaWlpaWg==");
            false
        } else {
            check_password(&raw, &pw, &salt)
        }
    })
    .await
    .map_err(|_| OFF)?;
    if !valid {
        let (code, msg) = if row.is_none() {
            ("emailNotRegistered", "This email is not registered.")
        } else {
            ("wrongPassword", "This password is not correct.")
        };
        return Ok((
            StatusCode::UNAUTHORIZED,
            [PRIVATE],
            Json(json!({"code":code,"message":msg})),
        )
            .into_response());
    }
    let row = row.ok_or(OFF)?;
    let (token, value) = session(&app, secret, row.get(0), row.get(3), ph)?;
    Ok((
        [PRIVATE, ("set-cookie", &value)],
        Json(json!({"token":token})),
    )
        .into_response())
}

fn session(app: &App, secret: &str, id: i32, role: String, ph: String) -> Result<(String, String)> {
    let now = chrono::Utc::now().timestamp();
    let payload = Claims {
        id,
        role,
        ph,
        iat: now,
        exp: now + 18000,
    };
    let token = encode(
        &Header::new(Algorithm::HS256),
        &payload,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|_| OFF)?;
    let secure = if app.origin.starts_with("https:") {
        "; Secure"
    } else {
        ""
    };
    let value = format!("token={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=18000{secure}");
    Ok((token, value))
}

async fn change_password(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    use std::io::Read;
    if !same_origin(&app, &h) {
        return Err(StatusCode::FORBIDDEN);
    }
    let id = viewer(&app, &h).await?;
    if id == 0 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    throttle::claim(&app, "pwd", &id.to_string(), 10, 900).await?;
    let old = body["oldPassword"]
        .as_str()
        .filter(|p| !p.is_empty())
        .ok_or(StatusCode::FORBIDDEN)?
        .to_owned();
    let Some(new) = body["newPassword"]
        .as_str()
        .filter(|p| (3..=256).contains(&p.encode_utf16().count()))
        .map(str::to_owned)
    else {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            [PRIVATE],
            Json(json!({"message":"New password must be between 3 and 256 characters."})),
        )
            .into_response());
    };
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_opt(r#"SELECT password::text,salt::text FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.ok_or(StatusCode::FORBIDDEN)?;
    drop(db);
    let hash = row
        .get::<_, Option<String>>(0)
        .ok_or(StatusCode::FORBIDDEN)?;
    let salt = row
        .get::<_, Option<String>>(1)
        .ok_or(StatusCode::FORBIDDEN)?;
    let (previous, encoded, salt) = tokio::task::spawn_blocking(move || {
        if !check_password(&old, &hash, &salt) {
            return Err(StatusCode::FORBIDDEN);
        }
        let mut salt = [0u8; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut salt))
            .map_err(|_| OFF)?;
        let mut key = [0; 64];
        pbkdf2::pbkdf2_hmac::<sha2::Sha512>(new.as_bytes(), &salt, 210000, &mut key);
        Ok((
            hash,
            format!("pbkdf2$210000${}", STANDARD.encode(key)),
            STANDARD.encode(salt),
        ))
    })
    .await
    .map_err(|_| OFF)??;
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_opt(r#"UPDATE "User" SET password=$2,salt=$3 WHERE id=$1 AND password::text=$4 AND "utcDeletedDateTime" IS NULL RETURNING role::text"#,&[&id,&encoded,&salt,&previous]).await.map_err(db_error)?.ok_or(StatusCode::CONFLICT)?;
    let secret = app.secret.as_deref().ok_or(OFF)?;
    let (_, value) = session(&app, secret, id, row.get(0), fingerprint(secret, &encoded))?;
    Ok((StatusCode::NO_CONTENT, [PRIVATE, ("set-cookie", &value)]).into_response())
}

async fn me(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    let id = viewer(&app, &headers).await?;
    let mut body = Value::Null;
    if id > 0 {
        let db = app.pool.get().await.map_err(db_error)?;
        let row=db.query_opt(r#"SELECT row_to_json(profile) FROM (SELECT id,"userName","firstName","lastName",birthday,phone,about,email,role,provider,"pictureUrl","defaultFilterSpanPreference","themePreference","localePreference","showCardStockPrices","remindBeforeStart","locationLatitude","locationLongitude","locationName","locationFromDevice","emailVerifiedDateTime" FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL) profile"#,&[&id]).await.map_err(db_error)?;
        if let Some(r) = row {
            body = r.get(0);
            let flags = db
                .query_one(include_str!("../sql/access.sql"), &[&id])
                .await
                .map_err(db_error)?;
            if flags.get::<_, bool>(0) {
                body["adFree"] = json!(true);
            }
            if body["role"] == "admin" || flags.get::<_, bool>(1) {
                body["premium"] = json!(true);
            }
        }
    }
    Ok(([PRIVATE], Json(body)).into_response())
}
async fn logout(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response> {
    let target = q
        .get("referrer")
        .filter(|s| {
            s.starts_with('/')
                && !s.starts_with("//")
                && !s.contains('\\')
                && !s.chars().any(char::is_control)
        })
        .map(String::as_str)
        .unwrap_or("/");
    let mut r = (StatusCode::FOUND, [PRIVATE, ("location", target)]).into_response();
    if same_origin(&app, &headers) {
        r.headers_mut().insert(
            "set-cookie",
            "token=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
                .parse()
                .unwrap(),
        );
    }
    Ok(r)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_credentials() {
        assert!(!check_password("anything", "pbkdf2$1$invalid", "Zm9v"));
        assert!(!check_password("", "", ""));
    }
    #[test]
    fn verify_session() {
        let key = "local test signing key for a single unit test";
        let now = chrono::Utc::now().timestamp();
        let c = Claims {
            id: 5,
            role: "user".into(),
            iat: now,
            exp: now + 500,
            ph: fingerprint(key, "fixture"),
        };
        let t = encode(
            &Header::default(),
            &c,
            &EncodingKey::from_secret(key.as_bytes()),
        )
        .unwrap();
        assert_eq!(claims(&t, key).unwrap().id, 5);
        assert!(claims(&t, "unrelated test key").is_none());
        assert!(claims("invalid", key).is_none());
    }
}
