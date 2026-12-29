use super::*;
use crate::{author::rights, db_error, social::actor};
use axum::routing::post;
use deadpool_postgres::Transaction;
use std::path::PathBuf;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/source-wikis", get(pending).post(apply))
        .route("/api/admin/activity-seed", post(seed))
        .route(
            "/assets/operations.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/operations.js"),
                )
            }),
        )
}
pub(super) async fn admin(tx: &Transaction<'_>, user: i32) -> Result<()> {
    if rights(tx, user, false).await? {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}
async fn pending(
    State(app): State<App>,
    h: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let limit = p
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|n| *n != 0)
        .unwrap_or(100)
        .clamp(1, 1000);
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_default()
        .max(0);
    let pin = p
        .get("pinId")
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| *n != 0);
    let force = matches!(p.get("retryFailed").map(String::as_str), Some("1" | "true"));
    let result = source_wiki::pending(&tx, limit, offset, pin, force)
        .await
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(result))
}
async fn apply(State(app): State<App>, h: HeaderMap, Json(v): Json<Value>) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let mut tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let rewrite = v
        .get("rewrite")
        .unwrap_or(&Value::Bool(false))
        .as_bool()
        .ok_or(BAD)?;
    let entries = items(&v, "wikis");
    if entries.is_empty() || entries.len() > 25 || !entries.iter().all(source_wiki::check) {
        return Err(BAD);
    }
    let mut results = vec![];
    for item in entries {
        let sp = tx.transaction().await.map_err(db_error)?;
        let result = match source_wiki::apply(&sp, item, rewrite).await {
            Ok(v) => {
                sp.commit().await.map_err(db_error)?;
                v
            }
            Err(_) => {
                sp.rollback().await.map_err(db_error)?;
                json!({"url":item["url"],"status":"error","message":"Could not save source wiki"})
            }
        };
        results.push(result);
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if results.iter().any(|v| v["status"] == "saved") {
        timeline::invalidate(&app).await
    }
    Ok(Json(json!({"results":results})))
}
fn catalog(name: &str) -> Result<Vec<Value>> {
    let folder = PathBuf::from(std::env::var_os("CHRONOPIN_ROOT").unwrap_or_else(|| ".".into()))
        .join("src/server/data");
    serde_json::from_reader(std::io::BufReader::new(
        std::fs::File::open(folder.join(name)).map_err(db_error)?,
    ))
    .map_err(db_error)
}
async fn seed(State(app): State<App>, h: HeaderMap, Json(v): Json<Value>) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    if !v.is_object() && !v.is_null() {
        return Err(BAD);
    }
    let flag = |key: &str| {
        v.get(key)
            .unwrap_or(&Value::Bool(false))
            .as_bool()
            .ok_or(BAD)
    };
    let (dry, index) = (flag("dryRun")?, flag("index")?);
    let cities = v
        .get("cities")
        .map(|a| {
            a.as_array()
                .filter(|a| {
                    !a.is_empty()
                        && a.iter()
                            .all(|v| v.as_str().is_some_and(|s| activity::CITIES.contains_key(s)))
                })
                .ok_or(BAD)
        })
        .transpose()?;
    let data = catalog("activities.json")?;
    let mut counts = HashMap::new();
    for item in &data {
        activity::validate(item).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
        *counts.entry(field(item, "sourceUrl")).or_insert(0usize) += 1;
    }
    let entries = data
        .iter()
        .filter(|item| index || cities.is_none_or(|a| a.contains(&item["citySlug"])))
        .map(|v| (v, activity::identity(v, counts[field(v, "sourceUrl")])))
        .collect::<Vec<_>>();
    let urls = entries.iter().map(|e| e.1.as_str()).collect::<Vec<_>>();
    if index {
        let rows=tx.query(r#"SELECT id,title::text,coalesce(description,'') FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "sourceUrl"=ANY($1::text[]) ORDER BY id"#,&[&urls]).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        drop(db);
        return index_pins(rows, dry).await;
    }
    let curator:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE "userName"='@TravelDesk' AND "utcDeletedDateTime" IS NULL"#,&[]).await.map_err(db_error)?.ok_or(BAD)?.get(0);
    if !dry {
        tx.query_one("SELECT pg_advisory_xact_lock(731907)", &[])
            .await
            .map_err(db_error)?;
    }
    let rows=tx.query(r#"SELECT DISTINCT ON ("sourceUrl") "sourceUrl"::text,id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "sourceUrl"=ANY($1::text[]) ORDER BY "sourceUrl",id"#,&[&urls]).await.map_err(db_error)?;
    let existing = rows
        .into_iter()
        .map(|r| (r.get::<_, String>(0), r.get::<_, i32>(1)))
        .collect::<HashMap<_, _>>();
    let mut linked = 0;
    let mut added = vec![];
    let mut attached = 0;
    let mut pins = HashMap::new();
    for (v, url) in entries {
        let city = field(v, "citySlug");
        let id = if let Some(&id) = existing.get(&url) {
            linked += 1;
            id
        } else {
            if dry {
                continue;
            }
            let id = activity::insert(&tx, curator, v, &url)
                .await
                .map_err(db_error)?;
            added.push(json!({"id":id,"title":format!("{} — {} seasonal activity",field(v,"name"),activity::CITIES[city].0)}));
            id
        };
        pins.insert(format!("{city}/{}", field(v, "slug")), id);
    }
    if !dry {
        for photo in catalog("activityPhotos.json")? {
            if let Some(pin) = pins.get(field(&photo, "key")) {
                attached += activity::photo(&tx, *pin, &photo).await.map_err(db_error)?
            }
        }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if !added.is_empty() || attached > 0 {
        timeline::invalidate(&app).await
    }
    Ok(Json(
        json!({"pinsLinked":linked,"pinsAdded":added,"photosAttached":attached,"dryRun":dry,"problems":[]}),
    ))
}
async fn index_pins(rows: Vec<tokio_postgres::Row>, dry: bool) -> Result<Json<Value>> {
    if dry {
        return Ok(Json(
            json!({"dryRun":true,"wouldIndex":rows.len(),"indexed":0,"failed":[]}),
        ));
    }
    if rows.is_empty() {
        return Ok(Json(json!({"indexed":0,"failed":[]})));
    }
    let off = StatusCode::SERVICE_UNAVAILABLE;
    if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Err(off);
    }
    let base = std::env::var("FAISS_URL").map_err(|_| off)?;
    let url = Url::parse(&format!("{}/faiss/add", base.trim_end_matches('/'))).map_err(|_| off)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(off);
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| off)?;
    let mut failed = vec![];
    let total = rows.len();
    for r in rows {
        let id: i32 = r.get(0);
        let body = json!({"id":id,"title":r.get::<_,&str>(1),"description":r.get::<_,&str>(2)});
        if !client
            .post(url.clone())
            .json(&body)
            .send()
            .await
            .is_ok_and(|res| res.status().is_success())
        {
            failed.push(id)
        }
    }
    Ok(Json(json!({"indexed":total-failed.len(),"failed":failed})))
}
pub(super) const IMPORTS: &str = r#"<details><summary>Activity catalog</summary>
 <form id="activities" class="filters"><label>City slugs (comma separated, blank for all)<input name="cities"></label>
 <button value="preview">Preview</button><button value="seed">Import missing pins</button><button value="index">Index all activity pins</button></form><pre role="status" id="activity-result"></pre></details>
 <details><summary>Source wikis</summary><form class="filters" id="wiki-queue"><label>Pin ID<input type="number" min="1" name="pinId"></label><label>After rows<input type="number" name="offset" min="0" value="0"></label><label><input type="checkbox" name="retryFailed" value="1"> Include failed</label><button>Load</button></form>
 <div id="wiki-list"></div><form id="wiki-edit"><label>Source URL<input type="url" name="url" required></label><label>Wiki JSON<textarea name="wiki" rows="10" required></textarea></label>
 <label><input type="checkbox" name="rewrite"> Replace existing wiki</label><button>Save wiki</button></form><p role="status" id="wiki-result"></p></details>
 <details><summary>Company hub</summary>
 <form id="hub-find"><label>Company name<input name="company" required></label><button>Load product tree</button></form>
 <form hidden id="hub-save"><label>Company<input name="company" readonly></label><label>Hub pin ID<input type="number" name="hubPinId" required min="1"></label>
 <label>Products JSON<textarea rows="12" name="products" required></textarea></label>
 <p>Each product needs a name. Optional fields include summary, overview, facts, pinIds, milestones and children. Replacing products also removes their old translations.</p>
 <button>Replace hub and products</button></form><p role="status" id="hub-result"></p></details>
 <details><summary>Financial conflicts</summary>
 <button type="button" id="sector-status">Show coverage</button>
 <form id="sector-refresh"><fieldset><legend>Refresh sources</legend>
 <label><input type="checkbox" name="steps" value="seats"> Congressional committee memberships</label>
 <label><input type="checkbox" name="steps" value="names"> Classify holdings by name</label>
 <label><input type="checkbox" name="steps" value="sectors"> SEC industry codes in background</label>
 <label><input type="checkbox" name="steps" value="wikis"> Rebuild committee, filing and company wikis</label>
 <button>Refresh selected</button></fieldset></form>
 <form id="sector-edit"><label>Manual corrections JSON<textarea name="edits" rows="6" placeholder='{&quot;tickers&quot;:[{&quot;ticker&quot;:&quot;EXAMPLE&quot;,&quot;sector&quot;:&quot;tech&quot;}]}' required></textarea></label>
 <p>Use null for a sector or committee sector list to clear an override.</p><button>Apply corrections</button></form>
 <pre id="sector-result" role="status"></pre></details>
 <script defer src="/assets/operations.js"></script>"#;
pub(super) const DIGEST: &str = r#"<p>Scheduled delivery requires the weekly digest setting and a configured mail server.</p><button id="test-digest">Send test to my account</button><p id="digest-result" role="status"></p><script defer src="/assets/operations.js"></script>"#;
