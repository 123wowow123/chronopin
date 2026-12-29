use super::*;
use axum::routing::{post, put};
use chrono::{Datelike, TimeZone, Utc};
use std::collections::HashSet;
const BAD: S = S::BAD_REQUEST;
const OFF: S = S::SERVICE_UNAVAILABLE;
const TASKS: &str = include_str!("tasks.txt");
const DEFAULTS: &str = include_str!("../bin/jobs/daily_defaults.json");
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/amazon-tags", put(tags))
        .route("/api/admin/pins/author", post(change))
        .route("/api/admin/pins/expire", post(change))
        .route("/api/admin/daily-jobs", get(jobs).put(jobs))
        .route("/api/admin/daily-jobs/run", post(jobs))
}
async fn change(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(body): Json<V>,
) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    let ids = body["ids"]
        .as_array()
        .filter(|a| (1..=200).contains(&a.len()))
        .ok_or(BAD)?
        .iter()
        .map(|x| {
            x.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or(BAD)
        })
        .collect::<Result<Vec<_>>>()?;
    if uri.path().ends_with("/expire") {
        drop(tx);
        timeline::invalidate(&app).await;
        return Ok(Json(json!({"expired":ids})));
    }
    let target = body["userId"].as_i64().and_then(|n| i32::try_from(n).ok());
    let name = body["userName"].as_str().map(str::trim);
    if target.is_none() && name.is_none_or(str::is_empty) {
        return Err(BAD);
    }
    let user:i32=tx.query_opt(r#"SELECT id FROM "User" WHERE (id=$1 OR ($1::integer IS NULL AND "userName"=$2::text::citext)) AND "utcDeletedDateTime" IS NULL FOR SHARE"#,&[&target,&name]).await.map_err(db_error)?.ok_or(S::NOT_FOUND)?.get(0);
    let mut updated = vec![];
    let mut found = HashSet::new();
    let mut unchanged = vec![];
    for r in tx
        .query(
            r#"SELECT id,"userId" FROM "Pin" WHERE id=ANY($1) ORDER BY id FOR UPDATE"#,
            &[&ids],
        )
        .await
        .map_err(db_error)?
    {
        let id: i32 = r.get(0);
        found.insert(id);
        let old: Option<i32> = r.get(1);
        if old == Some(user) {
            unchanged.push(id);
            continue;
        }
        tx.execute(r#"UPDATE "Pin" SET "userId"=$1 WHERE id=$2"#, &[&user, &id])
            .await
            .map_err(db_error)?;
        tx.execute(r#"INSERT INTO "AdminAudit" ("userId",action,"table","key","before","after") VALUES ($1,'update','Pin',$2,$3,$4)"#,&[&by,&json!({"id":id}),&json!({"userId":old}),&json!({"userId":user})]).await.map_err(db_error)?;
        updated.push(json!({"id":id,"from":old}));
    }
    tx.commit().await.map_err(db_error)?;
    timeline::invalidate(&app).await;
    Ok(Json(
        json!({"userId":user,"updated":updated,"unchanged":unchanged,"missing":ids.into_iter().filter(|id|!found.contains(id)).collect::<Vec<_>>() }),
    ))
}
async fn tags(State(app): State<App>, h: HeaderMap, Json(body): Json<V>) -> Result<Json<V>> {
    let by = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, by, false).await? {
        return Err(S::FORBIDDEN);
    }
    let mut out = json!({});
    for (store, tag) in body.as_object().ok_or(BAD)? {
        let store = store.to_ascii_uppercase();
        if !crate::admin_reads::STORES.contains(&store.as_str()) {
            return Err(BAD);
        }
        let tag = tag.as_str().ok_or(BAD)?.trim();
        if tag.is_empty() {
            continue;
        }
        if !(3..=40).contains(&tag.len())
            || !tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(BAD);
        }
        out[store] = json!(tag)
    }
    tx.execute(r#"INSERT INTO "AppSetting"(key,value,"userId") VALUES('amazonTags',$1,$2) ON CONFLICT(key) DO UPDATE SET value=excluded.value,"userId"=excluded."userId","utcUpdatedDateTime"=now()"#,&[&out,&by]).await.map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok(Json(out))
}
fn validate(b: &V) -> Result<V> {
    let mut ids = HashSet::new();
    let mut jobs = vec![];
    for raw in b["jobs"].as_array().ok_or(BAD)? {
        let id = raw["id"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 40
                    && s.as_bytes()[0].is_ascii_lowercase()
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .ok_or(BAD)?;
        if !ids.insert(id) {
            return Err(BAD);
        }
        let label = raw["label"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(BAD)?
            .chars()
            .take(80)
            .collect::<String>();
        let zone = raw["timeZone"]
            .as_str()
            .filter(|s| s.parse::<chrono_tz::Tz>().is_ok())
            .ok_or(BAD)?;
        let mut times = raw["times"]
            .as_array()
            .filter(|a| (1..=6).contains(&a.len()))
            .ok_or(BAD)?
            .iter()
            .map(|t| {
                t.as_str()
                    .filter(|s| {
                        s.len() == 5 && chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok()
                    })
                    .ok_or(BAD)
            })
            .collect::<Result<Vec<_>>>()?;
        times.sort();
        times.dedup();
        let month = &raw["dayOfMonth"];
        let week = &raw["dayOfWeek"];
        if !month.is_null() && (!week.is_null() || !matches!(month.as_u64(), Some(1..=28)))
            || !week.is_null() && !matches!(week.as_u64(), Some(0..=6))
        {
            return Err(BAD);
        }
        let tasks = raw["tasks"]
            .as_array()
            .filter(|a| !a.is_empty() && a.iter().all(|x| TASKS.lines().any(|k| x == k)))
            .ok_or(BAD)?;
        let driver = raw["driver"]
            .as_str()
            .filter(|s| matches!(*s, "api" | "auto" | "session"))
            .ok_or(BAD)?;
        let max = raw["maxNewPins"]
            .as_u64()
            .filter(|n| *n <= 100)
            .ok_or(BAD)?;
        if !raw["maxUpdates"].is_null() && !raw["maxUpdates"].is_u64() {
            return Err(BAD);
        }
        jobs.push(json!({"id":id,"label":label,"enabled":raw["enabled"].as_bool().ok_or(BAD)?,"timeZone":zone,"times":times,"dayOfMonth":month,"dayOfWeek":week,"tasks":tasks,"driver":driver,"maxNewPins":max,"maxUpdates":raw["maxUpdates"]}));
    }
    Ok(json!({"jobs":jobs}))
}
fn configured(saved: V) -> Result<V> {
    let defaults: V = serde_json::from_str(DEFAULTS).map_err(|_| OFF)?;
    let mut jobs = saved["jobs"].as_array().cloned().unwrap_or_default();
    jobs.retain(|j| j["id"] != "translations");
    for j in defaults["jobs"].as_array().ok_or(OFF)? {
        if !jobs.iter().any(|x| x["id"] == j["id"]) {
            jobs.push(j.clone())
        }
    }
    for j in &mut jobs {
        let id = j["id"].as_str().ok_or(BAD)?.to_string();
        let tasks = j["tasks"].as_array_mut().ok_or(BAD)?;
        for t in defaults["required"][&id].as_array().into_iter().flatten() {
            if !tasks.contains(t) {
                tasks.push(t.clone())
            }
        }
    }
    Ok(json!({"jobs":jobs}))
}
fn next(j: &V) -> Option<chrono::DateTime<Utc>> {
    let zone = j["timeZone"].as_str()?.parse::<chrono_tz::Tz>().ok()?;
    let now = Utc::now();
    for offset in 0..=32 {
        let d = now.with_timezone(&zone).date_naive() + chrono::Duration::days(offset);
        if j["dayOfMonth"]
            .as_u64()
            .is_some_and(|n| n != d.day() as u64)
            || j["dayOfWeek"]
                .as_u64()
                .is_some_and(|n| n != d.weekday().num_days_from_sunday() as u64)
        {
            continue;
        }
        for raw in j["times"].as_array()? {
            let time = chrono::NaiveTime::parse_from_str(raw.as_str()?, "%H:%M").ok()?;
            if let Some(at) = zone.from_local_datetime(&d.and_time(time)).earliest()
                && at > now
            {
                return Some(at.to_utc());
            }
        }
    }
    None
}
async fn jobs(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    bytes: axum::body::Bytes,
) -> Result<Response> {
    let id = actor(&app, &h, method != Method::GET).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, id, false).await? {
        return Err(S::FORBIDDEN);
    }
    let b: V = if method == Method::GET {
        V::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| BAD)?
    };
    if method == Method::PUT {
        let value = validate(&b)?;
        tx.execute(r#"INSERT INTO "AppSetting"(key,value,"userId","utcUpdatedDateTime") VALUES('dailyJobs',$1,$2,now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,"userId"=excluded."userId","utcUpdatedDateTime"=now()"#,&[&value,&id]).await.map_err(db_error)?;
    }
    let setting = configured(
        tx.query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='dailyJobs'"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get(0))
        .unwrap_or_default(),
    )?;
    let jobs = setting["jobs"].as_array().ok_or(OFF)?;
    tx.execute(r#"UPDATE "JobRun" SET status='failed',error='The run stopped without finishing.',"utcFinishedDateTime"=now() WHERE status='running' AND "utcStartedDateTime"<now()-interval '3 hours'"#,&[]).await.map_err(db_error)?;
    if method == Method::POST {
        let all = b["all"] == true;
        let name = if all {
            "all"
        } else {
            b["jobId"]
                .as_str()
                .filter(|s| jobs.iter().any(|j| j["id"] == *s))
                .ok_or(BAD)?
        };
        let driver = b["driver"].as_str().unwrap_or("auto");
        if !matches!(driver, "api" | "session" | "auto") {
            return Err(BAD);
        }
        if tx
            .query_opt(
                r#"SELECT 1 FROM "JobRun" WHERE status='running' LIMIT 1"#,
                &[],
            )
            .await
            .map_err(db_error)?
            .is_some()
        {
            return Err(S::CONFLICT);
        }
        tx.commit().await.map_err(db_error)?;
        if std::env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
            return Err(OFF);
        }
        let mut cmd = std::process::Command::new(
            std::env::current_exe()
                .map_err(|_| OFF)?
                .with_file_name("jobs"),
        );
        cmd.arg("jobs:run");
        if all {
            cmd.arg("--all");
        } else {
            cmd.args(["--job", name]);
        }
        let mut child = cmd
            .args(["--driver", driver])
            .stdin(std::process::Stdio::null())
            .spawn()
            .map_err(|_| OFF)?;
        tokio::task::spawn_blocking(move || {
            let _ = child.wait();
        });
        return Ok((S::ACCEPTED, Json(json!({"started":name}))).into_response());
    }
    let runs=tx.query(r#"SELECT to_jsonb(j)-'utcStartedDateTime'-'utcFinishedDateTime'||jsonb_build_object('started',j."utcStartedDateTime",'finished',j."utcFinishedDateTime") FROM "JobRun" j ORDER BY j.id DESC LIMIT 25"#,&[]).await.map_err(db_error)?.iter().map(|r|r.get::<_,V>(0)).collect::<Vec<_>>();
    let open: i64 = tx
        .query_one(
            r#"SELECT count(*) FROM "PinRevisit" WHERE "utcResolvedDateTime" IS NULL"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .get(0);
    tx.commit().await.map_err(db_error)?;
    let mut times = json!({});
    for j in jobs {
        times[j["id"].as_str().ok_or(BAD)?] = json!(next(j))
    }
    Ok(Json(json!({"setting":setting,"runs":runs,"nextRuns":times,"drivers":{"api":std::env::var("ANTHROPIC_API_KEY").is_ok(),"session":std::env::var("CLAUDE_BIN").ok()},"openRevisits":open})).into_response())
}
#[test]
fn schedules() {
    let mut defaults = configured(V::Null).unwrap();
    assert!(validate(&defaults).is_ok());
    for j in defaults["jobs"].as_array().unwrap() {
        assert!(next(j).is_some())
    }
    defaults["jobs"][0]["times"] = json!(["25:99"]);
    assert!(validate(&defaults).is_err());
}
