use super::*;
use regex::Regex;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/people/{id}/wiki", get(person))
        .route("/api/companies/{id}/wiki", get(company))
        .route("/api/committees/{committeeId}/wiki", get(committee))
        .route("/api/trade-filings/{chamber}/{filingId}/wiki", get(filing))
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
