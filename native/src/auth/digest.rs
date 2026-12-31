use super::*;
use axum::{extract::Path, response::Html};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/auth/digest-unsubscribe", get(opt_out).post(opt_out))
        .route("/api/digest/{id}/open", get(open))
        .route("/api/digest/{id}/click", get(click))
}
fn subscriber(token: &str, secret: &str) -> Option<i32> {
    let mut v = Validation::new(Algorithm::HS256);
    v.required_spec_claims.clear();
    let data = decode::<Value>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()).ok()?,
        &v,
    )
    .ok()?
    .claims;
    if data["purpose"] != "digest-unsubscribe" {
        return None;
    }
    i32::try_from(data["id"].as_i64()?).ok().filter(|n| *n > 0)
}
async fn opt_out(
    State(app): State<App>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response> {
    let user = q
        .get("token")
        .and_then(|s| subscriber(s, app.secret.as_deref()?));
    let (status, title, text) = if let Some(id) = user {
        let db = app.db().await?;
        db.execute(r#"INSERT INTO "DigestSubscription" ("userId",enabled) VALUES($1,false) ON CONFLICT ("userId") DO UPDATE SET enabled=false,"utcUpdatedDateTime"=now()"#,&[&id]).await.map_err(db_error)?;
        (
            StatusCode::OK,
            "You are unsubscribed",
            "You can turn the weekly email back on in notification settings.",
        )
    } else {
        (
            StatusCode::BAD_REQUEST,
            "This link did not work",
            "Use the unsubscribe link in your latest weekly email.",
        )
    };
    Ok((status,[PRIVATE],Html(format!(r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex"><title>{title}</title><main><h1>{title}</h1><p>{text}</p><a href="/profile/notifications">Notification settings</a></main></html>"#))).into_response())
}
async fn open(State(app): State<App>, Path(id): Path<String>) -> Response {
    if let Some(id) = id.parse::<i32>().ok().filter(|n| *n > 0)
        && let Ok(db) = app.pool.get().await
    {
        let _=db.execute(r#"UPDATE "DigestSend" SET "openCount"="openCount"+1,"utcOpenedDateTime"=coalesce("utcOpenedDateTime",now()) WHERE id=$1 AND status='sent'"#,&[&id]).await;
    }
    (
        [PRIVATE, ("content-type", "image/gif")],
        STANDARD
            .decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7")
            .unwrap(),
    )
        .into_response()
}
async fn click(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let path = q
        .get("to")
        .map(String::as_str)
        .filter(|s| {
            s.starts_with('/')
                && !s.starts_with("//")
                && s.len() <= 500
                && !s.contains('\\')
                && !s.chars().any(|c| c.is_control() || c.is_whitespace())
        })
        .unwrap_or("/");
    if let Some(id) = id.parse::<i32>().ok().filter(|n| *n > 0)
        && let Ok(db) = app.pool.get().await
    {
        let _=db.execute(r#"WITH clicked AS (UPDATE "DigestSend" SET "clickCount"="clickCount"+1,"utcClickedDateTime"=coalesce("utcClickedDateTime",now()) WHERE id=$1 AND status='sent' RETURNING id) INSERT INTO "DigestClick" ("sendId",path) SELECT id,$2 FROM clicked"#,&[&id,&path]).await;
    }
    let location = url::Url::parse(&format!("{}{path}", app.origin))
        .map(String::from)
        .unwrap_or_else(|_| "/".into());
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}
#[test]
fn purpose_is_required() {
    let secret = "a local test secret";
    for (purpose, result) in [
        ("digest-unsubscribe", Some(123)),
        ("email-verification", None),
    ] {
        let token = encode(
            &Header::default(),
            &json!({"id":123,"purpose":purpose}),
            &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
        )
        .unwrap();
        assert_eq!(subscriber(&token, secret), result);
    }
}
