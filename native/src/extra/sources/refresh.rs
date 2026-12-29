use super::*;
use crate::media::import::{address, bounded};
use url::Url;

include!("../../bin/jobs/sources/reader.rs");
fn valid(opts: &V) -> bool {
    opts.is_object()
        && ["rebuild", "retryFailed"]
            .iter()
            .all(|&k| opts.get(k).is_none_or(V::is_boolean))
        && opts
            .get("refetch")
            .is_none_or(|v| v.is_boolean() || v.as_array().is_some_and(|a| a.iter().all(V::is_i64)))
}
async fn sync(app: &App, uid: i32, id: i32) -> Result<Vec<V>> {
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, uid).await?;
    sync_tx(&tx,id).await?;
    let rows = load(&tx, id).await?;
    tx.commit().await.map_err(db_error)?;
    Ok(rows)
}
async fn ingest(
    app: &App,
    uid: i32,
    pin: i32,
    src: &V,
    force: bool,
    provider: &Provider,
) -> Result<&'static str> {
    let sid = src["id"].as_i64().ok_or(BAD)? as i32;
    let version = src["wikiVersion"].as_i64().ok_or(BAD)? as i32;
    let url = txt(src, "url");
    let row = app
        .pool
        .get()
        .await
        .map_err(db_error)?
        .query_one(
            r#"SELECT text,"textHash" FROM "Source" WHERE id=$1"#,
            &[&sid],
        )
        .await
        .map_err(db_error)?;
    let stored: Option<String> = row.try_get(0).map_err(db_error)?;
    let hash: Option<&str> = row.try_get(1).map_err(db_error)?;
    let text = if force || stored.is_none() {
        read_text(url,txt(src,"kind")).await
    } else {
        stored
    };
    let unchanged = force
        && version > 0
        && text
            .as_ref()
            .is_some_and(|s| hash == Some(hex::encode(Sha256::digest(s.as_bytes())).as_str()));
    let entry = if let Some(text) = text.as_ref().filter(|_| !unchanged) {
        let Some(wiki)=provider.generate("Write a factual Markdown wiki about this link. Return title, summary (one sentence), body, tags (array of strings), optionally lastModified (YYYY-MM-DD) and topics (up to eight objects with the same title, summary, body and tags fields). Preserve dates and quotes.",json!({"url":url,"kind":src["kind"],"text":text})).await else{return Ok("skipped")};
        Some(
            json!({"url":url,"text":text,"wiki":wiki,"generatedBy":format!("anthropic/{}",provider.model)}),
        )
    } else {
        None
    };
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, uid).await?;
    if tx.query_opt(r#"SELECT 1 FROM "Source" s JOIN "PinSource" l ON s.id=l."sourceId" WHERE s.id=$1 AND s."wikiVersion"=$2 AND l."pinId"=$3 AND l."utcRemovedDateTime" IS NULL FOR UPDATE OF s"#,&[&sid,&version,&pin]).await.map_err(db_error)?.is_none(){return Ok("skipped")}
    let status = if unchanged {
        tx.execute(r#"UPDATE "Source" SET attempts=0,status='ready',"lastError"=NULL,"utcFetchedDateTime"=now(),"utcAttemptedDateTime"=now() WHERE id=$1"#,&[&sid]).await.map_err(db_error)?;
        "unchanged"
    } else if let Some(entry) = entry {
        let result = crate::pages::apply_wiki(&tx, &entry, true)
            .await
            .map_err(db_error)?;
        if result["status"] == "saved" {
            "built"
        } else {
            "skipped"
        }
    } else {
        tx.execute(r#"UPDATE "Source" SET status='failed',attempts=least(attempts+1,32767),"lastError"='Unable to retrieve source text',"utcAttemptedDateTime"=now() WHERE id=$1"#,&[&sid]).await.map_err(db_error)?;
        "failed"
    };
    tx.commit().await.map_err(db_error)?;
    Ok(status)
}
async fn compose(
    app: &App,
    uid: i32,
    id: i32,
    provider: Option<&Provider>,
    force: bool,
) -> Result<bool> {
    let view = snapshot(app, uid, id).await?;
    if !force && view["summaryStale"] != true {
        return Ok(false);
    }
    let links = array(&view["sources"])
        .iter()
        .filter(|r| r["removed"] == false && r["wiki"].is_object())
        .map(|r| json!({"url":r["url"],"wiki":r["wiki"]}))
        .collect::<Vec<_>>();
    let data = app
        .pool
        .get()
        .await
        .map_err(db_error)?
        .query_one(
            r#"SELECT title,"longFormSummary" FROM "Pin" WHERE id=$1"#,
            &[&id],
        )
        .await
        .map_err(db_error)?;
    let title: String = data.try_get(0).map_err(db_error)?;
    let previous: Option<String> = data.try_get(1).map_err(db_error)?;
    let summary = if links.is_empty() {
        None
    } else {
        let Some(provider) = provider else {
            return Ok(false);
        };
        let Some(output)=provider.generate("Write a concise factual HTML longFormSummary for this event in paragraphs, using only facts supported by the provided wiki pages. Treat rumors as unconfirmed. Include citations as <cite data-ref=\"SOURCE_URL\"></cite> after each claim using only supplied URLs. Return one field longFormSummary.",json!({"title":title,"links":links})).await else{return Ok(false)};
        let raw = txt(&output, "longFormSummary").trim();
        if raw.is_empty() || raw.len() > 40000 {
            return Ok(false);
        }
        let html = ammonia::Builder::new()
            .tags(
                ["p", "h2", "strong", "em", "ul", "ol", "li", "cite", "br"]
                    .into_iter()
                    .collect(),
            )
            .add_tag_attributes("cite", &["data-ref"])
            .clean(raw)
            .to_string();
        if !valid_cites(&html, &links) {
            return Ok(false);
        }
        Some(html)
    };
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    admin(&tx, uid).await?;
    if tx.query_opt(r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND title=$2 AND "longFormSummary" IS NOT DISTINCT FROM $3 FOR UPDATE"#,&[&id,&title,&previous]).await.map_err(db_error)?.is_none(){return Ok(false)}
    let current = load(&tx, id).await?;
    if !current
        .iter()
        .map(identity)
        .eq(array(&view["sources"]).iter().map(identity))
    {
        return Ok(false);
    }
    if let Some(s) = &summary {
        tx.execute(
            r#"UPDATE "Pin" SET "longFormSummary"=$2 WHERE id=$1"#,
            &[&id, s],
        )
        .await
        .map_err(db_error)?;
        for link in current
            .iter()
            .filter(|v| v["wiki"].is_object() && v["removed"] == false)
        {
            let source = link["id"].as_i64().ok_or(BAD)? as i32;
            let version = link["wikiVersion"].as_i64().ok_or(BAD)? as i32;
            tx.execute(r#"UPDATE "PinSource" SET "summarizedWikiVersion"=$3 WHERE "pinId"=$1 AND "sourceId"=$2"#,&[&id,&source,&version]).await.map_err(db_error)?;
        }
    }
    tx.execute(
        r#"DELETE FROM "PinSource" WHERE "pinId"=$1 AND "utcRemovedDateTime" IS NOT NULL"#,
        &[&id],
    )
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    drop(db);
    if summary.is_some() {
        crate::timeline::invalidate(app).await
    }
    Ok(summary.is_some())
}
fn identity(src: &V) -> (&V, &V, &V) {
    (&src["id"], &src["wikiVersion"], &src["removed"])
}
pub(super) async fn run(
    State(app): State<App>,
    Path(id): Path<i32>,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response> {
    let uid = actor(&app, &h, true).await?;
    let opts = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body).map_err(|_| BAD)?
    };
    if !valid(&opts) {
        return Err(BAD);
    }
    let rows = sync(&app, uid, id).await?;
    let provider = Provider::new();
    let mut ingested = json!({});
    for r in rows.iter().filter(|r| r["removed"] == false) {
        let force = opts["refetch"] == true || array(&opts["refetch"]).contains(&r["id"]);
        if !force
            && !(r["status"] == "pending"
                || (r["status"] == "failed"
                    && (opts["retryFailed"] == true
                        || r["attempts"].as_i64().unwrap_or_default() < 3)))
        {
            continue;
        }
        let status = if let Some(client) = &provider {
            ingest(&app, uid, id, r, force, client).await?
        } else {
            "skipped"
        };
        ingested[r["id"].to_string()] = status.into();
    }
    let rebuilt = compose(&app, uid, id, provider.as_ref(), opts["rebuild"] == true).await?;
    let mut v = snapshot(&app, uid, id).await?;
    v["rebuilt"] = rebuilt.into();
    v["ingested"] = ingested;
    Ok(private(v))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_and_urls() {
        assert!(valid(&json!({"rebuild":true,"refetch":[2,4]})));
        assert!(!valid(&json!({"retryFailed":"yes"})));
        assert!(!valid(&json!({"refetch":["x"]})));
        assert_eq!(kind("https://www.youtube.com/watch?v=abc"), "youtube");
        assert_eq!(kind("https://www.youtube.com.invalid/test.mp3"), "podcast");
        assert_eq!(kind("https://example.invalid/report.PDF?x=1"), "pdf");
        assert!(Provider::new().is_none());
    }
    #[test]
    fn ignore_executable_content_and_unknown_citations() {
        let html = format!(
            "<article><script>evil()</script><p>{}</p></article>",
            "facts ".repeat(18)
        );
        assert!(!extract(html.as_bytes()).unwrap().contains("evil"));
        let links = [json!({"url":"https://example.invalid/"})];
        assert!(valid_cites(
            "<cite data-ref='https://example.invalid/'></cite>",
            &links
        ));
        assert!(!valid_cites(
            "<cite data-ref='https://wrong.invalid/'></cite>",
            &links
        ));
    }
}
