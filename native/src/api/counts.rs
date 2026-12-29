use super::*;

pub(super) async fn confidence(app: &App) -> Result<Option<i32>> {
    let rows = rows(
        app,
        r#"SELECT "value" FROM "AppSetting" WHERE "key"='timelineConfidence'"#,
        &[],
    )
    .await?;
    let Some(setting) = rows.first().map(|r| &r["value"]) else {
        return Ok(Some(70));
    };
    match (setting["enabled"].as_bool(), setting["threshold"].as_i64()) {
        (Some(on), Some(threshold @ 0..=100)) => Ok(on.then_some(threshold as i32)),
        _ => Ok(Some(70)),
    }
}

fn limit(p: &Params, default: i64) -> i64 {
    p.get("limit")
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
        .clamp(1, 200)
}

pub(super) async fn places(State(app): State<App>, Query(p): Query<Params>) -> Result<Json<Value>> {
    let since = crate::timeline::cutoff(&p, Utc::now())?;
    let min = confidence(&app).await?;
    let count = limit(&p, 200);
    let args: &[&(dyn ToSql + Sync)] = &[&since, &min, &count];
    // PinAddressPlace is maintained by the write path. Reads never mutate it.
    let (country, city) = tokio::try_join!(
        rows(&app, include_str!("country.sql"), args),
        rows(&app, include_str!("city.sql"), args)
    )?;
    Ok(Json(json!({"country":country,"city":city})))
}

// Keep the filter order stable, including empty groups that SQL reports
// explicitly, while dropping stale reserved names.
const ORDER: &[(&str, &str, &str)] = &[
    ("tag", "Proposed", "Proposed"),
    ("tag", "In Progress", "In Progress"),
    ("tag", "Completed", "Completed"),
    ("tag", "Withdrawn", "Withdrawn"),
    ("tag", "Rumor", "Rumor"),
    ("tag", "Seasonal", "Seasonal"),
    ("tag", "Thread", "Thread"),
    ("tag", "Predicted", "Predicted"),
    ("tag", "New", "New"),
    ("tag", "Updated", "Updated"),
    ("confidence", "confirmed", "Confirmed"),
    ("confidence", "scheduled", "Scheduled"),
    ("confidence", "estimated", "Estimated"),
    ("confidence", "delayed", "Delayed"),
    ("confidence", "unknown", "Unverified"),
    ("confidence", "cancelled", "Cancelled"),
    ("band", "2", "High confidence"),
    ("band", "1", "Medium confidence"),
    ("band", "0", "Low confidence"),
    ("power", "generation", "Power generation"),
    ("power", "usage", "Power usage"),
    ("power", "storage", "Power storage"),
    ("mw", ">=100", "100+ MW"),
    ("mw", ">=500", "500+ MW"),
    ("mw", ">=1gw", "1+ GW"),
    ("energy", ">=1twh", "1+ TWh a year"),
    ("energy", ">=10twh", "10+ TWh a year"),
    ("cost", ">=1b", "Cost $1B+"),
    ("cost", ">=10b", "Cost $10B+"),
];

fn reserved(counts: &[Value]) -> Vec<Value> {
    ORDER
        .iter()
        .filter_map(|&(field, value, name)| {
            let mut matched = counts.iter().filter(|r| {
                r["field"] == field
                    && r["value"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(value))
            });
            let first = matched.next()?["count"].as_i64()?;
            let n = first + matched.filter_map(|r| r["count"].as_i64()).sum::<i64>();
            Some(json!({"name":name,"kind":"reserved","count":n}))
        })
        .collect()
}

// Exclude tag-cloud picks when asking how many hits the other picks would
// have. Keep quoted names intact, including multiple words inside a name.
fn cloud_query(q: &str, related: bool) -> String {
    if related {
        return q.trim().to_owned();
    }
    static TERMS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)(?:^|\s)-?(?:tag|category|confidence):(?:"[^"]*"|'[^']*'|“[^”]*”|\S+)"#,
        )
        .unwrap()
    });
    TERMS.replace_all(q, " ").trim().to_owned()
}

pub(super) async fn tags(
    State(app): State<App>,
    h: axum::http::HeaderMap,
    Query(p): Query<Params>,
) -> Result<Json<Vec<Value>>> {
    let now = Utc::now();
    let since = crate::timeline::cutoff(&p, now)?;
    let searching = p.contains_key("q");
    let min = if searching {
        None
    } else {
        confidence(&app).await?
    };
    let count = limit(&p, 60);
    let tz = if searching {
        viewer_zone(&h)
    } else {
        chrono_tz::UTC
    };
    let today = now.with_timezone(&tz).date_naive();
    let midnight = |date: NaiveDate| {
        date.and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(tz).earliest().map(|x| x.to_utc()))
            .unwrap_or_else(|| date.and_hms_opt(0, 0, 0).unwrap().and_utc())
    };
    let yesterday = midnight(today - chrono::Duration::days(1));
    let today = midnight(today);
    let bars = vec![50_i32, 75];
    let related = p.get("related").is_some_and(|v| v == "1");
    let q = p
        .get("q")
        .map(|q| cloud_query(q, related))
        .unwrap_or_default();
    let watch = searching && p.get("f").is_some_and(|s| s.eq_ignore_ascii_case("watch"));
    let viewer = if watch || !q.is_empty() {
        crate::auth::viewer(&app, &h).await?
    } else {
        0
    };
    let watched = watch && viewer > 0;
    let ids = if q.is_empty() && !watched {
        None
    } else {
        Some(search_matches(&app, &q, viewer, watched, tz).await?)
    };
    let args: &[&(dyn ToSql + Sync)] = &[&since, &min, &bars, &today, &yesterday, &ids];
    let normal: &[&(dyn ToSql + Sync)] = &[&since, &min, &count, &ids];
    let (counts, ordinary) = tokio::try_join!(
        rows(&app, include_str!("reserved.sql"), args),
        rows(&app, include_str!("tags.sql"), normal)
    )?;
    let mut merged = reserved(&counts);
    merged.extend(ordinary);
    Ok(Json(merged))
}

pub(super) async fn review_summaries(
    State(app): State<App>,
    Query(p): Query<Params>,
) -> Result<Response> {
    let ids: Vec<i32> = p
        .get("ids")
        .into_iter()
        .flat_map(|s| s.split(','))
        .filter_map(|s| s.trim().parse().ok())
        .filter(|&id| id > 0)
        .take(200)
        .collect();
    let items = p.get("items").is_some_and(|s| s == "1");
    let mut output = json!({});
    let (sql, cache) = if items {
        for id in &ids {
            output[id.to_string()] = json!({})
        }
        (
            r#"SELECT r."pinId", r."menuItem", ROUND(AVG(r."stars")::numeric,1)::float AS average, COUNT(*)::integer AS count
            FROM "PinReview" r JOIN "User" u ON u.id=r."userId" AND u."utcDeletedDateTime" IS NULL
            WHERE r."pinId" = ANY($1::integer[]) AND r."menuItem" <> '' AND r."utcDeletedDateTime" IS NULL
            GROUP BY r."pinId", r."menuItem""#,
            "no-store",
        )
    } else {
        (
            r#"SELECT "pinId",ROUND(AVG("stars")::numeric,1)::float AS average,COUNT(*)::integer AS count
            FROM "PinReview" WHERE "pinId" = ANY($1::integer[]) AND "menuItem"='' AND "utcDeletedDateTime" IS NULL GROUP BY "pinId""#,
            "public, max-age=60",
        )
    };
    for row in rows(&app, sql, &[&ids]).await? {
        let key = row["pinId"].to_string();
        let summary = json!({"average":row["average"],"count":row["count"]});
        if items {
            output[key][row["menuItem"].as_str().ok_or(UNAVAILABLE)?] = summary
        } else {
            output[key] = summary
        }
    }
    Ok(([(header::CACHE_CONTROL, cache)], Json(output)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_picks_are_removed_only_in_cloud_mode() {
        let query = r#"solar tag:"In Progress" -category:General confidence:estimated"#;
        assert_eq!(cloud_query(query, false), "solar");
        assert_eq!(cloud_query(query, true), query);
        assert_eq!(cloud_query("company:SpaceX", false), "company:SpaceX");
    }
    #[test]
    fn stable_order_and_confidence_names() {
        let out = reserved(&[
            json!({"field":"band","value":"2","count":6}),
            json!({"field":"confidence","value":"unknown","count":2}),
            json!({"field":"tag","value":"proposed","count":7}),
        ]);
        assert_eq!(
            out.iter()
                .map(|r| r["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["Proposed", "Unverified", "High confidence"]
        );
    }
}
