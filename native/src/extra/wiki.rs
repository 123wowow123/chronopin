use super::*;
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/people", axum::routing::post(add_person))
        .route("/api/people/{id}", axum::routing::put(edit_person))
        .route("/api/users/{id}/wiki", get(user).post(rebuild_user))
        .route(
            "/api/people/{id}/wiki",
            get(person).put(edit_wiki).post(rebuild_person),
        )
        .route(
            "/api/companies/{id}/wiki",
            get(company).post(rebuild_company),
        )
        .route(
            "/api/committees/{committeeId}/wiki",
            get(committee).post(rebuild_committee),
        )
        .route(
            "/api/trade-filings/{chamber}/{filingId}/wiki",
            get(filing).post(rebuild_filing),
        )
}
fn reply(q: &Params, page: &str, files: V) -> Response {
    if q.get("path").is_some_and(|s| s == "page") {
        return (
            PUBLIC,
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            page.to_owned(),
        )
            .into_response();
    }
    public(json!({"okf_version":"0.2","files":files}))
}
async fn company(
    State(app): State<App>,
    Path(id): Path<i32>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let db = app.pool.get().await.map_err(db_error)?;
    let data=db.query_opt(r#"SELECT w.page FROM "CompanyWiki" w JOIN "Company" c ON c.id=w."companyId" WHERE c.id=$1"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    let page: &str = data.try_get(0).map_err(db_error)?;
    Ok(reply(&q, page, json!({format!("companies/{id}.md"):page})))
}
async fn gov(app: &App, q: &Params, kind: &str, key: &str, path: &str) -> Result<Response> {
    let db = app.pool.get().await.map_err(db_error)?;
    let data = db
        .query_opt(
            r#"SELECT page FROM "GovWiki" WHERE kind=$1 AND key=$2"#,
            &[&kind, &key],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    let page: &str = data.try_get(0).map_err(db_error)?;
    Ok(reply(q, page, json!({path:page})))
}
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{2,4}[0-9]{0,3}$").unwrap());
static KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(house|senate|executive):[a-zA-Z0-9_.-]{1,50}$").unwrap());
async fn committee(
    State(app): State<App>,
    Path(id): Path<String>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let id = id.to_ascii_uppercase();
    if !ID.is_match(&id) {
        return Err(MISSING);
    }
    gov(&app, &q, "committee", &id, &format!("committees/{id}.md")).await
}
async fn filing(
    State(app): State<App>,
    Path((chamber, id)): Path<(String, String)>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let key = format!("{chamber}:{id}");
    if !KEY.is_match(&key) {
        return Err(MISSING);
    }
    gov(
        &app,
        &q,
        "filing",
        &key,
        &format!("trade-filings/{chamber}-{id}.md"),
    )
    .await
}
fn years(p: &V) -> String {
    match (p["startYear"].as_i64(), p["endYear"].as_i64()) {
        (None, None) => String::new(),
        (Some(y), None) => format!(" ({y}–)"),
        (None, Some(y)) => format!(" (–{y})"),
        (Some(a), Some(b)) if a == b => format!(" ({a})"),
        (Some(a), Some(b)) => format!(" ({a}–{b})"),
    }
}
fn collapse(mut phases: Vec<V>) -> Vec<V> {
    if phases.len() < 2
        || phases
            .iter()
            .any(|p| p["axes"].as_object().is_some_and(|a| a.len() >= 5))
    {
        return phases;
    }
    phases.sort_by_key(|p| p["startYear"].as_i64().unwrap_or(-9999));
    let mut axes = json!({});
    let mut labels = Vec::new();
    for p in &phases {
        if let Some(items) = p["axes"].as_object() {
            for (k, v) in items {
                if !v.is_null() {
                    axes[k] = v.clone()
                }
            }
        }
        labels.push(format!(
            "{}{}",
            p["label"].as_str().unwrap_or_default(),
            years(p)
        ))
    }
    let start = phases.iter().find_map(|p| p["startYear"].as_i64());
    let end = &phases[phases.len() - 1]["endYear"];
    vec![
        json!({"origin":"hand","label":"Overview","startYear":start,"endYear":end,"summary":format!("Each axis from the most recent phase that scored it. Phases: {}.",labels.join("; ")),"axes":axes}),
    ]
}
async fn person(
    State(app): State<App>,
    Path(id): Path<i32>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_opt(r#"SELECT p.slug::text,p.name::text,p.role::text,w.page,w."utcBuiltDateTime",w.profile->'phases'
 FROM "PersonWiki" w JOIN "Person" p ON p.id=w."personId" WHERE w."personId"=$1"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    if q.get("path").is_some_and(|s| s == "radar") {
        let data: Option<V> = row.try_get(5).map_err(db_error)?;
        let phases = data
            .and_then(|v| if let V::Array(p) = v { Some(p) } else { None })
            .unwrap_or_default();
        let phases = if q.get("phases").is_some_and(|s| s == "all") {
            phases
        } else {
            collapse(phases)
        };
        return Ok(public(json!({"phases":phases})));
    }
    let slug: &str = row.try_get(0).map_err(db_error)?;
    let name: &str = row.try_get(1).map_err(db_error)?;
    let role: &str = row.try_get(2).map_err(db_error)?;
    let page: &str = row.try_get(3).map_err(db_error)?;
    let day = row
        .try_get::<_, DateTime<Utc>>(4)
        .map_err(db_error)?
        .date_naive();
    Ok(reply(
        &q,
        page,
        json!({
        format!("people/{slug}.md"):page,
        "people/index.md":format!("# People\n\n* [{name}]({slug}.md) - {role}\n"),
        "index.md":"---\nokf_version: \"0.2\"\n---\n\n# Chronopin people\n\n* [People](people/) - 1 sourced profile(s), each a wiki whose statements cite numbered sources\n",
        "log.md":format!("# Update Log\n\n## {day}\n* **Update**: Rebuilt [{name}](/people/{slug}.md)\n")
        }),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_radar_keeps_newest_axis() {
        let p = collapse(vec![
            json!({"label":"B","startYear":2010,"axes":{"art":{"score":2}}}),
            json!({"label":"A","startYear":2002,"axes":{"art":{"score":1},"b":{"score":3}}}),
        ]);
        assert_eq!(p[0]["axes"]["art"]["score"], 2);
        assert_eq!(p[0]["axes"]["b"]["score"], 3);
        assert_eq!(p[0]["startYear"], 2002);
        assert!(
            p[0]["summary"]
                .as_str()
                .unwrap()
                .contains("A (2002–); B (2010–)")
        );
    }
    #[test]
    fn valid_keys() {
        assert!(ID.is_match("HSAG12"));
        assert!(KEY.is_match("house:report-123"));
        assert!(!KEY.is_match("house:../test"));
    }
}
#[path = "../bin/jobs/wiki.rs"]
pub(crate) mod compiler;
#[path = "../bin/jobs/profile_shared.rs"]
mod profile;

async fn rebuild(app: &App, h: &HeaderMap, kind: &str, key: &str) -> Result<()> {
    let user = actor(app, h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    if !compiler::rebuild(&tx, kind, key).await.map_err(db_error)? {
        return Err(MISSING);
    }
    tx.commit().await.map_err(db_error)?;
    crate::timeline::invalidate(app).await;
    Ok(())
}
async fn rebuild_company(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
) -> Result<Response> {
    rebuild(&app, &h, "company", &id.to_string()).await?;
    Ok(private(json!({"id":id})))
}
async fn rebuild_committee(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response> {
    let id = id.to_ascii_uppercase();
    if !ID.is_match(&id) {
        return Err(MISSING);
    }
    rebuild(&app, &h, "committee", &id).await?;
    Ok(private(json!({"id":id})))
}
async fn rebuild_filing(
    State(app): State<App>,
    h: HeaderMap,
    Path((chamber, id)): Path<(String, String)>,
) -> Result<Response> {
    let key = format!("{chamber}:{id}");
    if !KEY.is_match(&key) {
        return Err(MISSING);
    }
    rebuild(&app, &h, "filing", &key).await?;
    Ok(private(json!({"key":key})))
}
fn profile_error(error: Box<dyn std::error::Error + Send + Sync>) -> S {
    if let Some(e) = error.downcast_ref::<tokio_postgres::Error>() {
        if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
            return S::CONFLICT;
        }
        return db_error(e);
    }
    BAD
}
async fn save_person(
    app: App,
    h: HeaderMap,
    target: Option<i32>,
    body: Option<V>,
    phases: bool,
) -> Result<Response> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let name = if let Some(id) = target {
        Some(
            tx.query_opt(
                r#"SELECT name::text FROM "Person" WHERE id=$1 FOR UPDATE"#,
                &[&id],
            )
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?
            .try_get::<_, String>(0)
            .map_err(db_error)?,
        )
    } else {
        None
    };
    let id = if let Some(mut v) = body {
        let fields = v.as_object_mut().ok_or(BAD)?;
        if let Some(name) = name {
            fields.entry("name").or_insert(name.into());
        }
        profile::save(&tx, &v, target)
            .await
            .map_err(profile_error)?
    } else {
        let id = target.ok_or(BAD)?;
        profile::rebuild(&tx, id).await.map_err(profile_error)?;
        id
    };
    let mut out = json!({"id":id});
    if phases {
        out["phases"]=tx.query_one(r#"SELECT coalesce(profile->'phases','[]'::jsonb) FROM "PersonWiki" WHERE "personId"=$1"#,&[&id]).await.map_err(db_error)?.try_get::<_,V>(0).map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    crate::timeline::invalidate(&app).await;
    Ok((
        if target.is_some() { S::OK } else { S::CREATED },
        PRIVATE,
        Json(out),
    )
        .into_response())
}
async fn add_person(State(app): State<App>, h: HeaderMap, Json(v): Json<V>) -> Result<Response> {
    save_person(app, h, None, Some(v), false).await
}
async fn edit_person(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    save_person(app, h, Some(id), Some(v), false).await
}
async fn edit_wiki(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Json(v): Json<V>,
) -> Result<Response> {
    save_person(app, h, Some(id), Some(v), true).await
}
async fn rebuild_person(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
) -> Result<Response> {
    save_person(app, h, Some(id), None, true).await
}
fn bundle(id: i32, name: &str, page: &str, day: NaiveDate) -> (String, V) {
    static UNSAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new("[^a-z0-9_-]+").unwrap());
    let username = name.to_lowercase();
    let slug = UNSAFE.replace_all(&username, "-");
    let file = format!("{id}-{slug}.md");
    let path = format!("users/{file}");
    let files = json!({
 (path.clone()):page,
 "users/index.md":format!("# Users\n\n* [@{name}]({file}) - preferences\n"),
 "index.md":"---\nokf_version: \"0.2\"\n---\n\n# Chronopin users\n\n* [Users](users/) - 1 user preference wiki(s)\n",
 "log.md":format!("# Update Log\n\n## {day}\n* **Update**: Rebuilt [@{name}](/{path})\n")});
    (path, files)
}
async fn user(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
    Query(q): Query<Params>,
) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if uid != id {
        admin(&tx, uid).await?
    }
    let row=tx.query_opt(r#"SELECT u."userName"::text,w.page,w.profile,w."utcBuiltDateTime" FROM "UserWiki" w JOIN "User" u ON u.id=w."userId" WHERE w."userId"=$1 AND u."utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
    tx.commit().await.map_err(db_error)?;
    let (path, files) = bundle(
        id,
        row.try_get(0).map_err(db_error)?,
        row.try_get(1).map_err(db_error)?,
        row.try_get::<_, DateTime<Utc>>(3)
            .map_err(db_error)?
            .date_naive(),
    );
    if let Some(file) = q.get("path").filter(|s| !s.is_empty()) {
        let key = if file == "page" {
            path.as_str()
        } else {
            file.strip_prefix('/').unwrap_or(file)
        };
        let contents = files[key].as_str().ok_or(MISSING)?.to_owned();
        return Ok((
            PRIVATE,
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            contents,
        )
            .into_response());
    }
    let profile: V = row.try_get(2).map_err(db_error)?;
    Ok(private(
        json!({"okf_version":"0.2","profile":profile,"files":files}),
    ))
}
#[path = "../bin/jobs/user_wiki.rs"]
pub(crate) mod preference;
async fn rebuild_user(
    State(app): State<App>,
    h: HeaderMap,
    Path(id): Path<i32>,
) -> Result<Response> {
    let uid = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if uid != id {
        admin(&tx, uid).await?
    }
    tx.query_opt(
        r#"SELECT 1 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
        &[&id],
    )
    .await
    .map_err(db_error)?
    .ok_or(MISSING)?;
    if !preference::rebuild(&tx, id).await.map_err(db_error)? {
        return Err(MISSING);
    }
    let profile: V = tx
        .query_one(
            r#"SELECT profile FROM "UserWiki" WHERE "userId"=$1"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .try_get(0)
        .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    Ok((S::CREATED, PRIVATE, Json(json!({"profile":profile}))).into_response())
}
