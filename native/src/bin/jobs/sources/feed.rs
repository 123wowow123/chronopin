// Shared by interactive decisions and the trusted review/backfill jobs.
use serde_json::{Value as V, json};
use std::collections::HashSet;
use tokio_postgres::{Error, Transaction};
type Key = fn(&str) -> Option<String>;
fn clipped(v: &V, k: &str, max: usize) -> Option<String> {
    Some(v[k].as_str()?.trim())
        .filter(|s| !s.is_empty() && !s.contains('\0'))
        .map(|s| s.chars().take(max).collect())
}
pub(super) async fn add(
    tx: &Transaction<'_>,
    id: i32,
    actor: i32,
    related: Option<i32>,
    refs: &[V],
    key: Key,
) -> Result<Vec<V>, Error> {
    let Some(pin)=tx.query_opt(r#"SELECT "userId","sourceUrl","allDay",jsonb_build_object('start',"utcStartDateTime",'end',"utcEndDateTime") FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id]).await? else{return Ok(vec![])};
    let owner = pin.get::<_, Option<i32>>(0);
    let mut seen = HashSet::new();
    if let Some(k) = pin.get::<_, Option<&str>>(1).and_then(key) {
        seen.insert(k);
    }
    for row in tx
        .query(r#"SELECT url FROM "PinReference" WHERE "pinId"=$1"#, &[&id])
        .await?
    {
        if let Some(k) = key(row.get(0)) {
            seen.insert(k);
        }
    }
    let credit = (owner != Some(actor)).then_some(actor);
    let mut added = vec![];
    for r in refs.iter().take(10) {
        let Some(url) = r["url"]
            .as_str()
            .map(str::trim)
            .filter(|s| s.len() <= 4000 && !s.chars().any(char::is_control))
        else {
            continue;
        };
        if !key(url).is_some_and(|k| seen.insert(k)) {
            continue;
        }
        let title = clipped(r, "title", 1024);
        let reasoning = clipped(r, "reasoning", 2000);
        let confidence = r["confidence"].as_i64().unwrap_or(50).clamp(0, 100) as i16;
        let day = |k: &str| r[k].as_str()?.parse::<chrono::NaiveDate>().ok();
        let (published, start) = (day("publishedDate"), day("startDate"));
        let end = day("endDate").filter(|d| start.is_none_or(|s| *d >= s));
        tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,"publishedDate","startDate","endDate",reasoning,"addedByUserId") VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"#,&[&id,&url,&title,&confidence,&published,&start,&end,&reasoning,&credit]).await?;
        added.push(json!({"url":url,"title":title,"confidence":confidence,"publishedDate":published,"startDate":start,"endDate":end}));
    }
    if added.is_empty() {
        return Ok(added);
    }
    let mut changes = vec![];
    if pin.get::<_, bool>(2) {
        tx.execute(include_str!("../reference_dates.sql"), &[&id, &"UTC"])
            .await?;
        let before: V = pin.get(3);
        let after:V=tx.query_one(r#"SELECT jsonb_build_object('start',"utcStartDateTime",'end',"utcEndDateTime") FROM "Pin" WHERE id=$1"#,&[&id]).await?.get(0);
        for f in ["start", "end"] {
            if before[f] != after[f] {
                changes.push(json!({"field":f,"before":before[f],"after":after[f],"allDay":true}));
            }
        }
    }
    tx.execute(
        r#"UPDATE "Pin" SET "utcUpdatedDateTime"=now() WHERE id=$1"#,
        &[&id],
    )
    .await?;
    let kind = if related.is_some() {
        "duplicate"
    } else {
        "reference"
    };
    tx.execute(r#"INSERT INTO "PinUpdate" ("pinId",kind,"userId","relatedPinId",changes,"references") VALUES($1,$2,$3,$4,$5,$6)"#,&[&id,&kind,&actor,&related,&V::Array(changes),&json!(added)]).await?;
    if let Some(owner) = owner.filter(|o| *o != actor) {
        tx.execute(r#"INSERT INTO "Notification" ("userId","actorId",type,"pinId") VALUES($1,$2,'reference',$3) ON CONFLICT DO NOTHING"#,&[&owner,&actor,&id]).await?;
    }
    Ok(added)
}
pub(super) async fn feed(
    tx: &Transaction<'_>,
    a: i32,
    b: i32,
    actor: Option<i32>,
    key: Key,
) -> Result<Option<i32>, Error> {
    // Lock the pair before checking the update log so concurrent retries see the first import.
    let Some(pair)=tx.query_opt(r#"SELECT p.id,q.id,coalesce(q."userId",d."decidedByUserId"),
 jsonb_build_object('url',q."sourceUrl",'title',q.title,'reasoning',q."dateConfidenceReasoning",
 'confidence',CASE lower(q."dateConfidence") WHEN 'confirmed' THEN 90 WHEN 'scheduled' THEN 75 WHEN 'estimated' THEN 50 WHEN 'delayed' THEN 40 WHEN 'cancelled' THEN 40 ELSE 25 END,
 'startDate',days.s,'endDate',CASE WHEN days.e>days.s THEN days.e END)
 FROM "PinDuplicate" d JOIN "Pin" p ON p.id IN(d."pinId",d."otherPinId") JOIN "Pin" q ON q.id IN(d."pinId",d."otherPinId")
 CROSS JOIN LATERAL (SELECT (q."utcStartDateTime" AT TIME ZONE 'UTC')::date AS s,(q."utcEndDateTime" AT TIME ZONE 'UTC')::date-CASE WHEN q."allDay" THEN 1 ELSE 0 END AS e)days
 WHERE d."pinId"=$1 AND d."otherPinId"=$2 AND d.status='confirmed' AND p."utcDeletedDateTime" IS NULL AND q."utcDeletedDateTime" IS NULL
 AND q."utcCreatedDateTime">=p."utcCreatedDateTime"+interval '1 hour' AND nullif(q."sourceUrl",'') IS NOT NULL
 AND ($3::int IS NULL OR p."userId"=$3 OR EXISTS(SELECT 1 FROM "User" WHERE id=$3 AND role='admin' AND "utcDeletedDateTime" IS NULL)) FOR UPDATE OF d,p,q"#,&[&a,&b,&actor]).await? else{return Ok(None)};
    let (older, newer) = (pair.get::<_, i32>(0), pair.get::<_, i32>(1));
    let Some(user) = pair.get::<_, Option<i32>>(2) else {
        return Ok(None);
    };
    if tx.query_opt(r#"SELECT 1 FROM "PinUpdate" WHERE "pinId"=$1 AND "relatedPinId"=$2 AND kind='duplicate' LIMIT 1"#,&[&older,&newer]).await?.is_some(){return Ok(None)}
    let mut refs = vec![pair.get::<_, V>(3)];
    refs.extend(
        tx.query(
            r#"SELECT to_jsonb(r) FROM "PinReference" r WHERE "pinId"=$1 ORDER BY id LIMIT 9"#,
            &[&newer],
        )
        .await?
        .iter()
        .map(|r| r.get::<_, V>(0)),
    );
    Ok((!add(tx, older, user, Some(newer), &refs, key)
        .await?
        .is_empty())
    .then_some(older))
}
