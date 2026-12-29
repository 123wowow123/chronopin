use super::*;
use std::collections::HashSet;
pub(super) type Spec = (&'static str, &'static str, &'static str);
// The only identifiers used in writes come from these static schema entries.
const SPECS: &[Spec] = &[
    (
        "aircraft-performance",
        "PinAircraftPerf",
        "range capacity efficiency speed runway comfort",
    ),
    (
        "car-performance",
        "PinCarPerf",
        "range charging acceleration assistance space value kidsFriendly",
    ),
    (
        "gas-car-performance",
        "PinGasCarPerf",
        "power acceleration economy handling space value kidsFriendly",
    ),
    (
        "game-performance",
        "PinGamePerf",
        "gameplay story visuals audio content polish acclaim",
    ),
    (
        "video-performance",
        "PinVideoPerf",
        "resolution duration audio control speed realism",
    ),
    (
        "llm-performance",
        "PinLlmPerf",
        "reasoning coding context price speed modalities",
    ),
    ("dining", "PinDining", "food service ambience value acclaim"),
    (
        "hotel",
        "PinHotel",
        "rooms service location cleanliness value acclaim",
    ),
    (
        "taste",
        "PinTaste",
        "aroma bitterness sweetness astringency umami pungent coolness",
    ),
    ("critic-reviews", "PinCriticReview", ""),
];
pub fn routes() -> Router<App> {
    let mut r = Router::new();
    for &spec in SPECS
        .iter()
        .chain(measurements::SPECS)
        .chain(collections::SPECS)
        .chain(collections::RECORDS)
    {
        r = r.route(
            &format!("/api/pins/{{id}}/{}", spec.0),
            put(
                move |State(app): State<App>,
                      h: HeaderMap,
                      Path(id): Path<i32>,
                      Json(body): Json<V>| write(app, h, id, spec, Some(body)),
            )
            .delete(
                move |State(app): State<App>, h: HeaderMap, Path(id): Path<i32>| {
                    write(app, h, id, spec, None)
                },
            ),
        );
    }
    r
}
pub(super) fn field(v: &V, max: usize) -> Result<V> {
    if v.is_null() {
        return Ok(V::Null);
    }
    let s = v.as_str().ok_or(BAD)?.trim();
    if s.encode_utf16().count() > max {
        return Err(BAD);
    }
    Ok(if s.is_empty() { V::Null } else { json!(s) })
}
pub(super) fn url(v: &V) -> Result<V> {
    let v = field(v, 4000)?;
    if v.as_str()
        .is_some_and(|s| !http(s) || s.chars().any(char::is_whitespace))
    {
        return Err(BAD);
    }
    Ok(v)
}
fn reviews(v: &V, old: &V, critic: bool) -> Result<V> {
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let list = v.as_array().ok_or(BAD)?;
    if list.len() > 6 || critic && list.is_empty() {
        return Err(BAD);
    }
    for item in list {
        let link = url(&item["url"])?;
        if !seen.insert(link.as_str().ok_or(BAD)?.to_string()) {
            continue;
        }
        let day = field(&item["publishedDate"], 10)?;
        if let Some(s) = day.as_str() {
            if s.len() != 10 || s.parse::<chrono::NaiveDate>().is_err() {
                return Err(BAD);
            }
        }
        let mut sentiment = item["sentiment"].clone();
        if !sentiment.is_null()
            && !sentiment
                .as_f64()
                .is_some_and(|s| (-1.0..=1.0).contains(&s))
        {
            return Err(BAD);
        }
        if let Some(prev) = old.as_array().and_then(|a| {
            a.iter()
                .find(|p| p["url"] == link && !p["sentiment"].is_null())
        }) {
            sentiment = prev["sentiment"].clone()
        }
        rows.push(json!({"url":link,"title":field(&item["title"],300)?,"quote":field(&item["quote"],300)?,"publishedDate":day,"sentiment":sentiment}));
    }
    Ok(json!(rows))
}
fn validate((kind, _, axes): Spec, b: &V, old: &V) -> Result<V> {
    let critic = kind == "critic-reviews";
    let source = if b["source"].is_null() {
        if critic { "session" } else { "hand" }
    } else {
        b["source"].as_str().ok_or(BAD)?
    };
    if !matches!(source, "session" | "hand") {
        return Err(BAD);
    }
    if old["source"] == "hand" && source != "hand" {
        return Err(S::CONFLICT);
    }
    let mut v =
        json!({"source":source,"basis":field(&b["basis"],1000)?,"sourceUrl":url(&b["sourceUrl"])?});
    let mut scored = false;
    for key in axes.split_whitespace() {
        if key != "kidsFriendly" && kind != "game-performance" && b.get(key).is_none() {
            return Err(BAD);
        }
        let x = &b[key];
        if !x.is_null() || kind == "taste" {
            let n = x
                .as_f64()
                .filter(|n| (0.0..=5.).contains(n) && (n * 2.).fract() == 0.)
                .ok_or(BAD)?;
            v[key] = json!(n);
            scored = true;
        } else {
            v[key] = V::Null
        }
    }
    if !scored && !critic {
        return Err(BAD);
    }
    if kind.ends_with("-performance") {
        let year = b
            .get("rubricYear")
            .or_else(|| old.get("rubricYear"))
            .unwrap_or(&V::Null);
        v["rubricYear"] = if year.is_null() {
            json!(2026)
        } else {
            json!(
                year.as_i64()
                    .filter(|y| (2020..=2100).contains(y))
                    .ok_or(BAD)?
            )
        };
    }
    if kind != "game-performance" {
        v["reviews"] = if b.get("reviews").is_none() && !critic {
            old.get("reviews").cloned().unwrap_or(json!([]))
        } else {
            reviews(&b["reviews"], &old["reviews"], critic)?
        };
    }
    if kind == "taste" {
        v["abv"] = b["abv"].clone();
        v["abvSourceUrl"] = V::Null;
        if !b["abv"].is_null() {
            let n = b["abv"]
                .as_f64()
                .filter(|n| (0.0..=100.).contains(n))
                .ok_or(BAD)?;
            if (n * 100. - (n * 100.).round()).abs() > 1e-8 {
                return Err(BAD);
            }
            v["abvSourceUrl"] = url(&b["abvSourceUrl"])?;
        }
    }
    Ok(v)
}
async fn write(app: App, h: HeaderMap, id: i32, spec: Spec, body: Option<V>) -> Result<Response> {
    let actor = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    let admin = rights(&tx, actor, false).await?;
    let owner = tx
        .query_opt(
            r#"SELECT "userId" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get::<_, Option<i32>>(0);
    if !admin && owner != Some(actor) {
        return Err(DENIED);
    }
    let (kind, table, _) = spec;
    if !admin && matches!(kind, "market-impact" | "forecast") {
        return Err(DENIED);
    }
    if let Some(b) = &body
        && collections::SPECS.contains(&spec)
    {
        let values = collections::replace(&tx, id, spec, b).await?;
        tx.commit().await.map_err(db_error)?;
        drop(db);
        timeline::invalidate(&app).await;
        if kind == "players" {
            let res = crate::extra::forecasts::players(State(app), Path(id)).await?;
            let bytes = axum::body::to_bytes(res.into_body(), 4 * 1024 * 1024)
                .await
                .map_err(|_| S::BAD_GATEWAY)?;
            let players: V = if bytes.is_empty() {
                json!([])
            } else {
                serde_json::from_slice(&bytes).map_err(|_| S::BAD_GATEWAY)?
            };
            return Ok(answer(S::OK, json!({"apps":values,"players":players})));
        }
        return crate::api::read_resource(&app, id, kind).await;
    }
    if let Some(b) = &body {
        let old = tx
            .query_opt(
                &format!(r#"SELECT to_jsonb(t) FROM "{table}" t WHERE "pinId"=$1 FOR UPDATE"#),
                &[&id],
            )
            .await
            .map_err(db_error)?
            .map(|r| r.get(0))
            .unwrap_or(V::Null);
        let data = if measurements::SPECS.contains(&spec) {
            measurements::validate(kind, b)?
        } else if collections::RECORDS.contains(&spec) {
            if kind == "game-info" && b.get("ratings").is_some() {
                children::write(
                    &tx,
                    id,
                    actor,
                    owner.unwrap_or(actor),
                    &json!({"ratings":b["ratings"]}),
                )
                .await?;
            }
            collections::record(kind, b, &old)?
        } else {
            validate(spec, b, &old)?
        };
        if let Some(hw) = data["hardwarePinId"].as_i64() {
            if tx
                .query_opt(
                    r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
                    &[&(hw as i32)],
                )
                .await
                .map_err(db_error)?
                .is_none()
            {
                return Err(BAD);
            }
        }
        let columns = data
            .as_object()
            .ok_or(BAD)?
            .keys()
            .map(|k| format!(r#""{k}""#))
            .collect::<Vec<_>>();
        let updates = columns
            .iter()
            .map(|k| format!("{k}=excluded.{k}"))
            .collect::<Vec<_>>()
            .join(",");
        let names = columns.join(",");
        let sql = format!(
            r#"INSERT INTO "{table}" ("pinId",{names}) SELECT $1,{names} FROM jsonb_populate_record(NULL::"{table}",$2) ON CONFLICT ("pinId") DO UPDATE SET {updates},"checkedAt"=now()"#
        );
        tx.execute(&sql, &[&id, &data]).await.map_err(write_error)?;
    } else {
        tx.execute(
            &format!(r#"DELETE FROM "{table}" WHERE "pinId"=$1"#),
            &[&id],
        )
        .await
        .map_err(db_error)?;
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    timeline::invalidate(&app).await;
    if body.is_none() {
        return Ok(S::NO_CONTENT.into_response());
    }
    crate::api::read_resource(&app, id, kind).await
}
#[test]
fn constraints() {
    let input = json!({"gameplay":4.5});
    assert!(validate(SPECS[3], &input, &V::Null).is_ok());
    for bad in [
        json!({"gameplay":3.2}),
        json!({"gameplay":6}),
        json!({"gameplay":1,"rubricYear":2019}),
        json!({"gameplay":1,"sourceUrl":"javascript:void(0)"}),
    ] {
        assert_eq!(validate(SPECS[3], &bad, &V::Null), Err(BAD))
    }
    assert_eq!(
        validate(
            SPECS[3],
            &json!({"gameplay":3,"source":"session"}),
            &json!({"source":"hand"})
        ),
        Err(S::CONFLICT)
    );
}
