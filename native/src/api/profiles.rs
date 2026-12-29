use super::{public::*, *};
use axum::http::HeaderMap;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/people", get(people))
        .route("/api/people/{id}", get(profile))
        .route("/api/people/{id}/trades", get(trades))
        .route("/api/people/{id}/campaigns", get(campaigns))
        .route(
            "/api/companies/{id}/executives",
            get(|State(a): State<App>, Path(id): Path<i32>| async move {
                company(&a, id, EXECUTIVES).await
            }),
        )
        .route(
            "/api/companies/{id}/parent",
            get(|State(a): State<App>, Path(id): Path<i32>| async move {
                company(&a, id, PARENTS).await
            }),
        )
        .route("/api/pins/{id}/comment", get(content))
        .route("/api/pins/{id}/photos", get(content))
        .route("/api/pins/{id}/reviews", get(content))
}
fn cached(value: Value) -> Response {
    (
        [(header::CACHE_CONTROL, "public, max-age=300")],
        Json(value),
    )
        .into_response()
}

async fn company(app: &App, id: i32, query: &'static str) -> Result<Json<Vec<Value>>> {
    if id <= 0 {
        return Err(BAD);
    }
    if rows(app, r#"SELECT id FROM "Company" WHERE id=$1"#, &[&id])
        .await?
        .is_empty()
    {
        return Err(MISSING);
    }
    Ok(Json(rows(app, query, &[&id]).await?))
}

const ROLES: &[&str] = &[
    "president",
    "vice-president",
    "cabinet",
    "senator",
    "representative",
    "governor",
    "politician",
    "business",
    "entertainment",
    "sports",
    "arts",
    "science",
    "media",
    "netizen",
    "other",
];

async fn people(State(app): State<App>) -> Result<Response> {
    let mut list = rows(&app, PEOPLE, &[]).await?;
    for row in &mut list {
        row["photoUrl"] = media_url(&row["photoUrl"])
    }
    list.sort_by_cached_key(|v| {
        (
            ROLES
                .iter()
                .position(|&role| v["role"] == role)
                .unwrap_or(ROLES.len()),
            v["name"].as_str().unwrap_or_default().to_lowercase(),
        )
    });
    Ok(cached(Value::Array(list)))
}

async fn profile(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let mut profile = rows(&app, PROFILE, &[&id]).await?.pop().ok_or(MISSING)?;
    profile["photoUrl"] = media_url(&profile["photoUrl"]);
    let params: &[&(dyn ToSql + Sync)] = &[&id];
    let (earnings, contributions, properties, trips, matters, phases, notes) = tokio::try_join!(
        rows(&app, EARNINGS, params),
        rows(&app, CONTRIBUTIONS, params),
        rows(&app, PROPERTIES, params),
        rows(&app, TRIPS, params),
        rows(&app, MATTERS, params),
        rows(&app, PHASES, params),
        rows(&app, RESEARCH_NOTES, params)
    )?;
    for (key, items) in [
        ("earnings", earnings),
        ("contributions", contributions),
        ("properties", properties),
        ("trips", trips),
        ("matters", matters),
        ("phases", phases),
        ("researchNotes", notes),
    ] {
        profile[key] = Value::Array(items);
    }
    Ok(cached(profile))
}

async fn check_person(app: &App, id: i32) -> Result<()> {
    if rows(app, r#"SELECT id FROM "Person" WHERE id=$1"#, &[&id])
        .await?
        .is_empty()
    {
        Err(MISSING)
    } else {
        Ok(())
    }
}

async fn trades(
    State(app): State<App>,
    Path(id): Path<i32>,
    Query(p): Query<Params>,
) -> Result<Response> {
    check_person(&app, id).await?;
    let number = |key: &str| p.get(key).and_then(|v| v.parse::<i64>().ok());
    let limit = if p.contains_key("limit") || p.contains_key("offset") {
        number("limit")
            .filter(|&n| n != 0)
            .unwrap_or(100)
            .clamp(1, 200)
    } else {
        500
    };
    let offset = number("offset").unwrap_or_default().max(0);
    let total = rows(
        &app,
        r#"SELECT count(*) AS total FROM "PersonTrade" WHERE "personId"=$1"#,
        &[&id],
    )
    .await?;
    let trades = rows(&app, TRADES, &[&id, &limit, &offset]).await?;
    Ok(cached(
        json!({"personId":id,"total":total[0]["total"],"trades":trades}),
    ))
}

fn group_by_cycle(list: Vec<Value>) -> HashMap<i64, Vec<Value>> {
    let mut grouped = HashMap::new();
    for mut row in list {
        if let Some(year) = row
            .as_object_mut()
            .and_then(|m| m.remove("cycle"))
            .and_then(|v| v.as_i64())
        {
            grouped.entry(year).or_insert_with(Vec::new).push(row);
        }
    }
    grouped
}

async fn campaigns(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    check_person(&app, id).await?;
    let params: &[&(dyn ToSql + Sync)] = &[&id];
    let (mut cycles, rivals, pacs) = tokio::try_join!(
        rows(&app, CYCLES, params),
        rows(&app, RIVALS, params),
        rows(&app, PACS, params)
    )?;
    let mut rivals = group_by_cycle(rivals);
    let mut pacs = group_by_cycle(pacs);
    for cycle in &mut cycles {
        let year = cycle["cycle"].as_i64().ok_or(UNAVAILABLE)?;
        cycle["rivals"] = Value::Array(rivals.remove(&year).unwrap_or_default());
        cycle["pacs"] = Value::Array(pacs.remove(&year).unwrap_or_default());
    }
    Ok(cached(json!({"personId":id,"cycles":cycles})))
}

// The viewer comes from the validated session. A query parameter must
// never allow a reader to inspect someone else's hidden photos or blocks.
async fn content(
    State(app): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    uri: axum::http::Uri,
    Query(p): Query<Params>,
) -> Result<Response> {
    if id <= 0 {
        return Err(MISSING);
    }
    let viewer = crate::auth::viewer(&app, &h).await?;
    let resource = uri.path().rsplit('/').next().ok_or(MISSING)?;
    let mut data = match resource {
        "photos" => rows(&app, PHOTOS, &[&id, &viewer]).await?,
        "comment" => {
            rows(
                &app,
                COMMENTS,
                &[&id, &(viewer > 0).then_some(viewer), &10_i32],
            )
            .await?
        }
        "reviews" => {
            let item = match p.get("item") {
                Some(s) if s.trim().is_empty() || s.encode_utf16().count() > 500 => {
                    return Err(BAD);
                }
                Some(s) => s.trim(),
                None => "",
            };
            rows(&app, REVIEWS, &[&id, &viewer, &item]).await?
        }
        _ => return Err(MISSING),
    };
    for row in &mut data {
        normalize_times(row, &["utcCreatedDateTime", "utcUpdatedDateTime"]);
        if resource == "comment" {
            row.as_object_mut().ok_or(UNAVAILABLE)?.retain(|k, v| {
                !v.is_null() && !(matches!(k.as_str(), "userName" | "userPictureUrl") && v == "")
            });
        }
    }
    let body = if resource == "reviews" {
        let item = p.get("item").map(|s| s.trim()).unwrap_or_default();
        let summary = rows(
            &app,
            r#"SELECT round(avg(stars)::numeric,1)::float AS average,count(*)::integer AS count
          FROM "PinReview" WHERE "pinId"=$1 AND "menuItem"=$2 AND "utcDeletedDateTime" IS NULL"#,
            &[&id, &item],
        )
        .await?;
        json!({"summary":summary[0],"reviews":data})
    } else {
        Value::Array(data)
    };
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn campaign_cycles_preserve_order_and_remove_join_key() {
        let grouped = group_by_cycle(vec![
            json!({"cycle":2026,"name":"A"}),
            json!({"cycle":2024,"name":"B"}),
            json!({"cycle":2026,"name":"C"}),
        ]);
        assert_eq!(
            grouped[&2026],
            vec![json!({"name":"A"}), json!({"name":"C"})]
        );
    }
}
