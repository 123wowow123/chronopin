use super::*;
use crate::{admin_reads::source_key, author::rights, db_error, social::actor};
use axum::{
    http::Method,
    routing::{post, put},
};
use deadpool_postgres::Transaction;
mod seed;
mod validate;

pub(super) fn routes() -> Router<App> {
    let mut api = Router::new()
        .route(
            "/assets/restaurants.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/restaurants.js"),
                )
            }),
        )
        .route("/api/admin/restaurant-seed", post(seed_catalog));
    for kind in ["content", "specials"] {
        api = api
            .route(&format!("/api/admin/restaurant-{kind}"), post(save))
            .route(
                &format!("/api/admin/restaurant-{kind}/{{id}}"),
                put(save).patch(save).delete(save),
            );
    }
    api
}

async fn admin(tx: &Transaction<'_>, id: i32) -> Result<()> {
    if !rights(tx, id, false).await? {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(())
}
async fn authorized(app: &App, h: &HeaderMap) -> Result<i32> {
    let user = actor(app, h, true).await?;
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(user)
}
async fn dimensions(src: &Value) -> Result<(i32, i32)> {
    if !validate::blob(src) {
        return Err(BAD);
    }
    let mut res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(db_error)?
        .get(src.as_str().ok_or(BAD)?)
        .send()
        .await
        .map_err(|_| BAD)?
        .error_for_status()
        .map_err(|_| BAD)?;
    if !res.status().is_success() {
        return Err(BAD);
    }
    let mut bytes = vec![];
    while let Some(chunk) = res.chunk().await.map_err(|_| BAD)? {
        if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err(BAD);
        }
        bytes.extend_from_slice(&chunk);
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| BAD)?
        .into_dimensions()
        .map_err(|_| BAD)?;
    if w == 0 || h == 0 || w > 65535 || h > 65535 {
        return Err(BAD);
    }
    Ok((w as i32, h as i32))
}
async fn save(
    State(app): State<App>,
    headers: HeaderMap,
    method: Method,
    OriginalUri(uri): OriginalUri,
    Json(v): Json<Value>,
) -> Result<Response> {
    let user = authorized(&app, &headers).await?;
    let special = uri.path().contains("/restaurant-specials");
    let table = if special {
        "RestaurantSpecialVenue"
    } else {
        "RestaurantContent"
    };
    let new = method == Method::POST;
    let full = new || method == Method::PUT;
    let enabled = match method {
        Method::DELETE => false,
        Method::PATCH if v.as_object().is_some_and(|o| o.len() == 2) => {
            v["enabled"].as_bool().ok_or(BAD)?
        }
        Method::PATCH => return Err(BAD),
        _ => v
            .get("enabled")
            .unwrap_or(&Value::Bool(true))
            .as_bool()
            .ok_or(BAD)?,
    };
    if full {
        if special && !v["regionSlug"].is_null() && !v["regionSlug"].is_string() {
            return Err(BAD);
        }
        validate::profile(&v["profile"], special, v["regionSlug"].as_str())?;
        if !special && !v["profile"]["tile"]["image"].is_null() {
            dimensions(&v["profile"]["tile"]["image"]).await?;
        }
    }
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let mut prior: Option<Value> = None;
    let id = if new {
        0
    } else {
        let id = uri
            .path()
            .rsplit('/')
            .next()
            .ok_or(BAD)?
            .parse::<i32>()
            .map_err(|_| BAD)?;
        if !v["revision"].as_u64().is_some_and(|n| n > 0) {
            return Err(BAD);
        }
        let row: Value = tx
            .query_opt(
                &format!(r#"SELECT to_jsonb(r) FROM "{table}" r WHERE id=$1 FOR UPDATE"#),
                &[&id],
            )
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?
            .get(0);
        if row["revision"] != v["revision"] {
            return Err(StatusCode::CONFLICT);
        }
        prior = Some(row);
        id
    };
    let record = if full { &v } else { prior.as_ref().ok_or(BAD)? };
    let profile = &record["profile"];
    let region = record["regionSlug"].as_str();
    let key = source_key(field(profile, "pinSourceUrl"));
    if !special && prior.as_ref().is_some_and(|row| row["sourceKey"] != key) {
        return Err(BAD);
    }
    let mut args: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
        vec![&key, profile, &enabled, &user];
    let sql = if new {
        let (cols, values) = if special {
            args.push(&region);
            (r#", "regionSlug""#, ",$5")
        } else {
            ("", "")
        };
        format!(
            r#"INSERT INTO "{table}" AS r ("sourceKey",profile,enabled,"userId"{cols}) VALUES ($1,$2,$3,$4{values}) ON CONFLICT ("sourceKey") DO NOTHING RETURNING to_jsonb(r)"#
        )
    } else {
        args.push(&id);
        let col = if special {
            args.push(&region);
            r#", "regionSlug"=$6"#
        } else {
            ""
        };
        format!(
            r#"UPDATE "{table}" AS r SET "sourceKey"=$1,profile=$2,enabled=$3,"userId"=$4,revision=revision+1,"utcUpdatedDateTime"=now(){col} WHERE id=$5 RETURNING to_jsonb(r)"#
        )
    };
    let mut saved: Value = tx
        .query_opt(&sql, &args)
        .await
        .map_err(|e| {
            if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
                StatusCode::CONFLICT
            } else {
                db_error(e)
            }
        })?
        .ok_or(StatusCode::CONFLICT)?
        .get(0);
    let action = if new { "insert" } else { "update" };
    tx.execute(r#"INSERT INTO "AdminAudit"("userId",action,"table","key","before","after") VALUES($1,$2,$3,$4,$5,$6)"#,&[&user,&action,&table,&json!({"id":saved["id"]}),&prior,&saved]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    let prefix = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://img.chronopin.com/thumb/".into());
    crate::admin_reads::rewrite(&mut saved["profile"], &prefix);
    Ok((
        if new {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(saved),
    )
        .into_response())
}

pub(super) async fn page(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &h).await?;
    if viewer == 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let mut db = app.db().await?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, viewer).await?;
    tx.commit().await.map_err(db_error)?;
    let mut body = String::from(r#"<section class="workspace admin-workspace">"#);
    body.push_str(&dashboard::navigation("restaurants"));
    body.push_str(
        r#"<div class="admin-content"><h1>Restaurant guides</h1>
 <form class="filters" id="catalog"><label>Records<select name="kind"><option value="content">Content</option><option value="specials">Special venues</option></select></label>
 <label>Region<input name="region" list="regions" placeholder="All regions"></label><button>Find</button><button type="button" id="new-record">New record</button></form>
 <div id="records" class="scrolltable"></div>
 <form id="record" hidden><h2>Edit guide</h2><label id="venue-region">Region<input name="regionSlug" list="regions"></label>
 <label>Profile JSON<textarea name="profile" rows="20" required spellcheck="false"></textarea></label><label><input name="enabled" type="checkbox"> Published</label>
 <button>Save</button> <button type="button" id="archive">Archive</button></form>
 <p id="feedback" role="status"></p>
 <details><summary>Import catalog</summary><form id="seed"><label>Regions (comma separated, blank for all)<input name="regions"></label><label>Curator ID (defaults to FoodDesk)<input type="number" min="1" name="userId"></label><label><input name="specials" type="checkbox" checked> Include specials</label>
 <button value="preview">Preview</button> <button value="import">Import missing entries</button></form><pre id="result" role="status"></pre></details>
 <datalist id="regions">"#,
    );
    for (slug, (name, _, _)) in guides::PLACES.iter() {
        let _ = write!(
            body,
            r#"<option value="{}">{}</option>"#,
            esc(slug),
            esc(name)
        );
    }
    body.push_str(
        r#"</datalist></div></section><script defer src="/assets/restaurants.js"></script>"#,
    );
    Ok(doc("Restaurant guides", "", &body).into_response())
}

async fn seed_catalog(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let who = authorized(&app, &h).await?;
    let result = seed::run(&app, who, v).await?;
    if result["dryRun"] == false {
        timeline::invalidate(&app).await;
    }
    Ok(Json(result))
}
