// All writes derive the actor from the session and run only after the origin
// check. Related watch and notification changes commit in one transaction.
use crate::{App, auth, db_error, timeline};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode as S, Uri},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::{Value, json};
use std::collections::HashMap;
type Result<T> = std::result::Result<T, S>;
fn reply(status: S, v: Value) -> Response {
    (status, [("cache-control", "private, no-store")], Json(v)).into_response()
}
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/pins/liked", get(among))
        .route("/api/pins/watched", get(among))
        .route("/api/users/me/blocks", get(mine))
        .route("/api/users/me/company-blocks", get(mine))
        .route("/api/users/me/not-interested", get(mine))
        .route("/api/notifications/read", post(read_all))
        .route("/api/pins/{id}/favorite", post(change).delete(change))
        .route("/api/pins/{id}/like", post(change).delete(change))
        .route("/api/pins/{id}/not-interested", put(change).delete(change))
        .route(
            "/api/pins/{id}/thread-watch",
            get(change).post(change).delete(change),
        )
        .route(
            "/api/users/{id}/follow",
            get(relation).post(relation).delete(relation),
        )
        .route(
            "/api/companies/{id}/follow",
            get(relation).post(relation).delete(relation),
        )
        .route("/api/users/{id}/block", put(relation).delete(relation))
        .route("/api/companies/{id}/block", put(relation).delete(relation))
}
pub async fn actor(app: &App, h: &HeaderMap, write: bool) -> Result<i32> {
    if write && !auth::same_origin(app, h) {
        return Err(S::FORBIDDEN);
    }
    let id = auth::viewer(app, h).await?;
    if id == 0 {
        return Err(S::UNAUTHORIZED);
    }
    Ok(id)
}
async fn among(
    State(app): State<App>,
    uri: Uri,
    h: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Response> {
    let ids = q
        .get("ids")
        .into_iter()
        .flat_map(|s| s.split(','))
        .filter_map(|s| s.trim().parse::<i32>().ok())
        .filter(|id| *id > 0)
        .collect::<Vec<_>>();
    if ids.len() > 500 {
        return Err(S::BAD_REQUEST);
    }
    let user = auth::viewer(&app, &h).await?;
    let liked = uri.path().ends_with("/liked");
    let mut found = Vec::<i32>::new();
    let mut reactions = serde_json::Map::new();
    if user > 0 && !ids.is_empty() {
        let db = app.db().await?;
        let sql = if liked {
            r#"SELECT "pinId",reaction::text FROM "Like" WHERE "userId"=$1 AND "pinId"=ANY($2::integer[]) AND "utcDeletedDateTime" IS NULL"#
        } else {
            r#"SELECT "pinId" FROM "Favorite" WHERE "userId"=$1 AND "pinId"=ANY($2::integer[]) AND "utcDeletedDateTime" IS NULL"#
        };
        for row in db.query(sql, &[&user, &ids]).await.map_err(db_error)? {
            let id: i32 = row.get(0);
            found.push(id);
            if liked {
                reactions.insert(id.to_string(), row.get::<_, String>(1).into());
            }
        }
    }
    Ok(reply(
        S::OK,
        if liked {
            json!({"liked":found,"reactions":reactions})
        } else {
            json!({"watched":found})
        },
    ))
}
async fn mine(State(app): State<App>, uri: Uri, h: HeaderMap) -> Result<Response> {
    let user = actor(&app, &h, false).await?;
    let db = app.db().await?;
    let sql = match uri.path() {
        "/api/users/me/blocks" => {
            r#"SELECT row_to_json(r) FROM (SELECT u.id,u."userName",u."pictureUrl",b."utcCreatedDateTime" FROM "UserBlock" b JOIN "User" u ON u.id=b."blockedId" AND u."utcDeletedDateTime" IS NULL WHERE b."blockerId"=$1 ORDER BY b."utcCreatedDateTime" DESC) r"#
        }
        "/api/users/me/company-blocks" => {
            r#"SELECT row_to_json(r) FROM (SELECT c.id,c.name,c."logoUrl",b."utcCreatedDateTime" FROM "CompanyBlock" b JOIN "Company" c ON c.id=b."companyId" WHERE b."userId"=$1 ORDER BY b."utcCreatedDateTime" DESC) r"#
        }
        _ => r#"SELECT to_json("pinId") FROM "PinNotInterested" WHERE "userId"=$1"#,
    };
    let values = db
        .query(sql, &[&user])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get::<_, Value>(0))
        .collect();
    Ok(reply(S::OK, Value::Array(values)))
}
async fn read_all(State(app): State<App>, h: HeaderMap) -> Result<S> {
    let user = actor(&app, &h, true).await?;
    app.db().await?.execute(r#"UPDATE "Notification" SET "utcReadDateTime"=now() WHERE "userId"=$1 AND "utcReadDateTime" IS NULL AND "utcDeletedDateTime" IS NULL"#,&[&user]).await.map_err(db_error)?;
    Ok(S::NO_CONTENT)
}
async fn change(
    State(app): State<App>,
    Path(id): Path<i32>,
    uri: Uri,
    method: Method,
    h: HeaderMap,
    body: Option<Json<Value>>,
) -> Result<Response> {
    let user = if method == Method::GET {
        auth::viewer(&app, &h).await?
    } else {
        actor(&app, &h, true).await?
    };
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    let on = method != Method::DELETE;
    let thread = uri.path().ends_with("/thread-watch");
    let ids = if thread {
        tx.query(r#"WITH RECURSIVE chain AS (
  SELECT id,"parentId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL UNION
  SELECT p.id,p."parentId" FROM chain c JOIN "Pin" p ON p.id=c."parentId" OR p."parentId"=c.id WHERE p."utcDeletedDateTime" IS NULL
  ) SELECT id FROM chain ORDER BY id"#,&[&id]).await.map_err(db_error)?.into_iter().map(|r|r.get::<_,i32>(0)).collect::<Vec<_>>()
    } else {
        vec![id]
    };
    if method == Method::GET {
        let watching = user > 0
            && tx
                .query_opt(
                    r#"SELECT 1 FROM "ThreadWatch" WHERE "userId"=$1 AND "pinId"=ANY($2) LIMIT 1"#,
                    &[&user, &ids],
                )
                .await
                .map_err(db_error)?
                .is_some();
        return Ok(reply(S::OK, json!({"watching":watching})));
    }
    if ids.is_empty()
        || tx
            .query_opt(
                r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE"#,
                &[&id],
            )
            .await
            .map_err(db_error)?
            .is_none()
    {
        return Err(S::NOT_FOUND);
    }
    if uri.path().ends_with("/not-interested") {
        let sql = if on {
            r#"INSERT INTO "PinNotInterested" ("userId","pinId") VALUES($1,$2) ON CONFLICT DO NOTHING"#
        } else {
            r#"DELETE FROM "PinNotInterested" WHERE "userId"=$1 AND "pinId"=$2"#
        };
        let changed = tx.execute(sql, &[&user, &id]).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        return Ok(if on {
            reply(
                if changed > 0 { S::CREATED } else { S::OK },
                json!({"pinId":id,"notInterested":true}),
            )
        } else {
            S::NO_CONTENT.into_response()
        });
    }
    if uri.path().ends_with("/like") {
        if on {
            let Json(body) = body.ok_or(S::BAD_REQUEST)?;
            let reaction = body
                .get("reaction")
                .filter(|v| !v.is_null())
                .map(|v| v.as_str().unwrap_or(""))
                .unwrap_or("love");
            if !matches!(reaction, "love" | "like" | "haha" | "wow" | "sad" | "angry") {
                return Err(S::BAD_REQUEST);
            }
            let like = body["like"].as_bool().unwrap_or(true);
            tx.execute(r#"INSERT INTO "Like" ("userId","pinId","like",reaction,"utcCreatedDateTime") VALUES($1,$2,$3,$4,now()) ON CONFLICT ("userId","pinId") DO UPDATE SET "like"=$3,reaction=$4,"utcUpdatedDateTime"=now(),"utcDeletedDateTime"=NULL"#,&[&user,&id,&like,&reaction]).await.map_err(db_error)?;
        } else {
            tx.execute(
                r#"UPDATE "Like" SET "utcDeletedDateTime"=now() WHERE "userId"=$1 AND "pinId"=$2"#,
                &[&user, &id],
            )
            .await
            .map_err(db_error)?;
        }
    } else {
        if thread {
            if on {
                tx.execute(r#"INSERT INTO "ThreadWatch" ("userId","pinId") VALUES($1,$2) ON CONFLICT DO NOTHING"#,&[&user,&id]).await.map_err(db_error)?;
            } else {
                tx.execute(
                    r#"DELETE FROM "ThreadWatch" WHERE "userId"=$1 AND "pinId"=ANY($2)"#,
                    &[&user, &ids],
                )
                .await
                .map_err(db_error)?;
            }
        }
        if on {
            tx.execute(r#"INSERT INTO "Favorite" ("userId","pinId","utcCreatedDateTime") SELECT $1::int,unnest($2::int[]),now() ON CONFLICT ("userId","pinId") DO UPDATE SET "utcUpdatedDateTime"=now(),"utcDeletedDateTime"=NULL"#,&[&user,&ids]).await.map_err(db_error)?;
        } else {
            tx.execute(r#"UPDATE "Favorite" SET "utcDeletedDateTime"=now() WHERE "userId"=$1 AND "pinId"=ANY($2) AND "utcDeletedDateTime" IS NULL"#,&[&user,&ids]).await.map_err(db_error)?;
            tx.execute(r#"UPDATE "Notification" SET "utcDeletedDateTime"=now() WHERE "userId"=$1 AND "pinId"=ANY($2) AND type IN ('today','start','soon','update','thread') AND "utcDeletedDateTime" IS NULL"#,&[&user,&ids]).await.map_err(db_error)?;
        }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    if thread {
        return Ok(reply(
            if on { S::CREATED } else { S::OK },
            json!({"watching":on,"pinIds":ids}),
        ));
    }
    Ok(reply(
        S::CREATED,
        timeline::detail_for(&app, id, user, None).await?,
    ))
}

// Match the author card to the follow API, including deleted-account exclusions.
pub(crate) const USER_FOLLOW_STATUS: &str = r#"SELECT (SELECT count(*)::int FROM "Follow" f JOIN "User" u ON f."followerId"=u.id WHERE f."followeeId"=$1 AND f."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL),
    EXISTS(SELECT FROM "Follow" WHERE "followerId"=$2 AND "followeeId"=$1 AND "utcDeletedDateTime" IS NULL),
    (SELECT count(*)::int FROM "Follow" f JOIN "User" u ON f."followeeId"=u.id WHERE f."followerId"=$1 AND f."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL),
    EXISTS(SELECT FROM "Follow" WHERE "followerId"=$1 AND "followeeId"=$2 AND "utcDeletedDateTime" IS NULL)"#;

async fn relation(
    State(app): State<App>,
    Path(id): Path<i32>,
    uri: Uri,
    method: Method,
    h: HeaderMap,
) -> Result<Response> {
    let write = method != Method::GET;
    let viewer = if write {
        actor(&app, &h, true).await?
    } else {
        auth::viewer(&app, &h).await?
    };
    let company = uri.path().starts_with("/api/companies/");
    let block = uri.path().ends_with("/block");
    if id <= 0 || (!company && viewer == id && write) {
        return Err(S::BAD_REQUEST);
    }
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    let exists = if company {
        r#"SELECT 1 FROM "Company" WHERE id=$1"#
    } else {
        r#"SELECT 1 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#
    };
    if tx
        .query_opt(exists, &[&id])
        .await
        .map_err(db_error)?
        .is_none()
    {
        return Err(S::NOT_FOUND);
    }
    let mut status = S::OK;
    if write {
        // Serialize follow and block even when neither relationship yet exists.
        let pair = if company {
            (-id, viewer)
        } else {
            (viewer.min(id), viewer.max(id))
        };
        tx.query_one("SELECT pg_advisory_xact_lock($1,$2)", &[&pair.0, &pair.1])
            .await
            .map_err(db_error)?;
        let (table, a, b, blocked, owner, target) = if company {
            (
                "CompanyFollow",
                "userId",
                "companyId",
                "CompanyBlock",
                "userId",
                "companyId",
            )
        } else {
            (
                "Follow",
                "followerId",
                "followeeId",
                "UserBlock",
                "blockerId",
                "blockedId",
            )
        };
        let both = if company {
            ""
        } else {
            " OR (\"followerId\"=$2 AND \"followeeId\"=$1)"
        };
        let end = format!(
            r#"UPDATE "{table}" SET "utcDeletedDateTime"=now(),"utcUpdatedDateTime"=now() WHERE (("{a}"=$1 AND "{b}"=$2){}) AND "utcDeletedDateTime" IS NULL"#,
            if block { both } else { "" }
        );
        if block && method == Method::DELETE {
            tx.execute(
                &*format!(r#"DELETE FROM "{blocked}" WHERE "{owner}"=$1 AND "{target}"=$2"#),
                &[&viewer, &id],
            )
            .await
            .map_err(db_error)?;
            tx.commit().await.map_err(db_error)?;
            return Ok(S::NO_CONTENT.into_response());
        }
        if block {
            let n=tx.execute(&*format!(r#"INSERT INTO "{blocked}" ("{owner}","{target}") VALUES ($1,$2) ON CONFLICT DO NOTHING"#),&[&viewer,&id]).await.map_err(db_error)?;
            if n > 0 {
                status = S::CREATED
            }
        }
        if block || method == Method::DELETE {
            tx.execute(&*end, &[&viewer, &id]).await.map_err(db_error)?;
            if !company {
                tx.execute(r#"UPDATE "Notification" SET "utcDeletedDateTime"=now() WHERE type='follow' AND "utcDeletedDateTime" IS NULL AND (("actorId"=$1 AND "userId"=$2) OR ($3::bool AND "userId"=$1 AND "actorId"=$2))"#,&[&viewer,&id,&block]).await.map_err(db_error)?;
            }
        } else {
            let check = if company {
                r#"SELECT 1 FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=$2"#
            } else {
                r#"SELECT 1 FROM "UserBlock" WHERE ("blockerId"=$1 AND "blockedId"=$2) OR ("blockerId"=$2 AND "blockedId"=$1) LIMIT 1"#
            };
            if tx
                .query_opt(check, &[&viewer, &id])
                .await
                .map_err(db_error)?
                .is_some()
            {
                return Ok(reply(
                    S::FORBIDDEN,
                    json!({"code":"blocked","message":"Follow unavailable"}),
                ));
            }
            let n=tx.execute(&*format!(r#"INSERT INTO "{table}" ("{a}","{b}") VALUES ($1,$2) ON CONFLICT ("{a}","{b}") DO UPDATE SET "utcUpdatedDateTime"=now(),"utcDeletedDateTime"=NULL WHERE "{table}"."utcDeletedDateTime" IS NOT NULL"#),&[&viewer,&id]).await.map_err(db_error)?;
            if n > 0 {
                status = S::CREATED;
                if !company {
                    tx.execute(r#"INSERT INTO "Notification" ("userId","actorId","type") VALUES($1,$2,'follow')"#,&[&id,&viewer]).await.map_err(db_error)?;
                }
            }
        }
    }
    let mut result = if company {
        json!({"companyId":id})
    } else {
        json!({"userId":id})
    };
    if block {
        result["blocked"] = true.into()
    } else {
        let sql = if company {
            r#"SELECT count(*)::int,COALESCE(bool_or("userId"=$2),FALSE) FROM "CompanyFollow" WHERE "companyId"=$1 AND "utcDeletedDateTime" IS NULL"#
        } else {
            USER_FOLLOW_STATUS
        };
        let r = tx.query_one(sql, &[&id, &viewer]).await.map_err(db_error)?;
        result["followerCount"] = r.get::<_, i32>(0).into();
        result["following"] = r.get::<_, bool>(1).into();
        if !company {
            result["followingCount"] = r.get::<_, i32>(2).into();
            result["followsYou"] = r.get::<_, bool>(3).into()
        }
    }
    tx.commit().await.map_err(db_error)?;
    Ok(reply(status, result))
}
