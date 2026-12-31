use super::*;
use crate::social::actor;
use axum::{
    extract::Path,
    routing::{delete, patch},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::NaiveDate;
use serde_json::Value as V;
const BAD: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/users", get(all).post(signup))
        .route("/api/users/{id}", delete(remove))
        .route("/api/users/me", patch(edit))
        .route("/api/users/handle/check", post(available))
        .route("/api/admin/users", post(batch))
        .route("/api/users/me/verification", post(resend))
        .route("/auth/verify-email", get(verify))
}
fn respond(code: StatusCode, v: V) -> Response {
    (code, [PRIVATE], Json(v)).into_response()
}
fn invalid(code: &str, message: &str) -> V {
    json!({"code":code,"message":message})
}
fn normalize(v: &mut V, creating: bool) -> std::result::Result<(), V> {
    if !v.is_object() {
        return Err(invalid("body", "Expected a user object"));
    }
    for key in ["userName", "firstName", "lastName", "email"] {
        if creating || v.get(key).is_some() {
            let s = v[key].as_str().unwrap_or("").trim();
            if s.is_empty() || s.contains('\0') || s.encode_utf16().count() > 255 {
                return Err(invalid(
                    &format!("{key}.required"),
                    &format!("{key} is required"),
                ));
            }
            if key == "email"
                && (s.len() > 254
                    || !regex::Regex::new(r"^[^\s@]+@[^\s@]+\.[^\s@]+$")
                        .unwrap()
                        .is_match(s))
            {
                return Err(invalid(
                    "email.invalid",
                    "A valid email address is required.",
                ));
            }
            v[key] = json!(s);
        }
    }
    if !v["birthday"].is_null() {
        if v["birthday"] == "" {
            v["birthday"] = V::Null
        } else {
            let raw = v["birthday"].as_str().unwrap_or("");
            let Some(d) = raw
                .parse::<NaiveDate>()
                .ok()
                .filter(|d| d.to_string() == raw)
            else {
                return Err(invalid(
                    "birthday.format",
                    "birthday must be a YYYY-MM-DD day.",
                ));
            };
            if d < NaiveDate::from_ymd_opt(1900, 1, 1).unwrap()
                || d > chrono::Utc::now().date_naive()
            {
                return Err(invalid(
                    "birthday.range",
                    "birthday must fall between 1900-01-01 and today.",
                ));
            }
        }
    }
    if !v["phone"].is_null() {
        let s = v["phone"]
            .as_str()
            .unwrap_or("invalid")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let digits = s.bytes().filter(u8::is_ascii_digit).count();
        if s.is_empty() {
            v["phone"] = V::Null
        } else if s.len() > 32
            || !(7..=15).contains(&digits)
            || !s
                .strip_prefix('+')
                .unwrap_or(&s)
                .bytes()
                .all(|b| b.is_ascii_digit() || b" ().-".contains(&b))
        {
            return Err(invalid(
                "phone.format",
                "phone must be 7 to 15 digits, with an optional leading + and spaces, dashes, dots or brackets between them.",
            ));
        } else {
            v["phone"] = json!(s)
        }
    }
    if v.get("about").is_some() {
        let a = v["about"].as_str().unwrap_or("").trim();
        if a.encode_utf16().count() > 500 {
            return Err(invalid(
                "about.long",
                "The description can be at most 500 characters.",
            ));
        }
        v["about"] = if a.is_empty() { V::Null } else { json!(a) };
    }
    Ok(())
}
fn unique(e: tokio_postgres::Error) -> (StatusCode, V) {
    let body = match e.as_db_error().and_then(|e| e.constraint()) {
        Some("User_email_key") => {
            invalid("emailTaken", "An account with this email already exists.")
        }
        Some("User_userName_key") => invalid("handleTaken", "This user handle is taken."),
        _ => return (db_error(e), invalid("save", "Could not save account.")),
    };
    (StatusCode::CONFLICT, body)
}
async fn available(State(app): State<App>, Json(v): Json<V>) -> Result<Response> {
    let name = v["handle"].as_str().unwrap_or("");
    let db = app.db().await?;
    let free=db.query_opt(r#"SELECT 1 FROM "User" WHERE "userName"=$1::text::citext AND "utcDeletedDateTime" IS NULL"#,&[&name]).await.map_err(db_error)?.is_none();
    Ok(respond(StatusCode::OK, json!({"available":free})))
}
async fn admin(app: &App, h: &HeaderMap, write: bool) -> Result<i32> {
    let id = actor(app, h, write).await?;
    app.db()
        .await?
        .query_opt(
            r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(FORBIDDEN)?;
    Ok(id)
}
async fn all(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    admin(&app, &h, false).await?;
    let db = app.db().await?;
    let rows=db.query(r#"SELECT row_to_json(r) FROM (SELECT id,"userName","firstName","lastName",birthday,phone,about,email,role,provider,"pictureUrl","defaultFilterSpanPreference","themePreference","localePreference","showCardStockPrices","remindBeforeStart","locationLatitude","locationLongitude","locationName","locationFromDevice","emailVerifiedDateTime" FROM "User" WHERE "utcDeletedDateTime" IS NULL ORDER BY id) r"#,&[]).await.map_err(db_error)?;
    Ok(respond(
        StatusCode::OK,
        V::Array(rows.into_iter().map(|r| r.get(0)).collect()),
    ))
}
async fn remove(State(app): State<App>, h: HeaderMap, Path(id): Path<i32>) -> Result<StatusCode> {
    let by = admin(&app, &h, true).await?;
    let db = app.db().await?;
    db.execute(r#"UPDATE "User" SET "utcDeletedDateTime"=now() WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND EXISTS(SELECT FROM "User" WHERE id=$2 AND role='admin' AND "utcDeletedDateTime" IS NULL)"#,&[&id,&by]).await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

// Caller has locked and reauthenticated this exact user. Most related rows
// (including messages, birth data, alerts and push subscriptions) cascade.
// Explicitly remove older records that have no foreign key or just SET NULL.
pub(super) async fn erase_personal_data(
    tx: &deadpool_postgres::Transaction<'_>,
    id: i32,
) -> Result<()> {
    for table in [
        "Favorite",
        "Like",
        "Comment",
        "Click",
        "ShopClick",
        "AdClick",
        "PinView",
        "SavedSearch",
        "PinUpdate",
    ] {
        tx.execute(
            &format!(r#"DELETE FROM "{table}" WHERE "userId"=$1"#),
            &[&id],
        )
        .await
        .map_err(db_error)?;
    }
    let viewer = format!("u:{id}");
    for sql in [
        r#"DELETE FROM "PinImpression" WHERE viewer=$1"#,
        r#"DELETE FROM "SearchQueryLog" WHERE viewer=$1"#,
        r#"DELETE FROM "AdUniqueViewer" WHERE "viewerKey"=$1"#,
    ] {
        tx.execute(sql, &[&viewer]).await.map_err(db_error)?;
    }
    tx.execute(
        r#"DELETE FROM "PinReference" WHERE "addedByUserId"=$1"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    let pins: Vec<i32> = tx
        .query(
            r#"SELECT id FROM "Pin" WHERE "userId"=$1 FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .iter()
        .map(|row| row.get(0))
        .collect();
    if !pins.is_empty() {
        // Keep media linked from another author's pin.
        tx.execute(r#"DELETE FROM "Medium" m WHERE EXISTS (
            SELECT 1 FROM "PinMedium" x WHERE x."mediumId"=m.id AND x."pinId"=ANY($1))
            AND NOT EXISTS (SELECT 1 FROM "PinMedium" x WHERE x."mediumId"=m.id AND x."pinId"<>ALL($1))"#, &[&pins]).await.map_err(db_error)?;
        for table in [
            "PinMedium",
            "Merchant",
            "PinReference",
            "PinTranslation",
            "Favorite",
            "Like",
            "Comment",
            "Notification",
        ] {
            tx.execute(
                &format!(r#"DELETE FROM "{table}" WHERE "pinId"=ANY($1)"#),
                &[&pins],
            )
            .await
            .map_err(db_error)?;
        }
        tx.execute(r#"DELETE FROM "Pin" WHERE id=ANY($1)"#, &[&pins])
            .await
            .map_err(db_error)?;
    }
    tx.execute(r#"DELETE FROM "User" WHERE id=$1"#, &[&id])
        .await
        .map_err(db_error)?;
    Ok(())
}
fn signed(app: &App, id: i32, role: String, hash: &str) -> Result<Response> {
    let secret = app.secret.as_deref().ok_or(OFF)?;
    let (token, cookie) = session(app, secret, id, role, fingerprint(secret, hash))?;
    Ok((
        [PRIVATE, ("set-cookie", &cookie)],
        Json(json!({"token":token})),
    )
        .into_response())
}
struct Created {
    summary: V,
    id: i32,
    hash: String,
}
type Failure = (StatusCode, V);
async fn create(app: &App, mut v: V, by: Option<i32>) -> std::result::Result<Created, Failure> {
    normalize(&mut v, true).map_err(|body| (BAD, body))?;
    let fail = |s| (s, invalid("save", "Could not save account."));
    let generated = by.is_some() && v["password"].is_null();
    let raw = if generated {
        URL_SAFE_NO_PAD.encode(crate::random::bytes::<15>().map_err(fail)?)
    } else {
        v["password"].as_str().unwrap_or("").to_owned()
    };
    if !(3..=256).contains(&raw.encode_utf16().count()) {
        return Err((
            BAD,
            invalid(
                "password.invalid",
                "Password must be between 3 and 256 characters.",
            ),
        ));
    }
    let role = if by.is_none() || v["role"].is_null() {
        "user"
    } else {
        v["role"].as_str().unwrap_or_default()
    };
    if !matches!(role, "user" | "admin")
        || by.is_some() && !v["emailVerified"].is_null() && !v["emailVerified"].is_boolean()
    {
        return Err((
            BAD,
            invalid(
                "account.invalid",
                "Invalid role or email verification flag.",
            ),
        ));
    }
    let verified = by.is_some() && v["emailVerified"] != false;
    let password = raw.clone();
    let (hash, salt) = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|_| fail(OFF))?
        .map_err(fail)?;
    let mut db = app.db().await.map_err(fail)?;
    let tx = db.transaction().await.map_err(unique)?;
    if let Some(admin) = by {
        tx.query_opt(r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&admin]).await.map_err(unique)?.ok_or_else(||fail(FORBIDDEN))?;
    }
    let id:i32=tx.query_one(r#"INSERT INTO "User" ("userName","firstName","lastName",birthday,phone,email,password,salt,role,provider,"emailVerifiedDateTime")
 VALUES ($1::text::citext,$2,$3,$4::text::date,$5,$6::text::citext,$7,$8,$9,'local',CASE WHEN $10::boolean THEN now() END) RETURNING id"#,
 &[&v["userName"].as_str(),&v["firstName"].as_str(),&v["lastName"].as_str(),&v["birthday"].as_str(),&v["phone"].as_str(),&v["email"].as_str(),&hash,&salt,&role,&verified]).await.map_err(unique)?.get(0);
    let mut summary = json!({"id":id,"email":v["email"],"userName":v["userName"],"role":role,"emailVerified":verified});
    if let Some(admin) = by {
        tx.execute(r#"INSERT INTO "AdminAudit" ("userId",action,"table","key","after") VALUES ($1,'insert','User',$2,$3)"#,&[&admin,&json!({"id":id}),&summary]).await.map_err(unique)?;
    }
    tx.commit().await.map_err(unique)?;
    if generated {
        summary["password"] = json!(raw)
    }
    Ok(Created { summary, id, hash })
}
async fn signup(
    State(app): State<App>,
    h: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(v): Json<V>,
) -> Result<Response> {
    if !same_origin(&app, &h) {
        return Err(FORBIDDEN);
    }
    app.secret.as_ref().ok_or(OFF)?;
    let ip = crate::client_ip::canonical(peer.ip(), &h);
    throttle::claim(&app, "signup", &ip.to_string(), 15, 3600).await?;
    let created = match create(&app, v, None).await {
        Ok(c) => c,
        Err((status, v)) => return Ok(respond(status, v)),
    };
    queue(&app, created.id, &created.summary["email"]);
    signed(&app, created.id, "user".into(), &created.hash)
}
pub(crate) async fn batch(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<V>,
) -> Result<Response> {
    let by = admin(&app, &h, true).await?;
    let items = v["users"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(&v));
    if items.is_empty() || items.len() > 50 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut status = StatusCode::CREATED;
    let mut results = vec![];
    for (i, item) in items.iter().enumerate() {
        let mut row = match create(&app, item.clone(), Some(by)).await {
            Ok(c) => c.summary,
            Err((_, v)) => {
                status = StatusCode::MULTI_STATUS;
                json!({"error":v["message"],"code":v["code"]})
            }
        };
        row["index"] = json!(i);
        results.push(row)
    }
    Ok(respond(status, json!({"results":results})))
}
async fn edit(State(app): State<App>, h: HeaderMap, Json(mut v): Json<V>) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    if let Err(e) = normalize(&mut v, false) {
        return Ok(respond(BAD, e));
    }
    let db = app.db().await?;
    let row=db.query_opt(r#"WITH old AS (SELECT id,email FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE)
 UPDATE "User" u SET "userName"=coalesce(($2::jsonb->>'userName')::citext,u."userName"),
 "firstName"=coalesce($2->>'firstName',u."firstName"),"lastName"=coalesce($2->>'lastName',u."lastName"),
 birthday=CASE WHEN $2 ? 'birthday' THEN ($2->>'birthday')::date ELSE u.birthday END,
 phone=CASE WHEN $2 ? 'phone' THEN $2->>'phone' ELSE u.phone END,
 about=CASE WHEN $2 ? 'about' THEN $2->>'about' ELSE u.about END,
 email=coalesce(($2->>'email')::citext,u.email),
 "emailVerifiedDateTime"=CASE WHEN $2 ? 'email' AND old.email IS DISTINCT FROM ($2->>'email')::citext THEN NULL ELSE u."emailVerifiedDateTime" END,
 "utcUpdatedDateTime"=now() FROM old WHERE old.id=u.id RETURNING u.role::text,u.password::text,old.email IS DISTINCT FROM u.email"#,&[&id,&v]).await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => return Err(StatusCode::UNAUTHORIZED),
        Err(e) => {
            let (s, v) = unique(e);
            return Ok(respond(s, v));
        }
    };
    if row.get::<_, bool>(2) {
        queue(&app, id, &v["email"])
    }
    signed(
        &app,
        id,
        row.get(0),
        &row.get::<_, Option<String>>(1).unwrap_or_default(),
    )
}

#[derive(Serialize, Deserialize)]
struct Confirmation {
    purpose: String,
    id: i32,
    email: String,
    iat: i64,
    exp: i64,
}
fn link(app: &App, id: i32, email: &str) -> Result<String> {
    let now = chrono::Utc::now().timestamp();
    let token = encode(
        &Header::new(Algorithm::HS256),
        &Confirmation {
            purpose: "verify-email".into(),
            id,
            email: email.to_owned(),
            iat: now,
            exp: now + 259200,
        },
        &EncodingKey::from_secret(app.secret.as_deref().ok_or(OFF)?.as_bytes()).map_err(|_| OFF)?,
    )
    .map_err(|_| OFF)?;
    Ok(format!("{}/auth/verify-email?token={token}", app.origin))
}
async fn deliver(app: &App, id: i32, email: &str) -> Result<()> {
    let link = link(app, id, email)?;
    let Ok(api_key) = std::env::var("RESEND_API_KEY") else {
        // Explicit local development mode only. A verification URL is a bearer credential.
        if std::env::var("CHRONOPIN_LOCAL_MAIL").as_deref() == Ok("1")
            && app.origin.starts_with("http://127.0.0.1:")
        {
            eprintln!("Local verification link for account {id} {link}");
            return Ok(());
        }
        return Err(OFF);
    };
    if api_key.is_empty() {
        return Err(OFF);
    }
    let from =
        std::env::var("EMAIL_FROM").unwrap_or_else(|_| "Chronopin <noreply@chronopin.com>".into());
    let payload = json!({"from":from,"to":[email],"subject":"Confirm your Chronopin email address","text":format!("Confirm your Chronopin email address within three days.\n\n{link}\n\nIf you did not sign up, you can ignore this message.")});
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|_| OFF)?
        .post("https://api.resend.com/emails")
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|_| OFF)?
        .error_for_status()
        .map_err(|_| OFF)?;
    Ok(())
}
fn queue(app: &App, id: i32, email: &V) {
    let Some(email) = email.as_str().map(str::to_owned) else {
        return;
    };
    let app = app.clone();
    tokio::spawn(async move {
        if deliver(&app, id, &email).await.is_err() {
            eprintln!("Account verification delivery unavailable for user {id}")
        }
    });
}
async fn resend(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let id = actor(&app, &h, true).await?;
    let db = app.db().await?;
    let row=db.query_opt(r#"SELECT email::text,"emailVerifiedDateTime" IS NOT NULL FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.ok_or(StatusCode::UNAUTHORIZED)?;
    drop(db);
    let email = row.get::<_, Option<String>>(0).unwrap_or_default();
    if row.get::<_, bool>(1) || email.is_empty() {
        return Ok(respond(StatusCode::OK, json!({"verified":true})));
    }
    let reservation = match throttle::claim(&app, "verify", &id.to_string(), 1, 60).await {
        Ok(ticket) => ticket,
        Err(StatusCode::TOO_MANY_REQUESTS) => {
            return Ok(respond(
                StatusCode::TOO_MANY_REQUESTS,
                invalid(
                    "emailVerifyTooSoon",
                    "A confirmation email was just sent. Try again in a minute.",
                ),
            ));
        }
        Err(e) => return Err(e),
    };
    if let Err(e) = deliver(&app, id, &email).await {
        reservation.release(&app).await?;
        return Err(e);
    }
    Ok(respond(StatusCode::OK, json!({"sent":true})))
}
async fn verify(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    let secret = app.secret.as_deref().ok_or(OFF)?;
    let result = decode::<Confirmation>(
        q.get("token").map_or("", String::as_str),
        &DecodingKey::from_secret(secret.as_bytes()).map_err(|_| OFF)?,
        &validation,
    );
    let status = match result {
        Ok(data) if data.claims.purpose == "verify-email" && data.claims.id > 0 => {
            let db = app.db().await?;
            let n=db.execute(r#"UPDATE "User" SET "emailVerifiedDateTime"=coalesce("emailVerifiedDateTime",now()) WHERE id=$1 AND email=$2::text::citext AND "utcDeletedDateTime" IS NULL"#,&[&data.claims.id,&data.claims.email]).await.map_err(db_error)?;
            if n == 1 { "ok" } else { "invalid" }
        }
        Err(e) if matches!(e.kind(), jsonwebtoken::errors::ErrorKind::ExpiredSignature) => {
            "expired"
        }
        _ => "invalid",
    };
    Ok((
        StatusCode::FOUND,
        [
            PRIVATE,
            (
                "location",
                &format!("{}/verify-email?status={status}", app.origin),
            ),
            ("referrer-policy", "no-referrer"),
        ],
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation() {
        for mut v in [
            json!({"birthday":"2023-02-29"}),
            json!({"birthday":"1880-01-01"}),
            json!({"phone":"++1234567"}),
            json!({"email":"a@a"}),
            json!({"about":"a".repeat(501)}),
        ] {
            assert!(normalize(&mut v, false).is_err())
        }
        let mut v = json!({"birthday":"2004-02-29","phone":" +1  123 456 7890 ","about":" "});
        normalize(&mut v, false).unwrap();
        assert_eq!(v["phone"], "+1 123 456 7890");
        assert!(v["about"].is_null());
    }
}
