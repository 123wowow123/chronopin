use super::*;
#[path = "rubric_values.rs"]
mod values;
use values::{SPECS, validate};
pub(super) use values::{Spec, field, http, url};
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
