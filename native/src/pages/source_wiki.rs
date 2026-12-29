// The CLI and HTTP importer both accept only already cited sources. Neither
// reads the submitted URL over the network.
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, sync::LazyLock};
use tokio_postgres::{Error, Transaction};
pub(crate) fn wiki_key(raw: &str) -> Option<String> {
    let u = url::Url::parse(raw.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let host = u.host_str()?;
    let mut key = format!(
        "{}{}",
        host.strip_prefix("www.").unwrap_or(host),
        u.path().trim_end_matches('/')
    );
    if let Some(q) = u.query().filter(|q| !q.is_empty()) {
        key.push('?');
        key.push_str(q)
    }
    (key.encode_utf16().count() <= 2000).then_some(key)
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default().trim()
}
fn entries<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn fields(v: &Value) -> bool {
    ["title", "summary", "body"]
        .iter()
        .all(|&k| v[k].is_string())
        && v["tags"]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string))
}
fn page(v: &Value) -> bool {
    fields(v)
        && v.get("topics")
            .is_none_or(|a| a.as_array().is_some_and(|a| a.iter().all(fields)))
}
fn tree(v: &Value) -> Option<(&Value, &[Value])> {
    if page(v) {
        return Some((v, &[]));
    }
    let parts = entries(v, "parts");
    if parts.is_empty() || !parts.iter().all(page) {
        return None;
    }
    if parts.len() == 1 && v.get("root").is_none() {
        return Some((&parts[0], &[]));
    }
    page(&v["root"]).then_some((&v["root"], parts))
}
pub(super) fn check(v: &Value) -> bool {
    static ACTOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:[^\s/:]+/\S+|human:\S+|process:\S+)$").unwrap());
    wiki_key(text(v, "url")).is_some()
        && v.get("kind").is_none_or(|k| {
            matches!(
                k.as_str(),
                Some("web" | "tweet" | "youtube" | "pdf" | "podcast")
            )
        })
        && ["text", "title"]
            .iter()
            .all(|&k| v.get(k).is_none_or(Value::is_string))
        && v.get("generatedBy")
            .is_none_or(|a| a.as_str().is_some_and(|s| ACTOR.is_match(s)))
        && tree(&v["wiki"]).is_some()
}
pub(super) async fn pending(
    tx: &Transaction<'_>,
    limit: i64,
    offset: i64,
    pin: Option<i32>,
    force: bool,
) -> Result<Value, Error> {
    let row=tx.query_one(r#"WITH todo AS (SELECT s.id,s.url,s.kind,s.title,s.status,s."wikiVersion",s.attempts,s."lastError",s.text IS NOT NULL AS "hasText",array_agg(DISTINCT ps."pinId" ORDER BY ps."pinId") AS "pinIds"
 FROM "Source" s JOIN "PinSource" ps ON ps."sourceId"=s.id AND ps."utcRemovedDateTime" IS NULL JOIN "Pin" p ON p.id=ps."pinId" AND p."utcDeletedDateTime" IS NULL
 WHERE (s.status='pending' OR (s.status='failed' AND ($1 OR s.attempts<3))) AND ($2::integer IS NULL OR ps."pinId"=$2) GROUP BY s.id)
 SELECT jsonb_build_object('total',(SELECT count(*) FROM todo),'sources',coalesce((SELECT jsonb_agg(r ORDER BY id) FROM (SELECT * FROM todo ORDER BY id LIMIT $3 OFFSET $4) r),'[]'::jsonb))"#,&[&force,&pin,&limit,&offset]).await?;
    Ok(row.get(0))
}
fn trim(s: &str, n: usize) -> String {
    s.chars().filter(|c| *c != '\0').take(n).collect()
}
async fn insert(
    tx: &Transaction<'_>,
    id: i32,
    parent: Option<i32>,
    index: usize,
    kind: &str,
    page: &Value,
) -> Result<i32, Error> {
    let mut seen = HashSet::new();
    let tags = entries(page, "tags")
        .iter()
        .filter_map(Value::as_str)
        .map(|s| trim(&s.trim().to_lowercase(), 64))
        .filter(|s| !s.is_empty() && seen.insert(s.clone()))
        .take(8)
        .collect::<Vec<_>>();
    let row=tx.query_one(r#"INSERT INTO "SourceWiki"("sourceId","parentId",position,type,title,summary,body,tags) VALUES($1,$2,$3::int,$4,$5,$6,$7,$8::varchar[]) RETURNING id"#,&[&id,&parent,&(index as i32),&kind,&trim(text(page,"title"),1024),&trim(text(page,"summary"),2000),&text(page,"body").replace('\0',""),&tags]).await?;
    Ok(row.get(0))
}
pub(crate) async fn apply(
    tx: &Transaction<'_>,
    entry: &Value,
    rewrite: bool,
) -> Result<Value, Error> {
    let url = text(entry, "url");
    let Some(key) = wiki_key(url) else {
        return Ok(json!({"url":url,"status":"error","message":"invalid URL"}));
    };
    let Some((root, parts)) = tree(&entry["wiki"]).filter(|_| check(entry)) else {
        return Ok(json!({"url":url,"status":"error","message":"invalid wiki"}));
    };
    let Some(row)=tx.query_opt(r#"SELECT s.id,s.kind::text,s.status::text,s."wikiVersion",s.text IS NOT NULL FROM "Source" s WHERE s."urlKey"=$1 AND EXISTS(SELECT FROM "PinSource" l JOIN "Pin" p ON p.id=l."pinId" WHERE l."sourceId"=s.id AND l."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL) FOR UPDATE"#,&[&key]).await? else{return Ok(json!({"url":url,"status":"skipped","message":"no pin cites this link"}))};
    let id: i32 = row.get(0);
    let version: i32 = row.get(3);
    if !rewrite && row.get::<_, &str>(2) == "ready" && version > 0 {
        return Ok(
            json!({"url":url,"status":"unchanged","message":format!("already has wiki version {version}")}),
        );
    }
    let kind = match entry["kind"].as_str().unwrap_or_else(|| row.get(1)) {
        "youtube" => "YouTube Video",
        "tweet" => "Social Post",
        "podcast" => "Podcast Episode",
        "pdf" => "Document",
        _ => "Web Page",
    };
    let name = trim(
        entry["title"]
            .as_str()
            .unwrap_or_else(|| text(root, "title")),
        1024,
    );
    if let Some(raw) = entry["text"]
        .as_str()
        .filter(|s| !s.is_empty() && (rewrite || !row.get::<_, bool>(4)))
    {
        let stored = trim(raw, 240000);
        let hash = hex::encode(Sha256::digest(stored.as_bytes()));
        tx.execute(r#"UPDATE "Source" SET text=$2,"textHash"=$3,"utcFetchedDateTime"=now(),title=coalesce($4,title) WHERE id=$1"#,&[&id,&stored,&hash,&entry["title"].as_str().map(|_|&name)]).await?;
    }
    tx.execute(r#"DELETE FROM "SourceWiki" WHERE "sourceId"=$1"#, &[&id])
        .await?;
    let root_id = insert(tx, id, None, 0, kind, root).await?;
    let mut pages = vec![];
    if parts.is_empty() {
        pages.push((root_id, root))
    }
    for (index, part) in parts.iter().enumerate() {
        let page_id = insert(tx, id, Some(root_id), index, "Source Part", part).await?;
        pages.push((page_id, part));
    }
    for (parent, page) in pages {
        for (pos, topic) in entries(page, "topics").iter().take(8).enumerate() {
            insert(tx, id, Some(parent), pos, "Topic", topic).await?;
        }
    }
    let date = text(root, "lastModified").parse::<chrono::NaiveDate>().ok();
    let actor = trim(
        entry["generatedBy"]
            .as_str()
            .unwrap_or("process:manual-import"),
        128,
    );
    let version:i32=tx.query_one(r#"UPDATE "Source" SET status='ready',"wikiVersion"="wikiVersion"+1,attempts=0,"lastError"=NULL,title=coalesce(title,$2),"generatedBy"=$3,"sourceModifiedDate"=$4,"utcAttemptedDateTime"=now(),"utcBuiltDateTime"=now() WHERE id=$1 RETURNING "wikiVersion""#,&[&id,&name,&actor,&date]).await?.get(0);
    Ok(json!({"url":url,"sourceId":id,"status":"saved","version":version}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_and_tree() {
        assert_eq!(
            wiki_key("https://WWW.Example.ORG/test///?q=x#page").as_deref(),
            Some("example.org/test?q=x")
        );
        let page = json!({"title":"Check","body":"Content","summary":"Brief","tags":[]});
        let mut item = json!({"url":"https://example.org/","wiki":{"parts":[page,page]}});
        assert!(!check(&item));
        item["wiki"]["root"] = page;
        assert!(check(&item));
        item["generatedBy"] = "wrong actor".into();
        assert!(!check(&item));
    }
}
