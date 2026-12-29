use super::*;
// Select globally as one URL can support multiple people.
pub(crate) async fn ingest(db: &mut Client, limit: i64, dry: bool) -> Job<bool> {
    let ids=db.query(r#"SELECT s.id FROM "Source" s WHERE EXISTS(SELECT 1 FROM "PersonSource" l WHERE l."sourceId"=s.id)
        AND (s.status='pending' OR (s.status='failed' AND s.attempts<3)) ORDER BY s.id LIMIT $1"#,&[&limit]).await?;
    println!("{} cited link(s) without a link wiki", ids.len());
    if dry || ids.is_empty() {
        return Ok(false);
    }
    let Some(provider) = Provider::new() else {
        println!("No model available. Use wiki:export and wiki:apply for manual review.");
        return Ok(false);
    };
    let mut saved = 0;
    for id in ids {
        let sid: i32 = id.get(0);
        let Some(row)=db.query_opt(r#"SELECT url,kind,text,"wikiVersion" FROM "Source" WHERE id=$1 AND (status='pending' OR (status='failed' AND attempts<3))"#,&[&sid]).await? else{continue};
        let url: &str = row.get(0);
        let old: Option<&str> = row.get(2);
        let version: i32 = row.get(3);
        let text = if let Some(t) = old {
            Some(t.to_owned())
        } else {
            read_text(url, row.get(1)).await
        };
        let Some(text) = text.filter(|t| !maintenance::blocked(t)) else {
            db.execute(r#"UPDATE "Source" SET status='failed',attempts=least(attempts+1,32767),"utcAttemptedDateTime"=now(),"lastError"='No readable text' WHERE id=$1 AND "wikiVersion"=$2 AND text IS NOT DISTINCT FROM $3 AND status IN ('pending','failed')"#,&[&sid,&version,&old]).await?;
            continue;
        };
        let Some(wiki)=provider.generate("Return a wiki with title, summary, factual Markdown body, tags array and optional topics of the same shape. Preserve dates and quotations.",json!({"url":url,"text":text})).await else{
            println!("Model unavailable for source {sid}. Remaining sources left pending.");
            break;
        };
        let tx = db.transaction().await?;
        if tx.query_opt(r#"SELECT id FROM "Source" WHERE id=$1 AND "wikiVersion"=$2 AND text IS NOT DISTINCT FROM $3 AND status IN ('pending','failed') FOR UPDATE"#,&[&sid,&version,&old]).await?.is_none(){continue}
        let result=shared::apply(&tx,&json!({"url":url,"text":text,"wiki":wiki,"generatedBy":format!("anthropic/{}",provider.model)}),true).await?;
        tx.commit().await?;
        println!("source {sid}: {}", txt(&result, "status"));
        saved += 1;
    }
    Ok(saved > 0)
}
