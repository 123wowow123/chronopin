use super::*;

pub(super) fn blocked(text: &str) -> bool {
    let text = text.trim().to_ascii_lowercase();
    text.is_empty()
        || [
            "verify you are human",
            "checking your browser",
            "verifying you are human",
            "just a moment...",
            "please enable javascript",
            "access denied",
            "checking your connection",
            "captcha",
            "attention required! | cloudflare",
            "this page isn't available",
            "not found | 404",
        ]
        .iter()
        .any(|p| text.contains(p))
}
pub(super) async fn store(
    db: &Client,
    sid: i32,
    version: i32,
    text: &str,
    before: Option<&str>,
) -> Job<bool> {
    let text = text
        .chars()
        .filter(|c| *c != '\0')
        .take(240000)
        .collect::<String>();
    let hash = hex::encode(Sha256::digest(text.as_bytes()));
    Ok(db.execute(r#"UPDATE "Source" SET text=$2,"textHash"=$3,"utcFetchedDateTime"=now(),status='pending',attempts=0,"lastError"=NULL
 WHERE id=$1 AND "wikiVersion"=$4 AND text IS NOT DISTINCT FROM $5"#,&[&sid,&text,&hash,&version,&before]).await?==1)
}
pub(super) async fn refresh(
    db: &mut Client,
    id: i32,
    provider: Option<&Provider>,
    retry: bool,
    force: bool,
    rebuild: bool,
) -> Job<bool> {
    let tx = db.transaction().await?;
    as_job(sync_tx(&tx, id).await)?;
    let links = as_job(load(&tx, id).await)?;
    tx.commit().await?;
    for link in links.iter().filter(|s| s["removed"] == false) {
        if !force
            && link["status"] != "pending"
            && !(link["status"] == "failed"
                && (retry || link["attempts"].as_i64().unwrap_or(3) < 3))
        {
            continue;
        }
        let Some(provider) = provider else { continue };
        let sid = link["id"].as_i64().ok_or("No source id")? as i32;
        let version = link["wikiVersion"].as_i64().ok_or("No version")? as i32;
        let url = txt(link, "url");
        let row = db
            .query_one(
                r#"SELECT text,"textHash" FROM "Source" WHERE id=$1"#,
                &[&sid],
            )
            .await?;
        let old: Option<&str> = row.try_get(0)?;
        let text = if force || old.is_none() {
            read_text(url, txt(link, "kind")).await
        } else {
            old.map(str::to_owned)
        };
        let Some(text) = text.filter(|t| !blocked(t)) else {
            db.execute(r#"UPDATE "Source" SET status='failed',attempts=least(attempts+1,32767),"utcAttemptedDateTime"=now(),"lastError"='No readable text' WHERE id=$1 AND "wikiVersion"=$2"#,&[&sid,&version]).await?;
            continue;
        };
        if force
            && version > 0
            && row.get::<_, Option<String>>(1) == Some(hex::encode(Sha256::digest(text.as_bytes())))
        {
            db.execute(r#"UPDATE "Source" SET status='ready',attempts=0,"utcFetchedDateTime"=now(),"lastError"=NULL WHERE id=$1 AND "wikiVersion"=$2"#,&[&sid,&version]).await?;
            continue;
        }
        let Some(wiki)=provider.generate("Return a wiki with title, summary, factual Markdown body, tags array and optional topics of the same shape. Preserve dates and quotations.",json!({"url":url,"text":text})).await else{continue};
        let tx = db.transaction().await?;
        if tx.query_opt(r#"SELECT id FROM "Source" WHERE id=$1 AND "wikiVersion"=$2 AND text IS NOT DISTINCT FROM $3 FOR UPDATE"#,&[&sid,&version,&old]).await?.is_none(){continue}
        let result=shared::apply(&tx,&json!({"url":url,"text":text,"wiki":wiki,"generatedBy":format!("anthropic/{}",provider.model)}),true).await?;
        tx.commit().await?;
        println!("source {sid}: {}", txt(&result, "status"));
    }
    let tx = db.transaction().await?;
    let rows = as_job(load(&tx, id).await)?;
    tx.commit().await?;
    if !rebuild && !stale(&rows) {
        return Ok(false);
    }
    let links = rows
        .iter()
        .filter(|s| s["removed"] == false && s["wiki"].is_object())
        .map(|s| json!({"url":s["url"],"wiki":s["wiki"]}))
        .collect::<Vec<_>>();
    let before = db
        .query_one(
            r#"SELECT title,"longFormSummary" FROM "Pin" WHERE id=$1"#,
            &[&id],
        )
        .await?;
    let title: &str = before.try_get(0)?;
    let previous: Option<&str> = before.try_get(1)?;
    let html = if !links.is_empty() {
        let Some(provider) = provider else {
            return Ok(false);
        };
        let Some(result)=provider.generate("Write factual HTML paragraphs for the event using only cited wiki pages. Mark unconfirmed claims. Cite claims with <cite data-ref=\"SOURCE_URL\"></cite>. Return JSON field longFormSummary.",json!({"title":title,"links":links})).await else{return Ok(false)};
        let raw = txt(&result, "longFormSummary");
        if raw.len() > 40000 {
            return Ok(false);
        }
        let html = ammonia::Builder::new()
            .tags(
                ["p", "ul", "ol", "li", "em", "strong", "h2", "br", "cite"]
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
    } else {
        None
    };
    let tx = db.transaction().await?;
    if tx.query_opt(r#"SELECT 1 FROM "Pin" WHERE id=$1 AND title=$2 AND "longFormSummary" IS NOT DISTINCT FROM $3 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&id,&title,&previous]).await?.is_none()||rows!=as_job(load(&tx,id).await)?{return Ok(false)}
    if let Some(text) = &html {
        tx.execute(
            r#"UPDATE "Pin" SET "longFormSummary"=$2 WHERE id=$1"#,
            &[&id, text],
        )
        .await?;
        for s in rows
            .iter()
            .filter(|s| s["removed"] == false && s["wiki"].is_object())
        {
            let sid = s["id"].as_i64().ok_or("No source id")? as i32;
            let version = s["wikiVersion"].as_i64().ok_or("No version")? as i32;
            tx.execute(r#"UPDATE "PinSource" SET "summarizedWikiVersion"=$3 WHERE "pinId"=$1 AND "sourceId"=$2"#,&[&id,&sid,&version]).await?;
        }
    }
    tx.execute(
        r#"DELETE FROM "PinSource" WHERE "pinId"=$1 AND "utcRemovedDateTime" IS NOT NULL"#,
        &[&id],
    )
    .await?;
    tx.commit().await?;
    Ok(html.is_some())
}
pub(super) async fn sync(db: &mut Client, args: &[String]) -> Job<()> {
    let (rest, mut ids) = selected(args, "--pin")?;
    let opts = parse(
        &rest,
        &["all", "retry-failed", "refetch", "rebuild", "dry-run"],
        &["limit"],
    )?;
    let dry = opts.contains_key("dry-run");
    let retry = opts.contains_key("retry-failed");
    if ids.is_empty() {
        if opts.contains_key("all") {
            let rows = db
                .query(
                    r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL ORDER BY id"#,
                    &[],
                )
                .await?;
            println!("{} pins for link synchronization", rows.len());
            if !dry {
                for r in rows {
                    let tx = db.transaction().await?;
                    as_job(sync_tx(&tx, r.get(0)).await)?;
                    tx.commit().await?
                }
            }
        }
        ids=db.query(r#"SELECT l."pinId" FROM "PinSource" l JOIN "Source" s ON s.id=l."sourceId" JOIN "Pin" p ON p.id=l."pinId"
 WHERE p."utcDeletedDateTime" IS NULL AND (l."utcRemovedDateTime" IS NOT NULL OR s.status='pending' OR (s.status='failed' AND ($1 OR s.attempts<3)) OR s."wikiVersion">coalesce(l."summarizedWikiVersion",0)) GROUP BY 1 ORDER BY bool_or(s.status IN ('pending','failed')) DESC,1"#,&[&retry]).await?.into_iter().map(|r|r.get(0)).collect();
    }
    ids.truncate(number(&opts, "limit", 100000)?);
    println!("{} pins to refresh", ids.len());
    if dry {
        return Ok(());
    }
    let provider = Provider::new();
    let mut rebuilt = 0;
    for id in ids {
        if refresh(
            db,
            id,
            provider.as_ref(),
            retry,
            opts.contains_key("refetch"),
            opts.contains_key("rebuild"),
        )
        .await?
        {
            rebuilt += 1
        }
    }
    println!("{rebuilt} summaries written");
    Ok(())
}
async fn archived(url: &str, near: &str) -> Option<Option<String>> {
    let request = Url::parse_with_params(
        "https://archive.org/wayback/available",
        &[("url", url), ("timestamp", near)],
    )
    .ok()?;
    let data = external::json(request.as_str(), 0).await?;
    let closest = &data["archived_snapshots"]["closest"];
    if data["archived_snapshots"].is_object() && closest.is_null() {
        return Some(None);
    }
    let stamp = txt(closest, "timestamp");
    if stamp.len() != 14 || !stamp.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let url = address(url).ok()?;
    let raw = read_text(
        &format!("https://web.archive.org/web/{stamp}id_/{url}"),
        "web",
    )
    .await?;
    Some(Some(raw))
}
async fn recover_row(
    row: tokio_postgres::Row,
    cmd: &str,
    archive_only: bool,
    live_only: bool,
) -> Job<(i32, i32, Option<String>, Option<String>, bool)> {
    let id: i32 = row.try_get(0)?;
    let url: &str = row.try_get(1)?;
    let typ: &str = row.try_get(2)?;
    let old: Option<String> = row.try_get(3)?;
    let version: i32 = row.try_get(4)?;
    let mut dead = false;
    let mut text = if archive_only {
        None
    } else {
        read_text(url, typ).await.filter(|t| !blocked(t))
    };
    if cmd == "wiki:recover-dead" && typ != "youtube" && text.as_ref().is_none_or(|t| t.len() < 500)
    {
        text = None;
        if !live_only && let Some(v) = archived(url, row.try_get(6)?).await {
            dead = v.is_none();
            text = v.filter(|s| s.len() >= 500 && !blocked(s));
        }
    } else if cmd == "wiki:transcripts" {
        text = text.map(|s| format!("{}\n\nTranscript:\n{s}", old.as_deref().unwrap_or_default()));
    } else if cmd == "wiki:refetch-blocked" {
        dead = text.is_none()
    }
    Ok((id, version, old, text, dead))
}
pub(super) async fn recover(db: &Client, cmd: &str, args: &[String]) -> Job<()> {
    let (rest, ids) = selected(args, "--id")?;
    let opts = parse(
        &rest,
        &["apply", "force", "live-only", "archive-only", "dry-run"],
        &["offset", "limit", "delay", "concurrency"],
    )?;
    let video = cmd == "wiki:transcripts";
    let recover = cmd == "wiki:recover-dead";
    let apply = (video || opts.contains_key("apply")) && !opts.contains_key("dry-run");
    let archive = opts.contains_key("archive-only");
    let live = opts.contains_key("live-only");
    if archive && live {
        return Err("Choose one source mode".into());
    }
    let concurrency = number(&opts, "concurrency", if recover { 4 } else { 1 })?.clamp(1, 8);
    let delay = opts
        .get("delay")
        .map(|s| s.parse::<f64>())
        .transpose()?
        .unwrap_or(if video {
            4.
        } else if recover {
            2.
        } else {
            0.
        });
    if !(0.0..=600.).contains(&delay) {
        return Err("Invalid delay".into());
    }
    if apply && !online() {
        return Err("Reading sources requires online mode".into());
    }
    if recover
        && apply
        && !db
            .query_one("SELECT pg_try_advisory_lock($1)", &[&0x7a11c0de_i64])
            .await?
            .get::<_, bool>(0)
    {
        return Err("Source recovery is already running".into());
    }
    let rows=db.query(r#"SELECT s.id,s.url,s.kind,s.text,s."wikiVersion",s.status,coalesce(to_char(min(p."utcStartDateTime"),'YYYYMMDD'),'') FROM "Source" s LEFT JOIN "PinSource" l ON l."sourceId"=s.id AND l."utcRemovedDateTime" IS NULL LEFT JOIN "Pin" p ON p.id=l."pinId" AND p."utcDeletedDateTime" IS NULL WHERE (cardinality($1::int[])=0 OR s.id=ANY($1)) AND CASE WHEN $2 THEN s.kind='youtube' AND coalesce(s.text,'') NOT LIKE '%Transcript:%' ELSE s."wikiVersion"=0 END GROUP BY s.id HAVING NOT $3::boolean OR count(p.id)>0 ORDER BY s.id"#,&[&ids,&video,&recover]).await?;
    let rows = rows
        .into_iter()
        .filter(|r| {
            let typ = r.get::<_, &str>(2);
            let text = r.get::<_, Option<&str>>(3).unwrap_or_default();
            video
                || if recover {
                    opts.contains_key("force")
                        || text.trim().is_empty()
                        || (typ != "youtube" && (blocked(text) || text.len() < 500))
                } else {
                    matches!(typ, "web" | "tweet")
                        && (r.get::<_, &str>(5) == "failed" || blocked(text))
                }
        })
        .skip(number(&opts, "offset", 0)?)
        .take(number(&opts, "limit", 100000)?)
        .collect::<Vec<_>>();
    println!("{} sources selected", rows.len());
    if !apply {
        return Ok(());
    }
    let mut queue = stream::iter(rows.into_iter().map(|row| async move {
        let result = recover_row(row, cmd, archive, live).await;
        tokio::time::sleep(Duration::from_secs_f64(delay)).await;
        result
    }))
    .buffer_unordered(concurrency);
    let mut saved = 0;
    while let Some(out) = queue.next().await {
        let (id, version, prior, text, dead) = out?;
        if let Some(t) = text {
            if store(db, id, version, &t, prior.as_deref()).await? {
                saved += 1
            }
        } else if dead {
            let message = if recover {
                "No live or archived article available"
            } else {
                "Could not read source"
            };
            db.execute(r#"UPDATE "Source" SET status='failed',attempts=CASE WHEN $4 THEN 3 ELSE least(attempts+1,32767) END,"lastError"=$2,"utcAttemptedDateTime"=now() WHERE id=$1 AND "wikiVersion"=0 AND text IS NOT DISTINCT FROM $3"#,&[&id,&message,&prior,&recover]).await?;
        }
    }
    println!("{saved} sources updated");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_pages() {
        assert!(blocked("Just a moment..."));
        assert!(!blocked("An actual report."));
    }
}
