// Administrative writes share an authorization transaction with source checks.
// Column names come exclusively from a registry embedded in the server binary.
use super::*;
use crate::{author::rights, db_error, social::actor};
use axum::{http::Uri, routing::post};
use deadpool_postgres::Transaction;
use serde::Deserialize;
use std::sync::LazyLock;
mod content;
mod pin;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/admin/translations", get(read).post(write))
        .route("/api/admin/translations/audit", get(audit))
        .route("/api/admin/content-translations", get(read).post(write))
        .route("/api/admin/pro-tip-translations", post(write))
        .route(
            "/assets/translations.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/translations.js"),
                )
            }),
        )
}
async fn admin(tx: &Transaction<'_>, user: i32) -> Result<()> {
    if rights(tx, user, false).await? {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}
fn valid(s: &str) -> bool {
    locale::LANGUAGES[1..].iter().any(|&(lang, _)| lang == s)
}
fn locales(q: &Params) -> Result<Vec<&'static str>> {
    let requested = q
        .get("locale")
        .into_iter()
        .flat_map(|s| s.split(','))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if requested.iter().any(|s| !valid(s)) {
        return Err(BAD);
    }
    Ok(locale::LANGUAGES[1..]
        .iter()
        .map(|e| e.0)
        .filter(|l| requested.is_empty() || requested.contains(l))
        .collect())
}
async fn read(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Query(q): Query<Params>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let secondary = uri.path().contains("content-translations");
    let requested = locales(&q)?;
    let after = q
        .get("after")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0)
        .max(0);
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|n| *n != 0)
        .unwrap_or(if secondary { 100 } else { 200 })
        .clamp(1, if secondary { 500 } else { 1000 });
    let data = if secondary {
        if let Some(table) = q.get("table") {
            let def = content::find(table)?;
            let (count, rows) = def.due(&tx, &requested, limit, after.into()).await?;
            let next = (count == limit).then_some(i64::from(after) + limit);
            json!({"table":table,"locales":requested,"note":def.note,"rows":rows,"next":next})
        } else {
            content::coverage(&tx, &locales(&Params::new())?).await?
        }
    } else {
        let pins = due(&tx, &requested, limit, after).await?;
        json!({"locales":requested,"pins":pins})
    };
    tx.commit().await.map_err(db_error)?;
    Ok(Json(data))
}
async fn due(
    tx: &Transaction<'_>,
    langs: &[&str],
    limit: i64,
    mut cursor: i32,
) -> Result<Vec<Value>> {
    let mut pins = vec![];
    let sql = format!(
        r#"SELECT row_to_json(p),(SELECT jsonb_object_agg(locale,to_jsonb(t)) FROM "PinTranslation" t WHERE t."pinId"=p.id AND t.locale=ANY($2::text[]))
 FROM (SELECT {} FROM "Pin" WHERE id>$1 AND "utcDeletedDateTime" IS NULL ORDER BY id LIMIT 64) p ORDER BY p.id"#,
        pin::COLUMNS
    );
    loop {
        let rows = tx.query(&sql, &[&cursor, &langs]).await.map_err(db_error)?;
        let done = rows.len() < 64;
        for row in rows {
            let source: Value = row.get(0);
            let prev = row.get::<_, Option<Value>>(1).unwrap_or_default();
            cursor = source["id"].as_i64().ok_or(BAD)? as i32;
            if let Some(v) = pin::queued(source, &prev, langs, false) {
                pins.push(v);
            }
            if pins.len() >= limit as usize {
                return Ok(pins);
            }
        }
        if done {
            break;
        }
    }
    Ok(pins)
}
fn record_id(v: &Value) -> Option<i32> {
    v.as_i64()
        .and_then(|n| n.try_into().ok())
        .filter(|n| *n > 0)
}
async fn save_tip(tx: &Transaction<'_>, r: &Value, lang: &str) -> Result<Option<String>> {
    let Some(id) = record_id(&r["proTipId"]) else {
        return Ok(Some("no such tip".into()));
    };
    let Some(row) = tx
        .query_opt(
            r#"SELECT tip::text FROM "PinProTip" WHERE id=$1 FOR SHARE"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
    else {
        return Ok(Some("no such tip".into()));
    };
    let hash = pin::hash(row.get(0));
    if hash != field(r, "sourceHash") {
        return Ok(Some("the tip changed since".into()));
    }
    let tip = field(r, "tip").trim();
    if !tip.chars().any(char::is_alphanumeric) || tip.encode_utf16().count() > 1500 {
        return Ok(Some("empty or too long".into()));
    }
    tx.execute(r#"INSERT INTO "PinProTipTranslation" ("proTipId",locale,tip,"sourceHash") VALUES($1,$2,$3,$4) ON CONFLICT ("proTipId",locale) DO UPDATE SET tip=excluded.tip,"sourceHash"=excluded."sourceHash","utcUpdatedDateTime"=now()"#,&[&id,&lang,&tip,&hash]).await.map_err(db_error)?;
    Ok(None)
}
async fn save_pin(tx: &Transaction<'_>, r: &Value, lang: &str) -> Result<Option<String>> {
    let Some(id) = record_id(&r["pinId"]) else {
        return Ok(Some("no such pin".into()));
    };
    let sql = format!(
        r#"SELECT to_jsonb(p) FROM (SELECT {} FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR SHARE) p"#,
        pin::COLUMNS
    );
    let Some(row) = tx.query_opt(&sql, &[&id]).await.map_err(db_error)? else {
        return Ok(Some("no such pin".into()));
    };
    let source: Value = row.get(0);
    let old=tx.query_opt(r#"SELECT to_jsonb(t) FROM "PinTranslation" t WHERE "pinId"=$1 AND locale=$2 FOR UPDATE"#,&[&id,&lang]).await.map_err(db_error)?.map(|r|r.get(0)).unwrap_or_default();
    let mut submitted = r.clone();
    if submitted["sourceHash"].is_null() {
        submitted["sourceHash"] = pin::hashes(&source).0.into()
    }
    let data = match pin::merged(&source, &old, &submitted) {
        Ok(data) => data,
        Err(msg) => return Ok(Some(msg.to_string())),
    };
    tx.execute(r#"INSERT INTO "PinTranslation" ("pinId",locale,title,description,"longFormSummary","dateConfidenceReasoning","delayReasoning","sourceHash","fieldHashes")
 SELECT $1,$2,title,description,"longFormSummary","dateConfidenceReasoning","delayReasoning","sourceHash","fieldHashes" FROM jsonb_populate_record(NULL::"PinTranslation",$3)
 ON CONFLICT ("pinId",locale) DO UPDATE SET title=excluded.title,description=excluded.description,"longFormSummary"=excluded."longFormSummary","dateConfidenceReasoning"=excluded."dateConfidenceReasoning","delayReasoning"=excluded."delayReasoning","sourceHash"=excluded."sourceHash","fieldHashes"=excluded."fieldHashes","utcUpdatedDateTime"=now()"#,&[&id,&lang,&data]).await.map_err(db_error)?;
    Ok(None)
}
async fn write(
    State(app): State<App>,
    h: HeaderMap,
    uri: Uri,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let table = if uri.path().contains("content-translations") {
        Some(content::find(field(&v, "table"))?)
    } else {
        None
    };
    let key = if table.is_some() {
        "key"
    } else if uri.path().contains("pro-tip") {
        "proTipId"
    } else {
        "pinId"
    };
    let rows = items(&v, "translations");
    if rows.is_empty() || rows.len() > if table.is_some() { 300 } else { 500 } {
        return Err(BAD);
    }
    let mut skipped = vec![];
    let mut saved = 0;
    for r in rows {
        let lang = field(r, "locale");
        let error = if !valid(lang) {
            Some("not a language the site translates into".to_owned())
        } else if r.to_string().contains("\\u0000") {
            Some("invalid text".to_owned())
        } else if let Some(def) = table {
            def.save(&tx, r, lang).await?
        } else if key == "proTipId" {
            save_tip(&tx, r, lang).await?
        } else {
            save_pin(&tx, r, lang).await?
        };
        if let Some(reason) = error {
            skipped.push(json!({(key):r[key],"locale":lang,"reason":reason}))
        } else {
            saved += 1
        }
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if saved > 0 {
        timeline::invalidate(&app).await
    }
    Ok(Json(json!({"saved":saved,"skipped":skipped})))
}
const CHECKS: &[(&str, &str)] = &[
    ("counts", include_str!("translations/audit/counts.sql")),
    ("leak_pin", include_str!("translations/audit/leak_pin.sql")),
    (
        "leak_translation",
        include_str!("translations/audit/leak_translation.sql"),
    ),
    ("mangled", include_str!("translations/audit/mangled.sql")),
    ("bullets", include_str!("translations/audit/bullets.sql")),
    ("panels", include_str!("translations/audit/panels.sql")),
    ("pro_tips", include_str!("translations/audit/pro_tips.sql")),
];
async fn audit(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Json<Value>> {
    let user = actor(&app, &h, false).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, user).await?;
    let days = q
        .get("sinceDays")
        .map(|s| {
            s.parse::<i32>()
                .ok()
                .filter(|d| (1..=3650).contains(d))
                .ok_or(BAD)
        })
        .transpose()?;
    let only = q
        .get("only")
        .into_iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if only.iter().any(|s| !CHECKS.iter().any(|(k, _)| k == s)) {
        return Err(BAD);
    }
    let mut out = json!({});
    for &(name, sql) in CHECKS {
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let started = std::time::Instant::now();
        let row = if name == "bullets" {
            tx.query_one(sql, &[&days]).await
        } else {
            tx.query_one(sql, &[]).await
        }
        .map_err(db_error)?;
        let data: Value = serde_json::from_str(row.get(0)).map_err(db_error)?;
        out[name] = json!({"ms":started.elapsed().as_millis(),"data":data});
    }
    tx.commit().await.map_err(db_error)?;
    Ok(Json(json!({"checks":out})))
}

pub(super) fn controls() -> String {
    let mut out = String::from(
        r#"<section id="translate"><h2>Translation queue</h2>
 <form id="translation-source" class="filters">
 <label>Source<select name="table"><option value="pins">Pins</option><option value="tips">Pro tips</option>"#,
    );
    for def in content::TABLES.iter() {
        let _ = write!(
            out,
            r#"<option value="{}">{}</option>"#,
            def.name,
            def.name.replace('-', " ")
        );
    }
    out.push_str(r#"</select></label><label>Language<select name="locale">"#);
    for &(code, label) in &locale::LANGUAGES[1..] {
        let _ = write!(out, r#"<option value="{code}">{label}</option>"#);
    }
    out.push_str(r#"</select></label><label>After<input type="number" name="after" min="0" value="0"></label><button>Load queue</button><button type="button" id="translation-coverage">Coverage</button></form>
 <p id="translation-status" role="status"></p><div id="translation-rows"></div>
 <details><summary>Run audit</summary><form class="filters" id="translation-audit"><label>Check<select name="only">"#);
    for &(name, _) in CHECKS {
        let _ = write!(out, "<option>{name}</option>");
    }
    out.push_str(r#"</select></label><label>Bullet check window in days<input name="sinceDays" type="number" min="1" max="3650" value="7"></label><button>Check</button></form><pre id="translation-report" role="status"></pre></details></section><script defer src="/assets/translations.js"></script>"#);
    out
}
