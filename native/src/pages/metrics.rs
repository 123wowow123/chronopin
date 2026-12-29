use super::*;
use crate::{auth, cookie, db_error};
use axum::{extract::ConnectInfo, routing::post};
use std::net::{IpAddr, SocketAddr};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/{id}/view", post(view))
        .route("/api/pins/impressions", post(impressions))
        .route("/api/pins/popular-queries", post(popular))
}
pub(super) fn visitor(peer: SocketAddr, h: &HeaderMap) -> IpAddr {
    let trusted = std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect::<Vec<_>>();
    crate::extra::client_ip(peer.ip(), h, &trusted)
}
pub(super) fn bot(h: &HeaderMap) -> bool {
    let ua = h
        .get(header::USER_AGENT)
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "bot",
        "crawler",
        "spider",
        "slurp",
        "headlesschrome",
        "preview",
    ]
    .iter()
    .any(|v| ua.contains(v))
}
struct Identity {
    key: String,
    user: Option<i32>,
    cookie: Option<String>,
}
fn anonymous() -> Result<String> {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut stream| stream.read_exact(&mut bytes))
        .map_err(db_error)?;
    bytes[6] = (bytes[6] & 15) | 0x40;
    bytes[8] = (bytes[8] & 63) | 0x80;
    let h = hex::encode(bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
fn valid_vid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
            }
        })
}
impl Identity {
    async fn read(app: &App, h: &HeaderMap) -> Result<Option<Self>> {
        if !auth::same_origin(app, h) {
            return Err(StatusCode::FORBIDDEN);
        }
        if bot(h) {
            return Ok(None);
        }
        let user = auth::viewer(app, h).await?;
        if user > 0 {
            return Ok(Some(Self {
                user: Some(user),
                key: format!("u:{user}"),
                cookie: None,
            }));
        }
        let existing = cookie(h, "vid").filter(|s| valid_vid(s));
        let mut set = None;
        let key = if let Some(key) = existing {
            key
        } else {
            let id = anonymous()?;
            let secure = if app.origin.starts_with("https://") {
                "; Secure"
            } else {
                ""
            };
            set = Some(format!(
                "vid={id}; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly{secure}"
            ));
            id
        };
        Ok(Some(Self {
            user: None,
            key: format!("v:{key}"),
            cookie: set,
        }))
    }
    fn reply(self, body: impl IntoResponse) -> Response {
        let mut response = body.into_response();
        if let Some(value) = self.cookie {
            response
                .headers_mut()
                .append(header::SET_COOKIE, value.parse().expect("UUID cookie"));
        }
        response
    }
}
const EMPTY: StatusCode = StatusCode::NO_CONTENT;
async fn view(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    Path(pin): Path<i32>,
    Query(params): Query<Params>,
) -> Result<Response> {
    if pin <= 0 {
        return Err(BAD);
    }
    let Some(identity) = Identity::read(&app, &h).await? else {
        return Ok(EMPTY.into_response());
    };
    let lang = params
        .get("lang")
        .filter(|s| locale::LANGUAGES.iter().any(|(v, _)| *v == s.as_str()));
    let ip = visitor(peer, &h).to_string();
    let db = app.pool.get().await.map_err(db_error)?;
    let added=db.execute(r#"INSERT INTO "PinView"("pinId",viewer,"userId",ip,locale) SELECT id,$2,$3,$4::text::inet,$5 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL ON CONFLICT DO NOTHING"#,&[&pin,&identity.key,&identity.user,&ip,&lang]).await.map_err(db_error)?;
    let count:i32=db.query_one(r#"SELECT coalesce((SELECT "viewCount"::int FROM "PinBaseCache" WHERE id=$1),(SELECT count(*)::int FROM "PinView" WHERE "pinId"=$1))"#,&[&pin]).await.map_err(db_error)?.get(0);
    drop(db);
    if added > 0 {
        if let Some(user) = identity.user {
            tokio::spawn(async move {
                let Ok(mut db) = app.pool.get().await else {
                    return;
                };
                let Ok(tx) = db.transaction().await else {
                    return;
                };
                if crate::extra::rebuild_user_wiki(&tx, user).await.is_ok() {
                    let _ = tx.commit().await;
                }
            });
        }
    }
    Ok(identity.reply(Json(json!({"viewCount":count}))))
}
async fn impressions(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    let ids = body["ids"]
        .as_array()
        .filter(|a| a.len() <= 200)
        .ok_or(BAD)?
        .iter()
        .map(|n| {
            n.as_u64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|&n| n > 0)
                .ok_or(BAD)
        })
        .collect::<Result<Vec<i32>>>()?;
    let Some(identity) = Identity::read(&app, &h).await? else {
        return Ok(EMPTY.into_response());
    };
    if !ids.is_empty() {
        let db = app.pool.get().await.map_err(db_error)?;
        db.execute(r#"INSERT INTO "PinImpression"("pinId",viewer) SELECT id,$2 FROM "Pin" WHERE id=ANY($1::int[]) AND "utcDeletedDateTime" IS NULL ON CONFLICT DO NOTHING"#,&[&ids,&identity.key]).await.map_err(db_error)?;
    }
    Ok(identity.reply(EMPTY))
}
fn combined(q: &str) -> bool {
    let tokens = search::terms(q);
    if tokens
        .iter()
        .any(|s| s.to_ascii_lowercase().starts_with("pin:"))
    {
        return false;
    }
    if tokens.windows(3).any(|w| w[1].eq_ignore_ascii_case("or")) {
        return true;
    }
    q.contains(' ')
        && tokens.iter().any(|s| {
            s.starts_with(['@', '$'])
                || s.split_once(':').is_some_and(|(k, v)| {
                    !v.is_empty()
                        && matches!(
                            k.to_ascii_lowercase().as_str(),
                            "date"
                                | "updated"
                                | "posted"
                                | "tag"
                                | "category"
                                | "-tag"
                                | "user"
                                | "company"
                                | "person"
                                | "ticker"
                                | "place"
                                | "site"
                                | "confidence"
                                | "platform"
                                | "rated"
                                | "mw"
                                | "power"
                                | "energy"
                                | "acres"
                                | "sqft"
                                | "rating"
                                | "chips"
                                | "water"
                                | "generators"
                                | "cost"
                        )
                })
        })
}
async fn popular(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    let q = body["q"]
        .as_str()
        .filter(|s| s.encode_utf16().count() <= 300 && !s.contains('\0'))
        .ok_or(BAD)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !combined(&q) {
        return Ok(EMPTY.into_response());
    }
    let Some(identity) = Identity::read(&app, &h).await? else {
        return Ok(EMPTY.into_response());
    };
    let db = app.pool.get().await.map_err(db_error)?;
    db.execute(
        r#"INSERT INTO "SearchQueryLog"(query,viewer) VALUES($1,$2) ON CONFLICT DO NOTHING"#,
        &[&q, &identity.key],
    )
    .await
    .map_err(db_error)?;
    Ok(identity.reply(EMPTY))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visitor_key() {
        assert!(valid_vid(&anonymous().unwrap()));
        assert!(!valid_vid(&"-".repeat(36)));
    }
    #[test]
    fn combined_queries_only() {
        for q in ["food OR travel", "place:London book", "@museum art"] {
            assert!(combined(q))
        }
        for q in [
            "pin:2 OR Paris",
            "plain text",
            "tag:Test",
            "OR Paris",
            "user:data pin:4",
        ] {
            assert!(!combined(q))
        }
    }
}
