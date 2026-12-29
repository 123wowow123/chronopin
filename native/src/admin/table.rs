use super::*;
use axum::extract::Path;
use deadpool_postgres::Transaction;
use std::collections::HashMap;
const BAD: S = S::BAD_REQUEST;
const MISS: S = S::NOT_FOUND;
const FORBID: S = S::FORBIDDEN;
pub fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/db", get(access))
        .route(
            "/api/admin/db/{table}",
            get(access).post(access).patch(access).delete(access),
        )
        .route(
            "/api/admin/db/{table}/{key}",
            get(access).patch(access).put(access).delete(access),
        )
}
fn quote(k: &str) -> String {
    format!("\"{}\"", k.replace('"', "\"\""))
}
fn cols(t: &V) -> Result<&Vec<V>> {
    t["columns"].as_array().ok_or(BAD)
}
fn col<'a>(t: &'a V, k: &str) -> Result<&'a V> {
    cols(t)?.iter().find(|c| c["name"] == k).ok_or(BAD)
}
fn key_names(t: &V) -> Vec<&str> {
    t["primaryKey"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .collect()
}
fn sql_error(e: tokio_postgres::Error) -> S {
    match e.code().map(|s| &s.code()[..2]) {
        Some("22" | "23" | "42") => BAD,
        _ => db_error(e),
    }
}
fn projection(t: &V) -> Result<String> {
    let mut fields = vec![];
    for c in cols(t)? {
        let k = quote(c["name"].as_str().ok_or(BAD)?);
        fields.push(
            if matches!(c["udt"].as_str(), Some("geography" | "geometry")) {
                format!("ST_AsGeoJSON(a.{k})::json AS {k}")
            } else {
                format!("a.{k}")
            },
        );
    }
    Ok(fields.join(","))
}
struct Filter {
    condition: String,
    params: V,
    order: String,
    limit: usize,
    offset: usize,
    upsert: bool,
}
fn filter(t: &V, table: &str, uri: &Uri, key: Option<&str>) -> Result<Filter> {
    let mut pairs: Vec<_> = url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
        .into_owned()
        .collect();
    let keys = key_names(t);
    if let Some(raw) = key {
        let parts = if keys.len() == 1 {
            vec![raw]
        } else {
            raw.split(',').collect()
        };
        if parts.len() != keys.len() {
            return Err(BAD);
        }
        pairs = keys
            .iter()
            .zip(parts)
            .map(|(k, s)| (k.to_string(), s.to_string()))
            .collect();
    }
    let mut args = Vec::new();
    let mut clauses = vec![];
    let mut order = keys.join(",");
    let (mut limit, mut offset, mut upsert) = (50usize, 0usize, false);
    for (k, v) in pairs {
        match k.as_str() {
            "order" if key.is_none() => {
                order = v;
                continue;
            }
            "limit" if key.is_none() => {
                limit = v.parse().map_err(|_| BAD)?;
                if !(1..=1000).contains(&limit) {
                    return Err(BAD);
                }
                continue;
            }
            "offset" if key.is_none() => {
                offset = v.parse().map_err(|_| BAD)?;
                continue;
            }
            "upsert" if key.is_none() => {
                upsert = matches!(v.as_str(), "true" | "1");
                continue;
            }
            _ => {}
        }
        let (name, op) = k.rsplit_once('.').unwrap_or((&k, "eq"));
        let c = col(t, name)?;
        let q = quote(name);
        if op == "null" {
            clauses.push(format!(
                "a.{q} IS {}NULL",
                if v == "false" { "NOT " } else { "" }
            ));
            continue;
        }
        if matches!(
            c["udt"].as_str(),
            Some("geometry" | "geography" | "json" | "jsonb")
        ) {
            return Err(BAD);
        }
        let sign = match op {
            "eq" | "in" => "=",
            "ne" => "<>",
            "gt" => ">",
            "gte" => ">=",
            "lt" => "<",
            "lte" => "<=",
            "like" => "LIKE",
            "ilike" => "ILIKE",
            _ => return Err(BAD),
        };
        let items = if op == "in" {
            v.split(',').map(str::trim).collect()
        } else {
            vec![v.as_str()]
        };
        let mut alternatives = Vec::new();
        for val in items {
            let i = args.len();
            if i >= 1000 {
                return Err(BAD);
            }
            args.push(json!({name:val}));
            if matches!(op, "like" | "ilike") {
                alternatives.push(format!(
                    "a.{q}::text {sign} ($1::jsonb->{i}->>'{}')",
                    name.replace('\'', "''")
                ))
            } else {
                alternatives.push(format!(
                    "a.{q} {sign} (jsonb_populate_record(NULL::public.{table},$1::jsonb->{i})).{q}"
                ))
            }
        }
        clauses.push(format!("({})", alternatives.join(" OR ")));
    }
    let mut sort = vec![];
    for part in order.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let name = part.strip_prefix('-').unwrap_or(part);
        col(t, name)?;
        sort.push(format!(
            "a.{} {}",
            quote(name),
            if name == part { "ASC" } else { "DESC" }
        ));
    }
    let condition = if clauses.is_empty() {
        String::new()
    } else {
        format!(" AND {}", clauses.join(" AND "))
    };
    Ok(Filter {
        condition,
        params: json!(args),
        limit,
        offset,
        order: if sort.is_empty() {
            String::new()
        } else {
            format!(" ORDER BY {}", sort.join(","))
        },
        upsert,
    })
}
async fn audit(
    tx: &Transaction<'_>,
    admin: i32,
    t: &V,
    action: &str,
    before: Option<&V>,
    after: Option<&V>,
) -> Result<()> {
    let row = after.or(before).ok_or(BAD)?;
    let mut key = json!({});
    for k in key_names(t) {
        key[k] = row[k].clone()
    }
    tx.execute(r#"INSERT INTO "AdminAudit" ("userId",action,"table","key","before","after") VALUES ($1,$2,$3,$4,$5,$6)"#,&[&admin,&action,&t["name"].as_str(),&key,&before,&after]).await.map_err(db_error)?;
    Ok(())
}
fn writable(t: &V, v: &V, update: bool) -> Result<Vec<String>> {
    let mut out = vec![];
    for k in v.as_object().ok_or(BAD)?.keys() {
        let c = col(t, k)?;
        if c["generated"] == true || update && key_names(t).contains(&k.as_str()) {
            return Err(BAD);
        }
        out.push(quote(k));
    }
    if out.is_empty() {
        return Err(BAD);
    }
    Ok(out)
}
async fn access(
    State(app): State<App>,
    h: HeaderMap,
    method: Method,
    uri: Uri,
    Path(path): Path<HashMap<String, String>>,
    bytes: axum::body::Bytes,
) -> Result<Response> {
    let write = method != Method::GET;
    let id = actor(&app, &h, write).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !crate::author::rights(&tx, id, false).await? {
        return Err(FORBID);
    }
    let name = path.get("table");
    let all = tx
        .query(include_str!("catalog.sql"), &[&name])
        .await
        .map_err(db_error)?
        .iter()
        .map(|row| row.get::<_, V>(0))
        .collect::<Vec<_>>();
    let Some(name) = name else {
        return Ok(Json(json!({"tables":all})).into_response());
    };
    let t = all.first().ok_or(MISS)?;
    if write && t["access"] != "write" {
        return Err(FORBID);
    }
    let key = path.get("key").map(String::as_str);
    let table = quote(name);
    let q = filter(t, &table, &uri, key)?;
    let proj = projection(t)?;
    let from = format!(
        "public.{table} a WHERE $1::jsonb IS NOT NULL {}",
        q.condition
    );
    if !write {
        let sql = format!(
            "SELECT row_to_json(r) FROM (SELECT {proj} FROM {from} {} LIMIT {} OFFSET {}) r",
            q.order, q.limit, q.offset
        );
        let rows = tx
            .query(&sql, &[&q.params])
            .await
            .map_err(sql_error)?
            .iter()
            .map(|r| r.get::<_, V>(0))
            .collect::<Vec<_>>();
        if key.is_some() {
            return Ok(Json(rows.into_iter().next().ok_or(MISS)?).into_response());
        }
        let total: i64 = tx
            .query_one(&format!("SELECT count(*) FROM {from}"), &[&q.params])
            .await
            .map_err(sql_error)?
            .get(0);
        return Ok(
            Json(json!({"rows":rows,"total":total,"limit":q.limit,"offset":q.offset}))
                .into_response(),
        );
    }
    let v: V = if method == Method::DELETE {
        V::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| BAD)?
    };
    let mut out = vec![];
    if method == Method::POST {
        if name == "User" || name == "Pin" {
            drop(tx);
            drop(db);
            if name == "User" {
                let data = if v.is_array() { json!({"users":v}) } else { v };
                return crate::auth::batch(State(app), h, Json(data)).await;
            }
            return crate::author::batch(State(app), h, Json(v)).await;
        }
        let items = v
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(&v));
        if items.is_empty() || items.len() > 1000 {
            return Err(BAD);
        }
        for data in items {
            let columns = writable(t, data, false)?;
            let names = columns.join(",");
            let pk = key_names(t);
            let mut before = None;
            if q.upsert {
                if pk.is_empty() || pk.iter().any(|k| data[*k].is_null()) {
                    return Err(BAD);
                }
                let test = pk
                    .iter()
                    .map(|k| {
                        let k = quote(k);
                        format!("a.{k}=r.{k}")
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let sql = format!(
                    "SELECT row_to_json(x) FROM (SELECT {proj} FROM public.{table} a,jsonb_populate_record(NULL::public.{table},$1) r WHERE {test} FOR UPDATE OF a) x"
                );
                before = tx
                    .query_opt(&sql, &[data])
                    .await
                    .map_err(sql_error)?
                    .map(|r| r.get::<_, V>(0));
            }
            let sql = if before.is_some() {
                let updates = columns
                    .iter()
                    .map(|k| format!("{k}=r.{k}"))
                    .collect::<Vec<_>>()
                    .join(",");
                let test = pk
                    .iter()
                    .map(|k| {
                        let k = quote(k);
                        format!("a.{k}=r.{k}")
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");
                format!(
                    "UPDATE public.{table} a SET {updates} FROM jsonb_populate_record(NULL::public.{table},$1) r WHERE {test}"
                )
            } else {
                format!(
                    "INSERT INTO public.{table} AS a ({names}) SELECT {names} FROM jsonb_populate_record(NULL::public.{table},$1)"
                )
            };
            let row:V=tx.query_one(&format!("WITH changed AS ({sql} RETURNING {proj}) SELECT row_to_json(changed) FROM changed"),&[data]).await.map_err(sql_error)?.get(0);
            audit(
                &tx,
                id,
                t,
                if before.is_some() { "update" } else { "insert" },
                before.as_ref(),
                Some(&row),
            )
            .await?;
            out.push(row);
        }
    } else {
        if q.condition.is_empty() || method == Method::DELETE && name == "Pin" {
            return Err(BAD);
        }
        let sql = format!(
            "SELECT r.__locator,row_to_json(r)::jsonb-'__locator' FROM (SELECT a.ctid::text AS __locator,{proj} FROM {from} LIMIT 1001 FOR UPDATE) r"
        );
        let rows = tx.query(&sql, &[&q.params]).await.map_err(sql_error)?;
        if rows.len() > 1000 {
            return Err(BAD);
        }
        if rows.is_empty() && key.is_some() {
            return Err(MISS);
        }
        let updates = if method == Method::DELETE {
            None
        } else {
            Some(
                writable(t, &v, true)?
                    .iter()
                    .map(|k| format!("{k}=r.{k}"))
                    .collect::<Vec<_>>()
                    .join(","),
            )
        };
        for row in rows {
            let locator: String = row.get(0);
            let before: V = row.get(1);
            if let Some(assign) = &updates {
                let sql = format!(
                    "WITH changed AS (UPDATE public.{table} a SET {assign} FROM jsonb_populate_record(NULL::public.{table},$1) r WHERE a.ctid=$2::text::tid RETURNING {proj}) SELECT row_to_json(changed) FROM changed"
                );
                let after = tx
                    .query_one(&sql, &[&v, &locator])
                    .await
                    .map_err(sql_error)?
                    .get::<_, V>(0);
                audit(&tx, id, t, "update", Some(&before), Some(&after)).await?;
                out.push(after)
            } else {
                tx.execute(
                    &format!("DELETE FROM public.{table} WHERE ctid=$1::text::tid"),
                    &[&locator],
                )
                .await
                .map_err(sql_error)?;
                audit(&tx, id, t, "delete", Some(&before), None).await?;
                out.push(before);
            }
        }
    }
    tx.commit().await.map_err(db_error)?;
    timeline::invalidate(&app).await;
    if key.is_some() {
        return if method == Method::DELETE {
            Ok(S::NO_CONTENT.into_response())
        } else {
            Ok(Json(out.pop().ok_or(MISS)?).into_response())
        };
    }
    Ok((
        if method == Method::POST {
            S::CREATED
        } else {
            S::OK
        },
        Json(json!({"rows":out})),
    )
        .into_response())
}
