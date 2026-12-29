use super::*;
include!("similarity.rs");
#[path = "research.rs"]
mod research;
fn id(opts: &BTreeMap<String, String>) -> Job<Option<i32>> {
    let Some(id) = opts.get("id") else {
        return Ok(None);
    };
    Ok(Some(
        id.parse::<i32>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or("Expected positive --id")?,
    ))
}
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Job<()> {
    if cmd == "suggestions:review" {
        return feedback(db, args).await;
    }
    let verify = cmd == "duplicates:verify";
    let opts = parse(
        args,
        if verify {
            &["dry-run", "all"]
        } else {
            &["dry-run"]
        },
        &["id"],
    )?;
    let selected = id(&opts)?;
    let dry = opts.contains_key("dry-run");
    if cmd == "duplicates:suggest" {
        return suggest(db, selected, dry).await;
    }
    let status = if verify { "suggested" } else { "confirmed" };
    let pairs=db.query(r#"SELECT d."pinId", d."otherPinId", a.title,b.title FROM "PinDuplicate" d JOIN "Pin" a ON a.id=d."pinId" JOIN "Pin" b ON b.id=d."otherPinId"
 WHERE a."utcDeletedDateTime" IS NULL AND b."utcDeletedDateTime" IS NULL AND d.status=$1 AND ($2::int IS NULL OR $2 IN(d."pinId",d."otherPinId")) AND ($3 OR d.verdict IS NULL) ORDER BY 1,2"#,&[&status,&selected,&(!verify||opts.contains_key("all"))]).await?;
    let provider = Provider::new();
    let mut count = 0;
    for r in &pairs {
        let (a, b) = (r.get::<_, i32>(0), r.get::<_, i32>(1));
        if dry {
            println!("{a}/{b} {} | {}", r.get::<_, &str>(2), r.get::<_, &str>(3));
            continue;
        }
        if verify {
            let Some(p) = provider.as_ref() else { continue };
            let (Some(first), Some(second)) = (context(db, a).await?, context(db, b).await?) else {
                continue;
            };
            let Some(v)=p.generate("Compare the two pins. Is this the same individual event and edition? Distinct installments, dates in a recurring series and separate releases are different. Return verdict (same, different or unsure) and reasoning.",json!({"first":first,"second":second})).await else {continue};
            let verdict = txt(&v, "verdict");
            let reason = txt(&v, "reasoning").chars().take(2000).collect::<String>();
            if matches!(verdict, "same" | "different" | "unsure") && !reason.trim().is_empty() {
                count+=db.execute(r#"UPDATE "PinDuplicate" d SET verdict=$3,"verdictReasoning"=$4,"utcVerifiedDateTime"=now()
 FROM "Pin" a,"Pin" b WHERE d."pinId"=$1 AND d."otherPinId"=$2 AND d.status='suggested' AND a.id=$1 AND b.id=$2 AND a."utcDeletedDateTime" IS NULL AND b."utcDeletedDateTime" IS NULL
 AND a.xmin::text=$5 AND b.xmin::text=$6 AND ($7 OR d.verdict IS NULL)"#,&[&a,&b,&verdict,&reason,&txt(&first,"version"),&txt(&second,"version"),&opts.contains_key("all")]).await?;
            }
        } else {
            let tx = db.transaction().await?;
            let changed = feed::feed(&tx, a, b, None, wiki_key).await?;
            tx.commit().await?;
            if let Some(pin) = changed {
                count += 1;
                maintenance::refresh(db, pin, provider.as_ref(), false, false, true).await?;
            }
        }
    }
    println!("{} pairs, {count} updated", pairs.len());
    Ok(())
}
async fn suggest(db: &mut Client, selected: Option<i32>, dry: bool) -> Job<()> {
    let pins=db.query(r#"SELECT id,title,"sourceUrl","utcStartDateTime",CASE WHEN "dateConfidence" IN ('estimated','delayed') THEN 366 ELSE 1 END,xmin::text FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND ($1::int IS NULL OR id=$1) ORDER BY id"#,&[&selected]).await?;
    let mut added = 0;
    let mut removed = 0;
    for p in &pins {
        let pin: i32 = p.get(0);
        if dry {
            println!("{pin} {}", p.get::<_, &str>(1));
            continue;
        }
        let (ids, scores): (Vec<i32>, Vec<f64>) = nearest(p.get(1))
            .await
            .unwrap_or_default()
            .into_iter()
            .unzip();
        let source = source_key(p.get::<_, Option<&str>>(2).unwrap_or(""));
        let start: DateTime<Utc> = p.get(3);
        let days: i32 = p.get(4);
        let tx = db.transaction().await?;
        if tx
            .query_opt(
                r#"SELECT id FROM "Pin" WHERE id=$1 AND xmin::text=$2 FOR UPDATE"#,
                &[&pin, &p.get::<_, &str>(5)],
            )
            .await?
            .is_none()
        {
            continue;
        }
        removed+=tx.execute(r#"DELETE FROM "PinDuplicate" d USING "Pin" a,"Pin" b WHERE d.status='suggested' AND $1 IN(d."pinId",d."otherPinId") AND a.id=d."pinId" AND b.id=d."otherPinId" AND abs((a."utcStartDateTime" AT TIME ZONE 'UTC')::date-(b."utcStartDateTime" AT TIME ZONE 'UTC')::date)>$2"#,&[&pin,&days]).await?;
        added+=tx.execute(r#"WITH candidates AS (
 SELECT id,NULL::float8 AS score,'sourceUrl' AS reason FROM "Pin" WHERE $1::text<>'' AND regexp_replace(btrim("sourceUrl"),'^https?://','','i')=$1
 UNION ALL SELECT id,score,'similar' FROM unnest($2::int[],$3::float8[]) h(id,score)
 ), ranked AS (SELECT DISTINCT ON (p.id) p.id,c.score,c.reason FROM candidates c JOIN "Pin" p USING(id)
 WHERE p.id<>$4 AND p."utcDeletedDateTime" IS NULL AND abs((p."utcStartDateTime" AT TIME ZONE 'UTC')::date-($5::timestamptz AT TIME ZONE 'UTC')::date)<=$6 ORDER BY p.id,c.score DESC NULLS FIRST)
 INSERT INTO "PinDuplicate" ("pinId","otherPinId",reason,score) SELECT least($4,id),greatest($4,id),reason,score FROM ranked ON CONFLICT ("pinId","otherPinId") DO NOTHING"#,&[&source,&ids,&scores,&pin,&start,&days]).await?;
        tx.commit().await?;
    }
    println!("{} pins, {added} suggested, {removed} stale", pins.len());
    Ok(())
}
async fn context(db: &Client, id: i32) -> Job<Option<V>> {
    Ok(db.query_opt(r#"SELECT jsonb_build_object('title',title,'company',(SELECT name FROM "Company" WHERE id=p."companyId"),'description',left(description,3000),'sourceUrl',"sourceUrl",'start',"utcStartDateTime",'end',"utcEndDateTime",'allDay',"allDay",'dateConfidence',"dateConfidence",'version',p.xmin::text,
 'references',coalesce((SELECT jsonb_agg(jsonb_build_object('url',r.url,'title',r.title,'startDate',r."startDate",'endDate',r."endDate",'publishedDate',r."publishedDate",'confidence',r.confidence,'reasoning',r.reasoning) ORDER BY r.id) FROM "PinReference" r WHERE r."pinId"=p.id),'[]'))
 FROM "Pin" p WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await?.map(|r|r.get(0)))
}
const PROMPT: &str = "Check the reader's suggestion against the evidence. Return verdict (supported, partly, unsupported or unclear), verdictReasoning in the reader's language, references supported by pages actually examined with confidence 70–100, and media flags only for images you saw. Never infer specific dates from the pin. Dates must be ISO YYYY-MM-DD, end dates inclusive.";
fn schema() -> V {
    let date = json!({"type":["string","null"],"format":"date"});
    json!({"type":"object","required":["verdict","verdictReasoning","references","media"],"properties":{
    "verdict":{"enum":["supported","partly","unsupported","unclear"]},"verdictReasoning":{"type":"string"},
    "references":{"type":"array","items":{"type":"object","required":["url","title","confidence","publishedDate","startDate","endDate","reasoning"],"properties":{"url":{"type":"string"},"title":{"type":"string"},"confidence":{"type":"integer","minimum":70,"maximum":100},"publishedDate":date,"startDate":date,"endDate":date,"reasoning":{"type":"string"}}}},
    "media":{"type":"array","items":{"type":"object","required":["medium","problem","reasoning"],"properties":{"medium":{"type":"string"},"problem":{"enum":["wrong","poor"]},"reasoning":{"type":"string"}}}}
    }})
}
fn refs(v: &V, verified: Option<&HashSet<String>>) -> Vec<V> {
    array(&v["references"])
        .iter()
        .filter(|r| {
            let url = txt(r, "url");
            r["confidence"]
                .as_i64()
                .is_some_and(|n| (70..=100).contains(&n))
                && verified.is_none_or(|s| s.contains(url))
                && address(url).is_ok()
                && wiki_key(url).is_some()
        })
        .take(10)
        .cloned()
        .collect()
}
fn check(v: &V) -> Job<()> {
    if !matches!(
        txt(v, "verdict"),
        "supported" | "partly" | "unsupported" | "unclear"
    ) || txt(v, "verdictReasoning").trim().is_empty()
        || !v["references"].is_array()
        || !v["media"].is_array()
    {
        return Err("Review is missing verdict, verdictReasoning, references or media".into());
    }
    Ok(())
}
fn reviews(path: &str) -> Job<BTreeMap<i32, V>> {
    let rows: Vec<V> = serde_json::from_slice(&fs::read(path)?)?;
    let mut map = BTreeMap::new();
    for row in rows {
        let n = row["id"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or("Missing review ID")?;
        check(&row)?;
        if map.insert(n, row).is_some() {
            return Err("Duplicate review ID".into());
        }
    }
    Ok(map)
}
async fn feedback(db: &mut Client, args: &[String]) -> Job<()> {
    let opts = parse(
        args,
        &["dry-run", "retry-failed"],
        &["id", "limit", "export", "apply"],
    )?;
    if opts.contains_key("export") && opts.contains_key("apply") {
        return Err("Use either --export or --apply".into());
    }
    let selected = id(&opts)?;
    let limit = i64::try_from(number(&opts, "limit", i32::MAX as usize)?)?;
    let export = opts.get("export");
    let dry = opts.contains_key("dry-run");
    let manual = opts.get("apply").map(|path| reviews(path)).transpose()?;
    let ids = manual
        .as_ref()
        .map(|m| m.keys().copied().collect::<Vec<_>>());
    let rows=db.query(r#"SELECT f.id,f."pinId",f.feedback,f."sourceUrl",coalesce(f."userId",p."userId"),f.xmin::text
 FROM "AiFeedback" f JOIN "Pin" p ON p.id=f."pinId" WHERE f.status='open' AND p."utcDeletedDateTime" IS NULL
 AND ($1::int IS NULL OR f.id=$1) AND ($2 OR f."reviewAttempts"<3) AND ($3::int[] IS NULL OR f.id=ANY($3)) ORDER BY f.id LIMIT $4"#,&[&selected,&(opts.contains_key("retry-failed")||manual.is_some()||selected.is_some()),&ids,&limit]).await?;
    let mut prompts = vec![];
    let provider = Provider::new();
    let mut resolved = 0;
    for r in &rows {
        let (n, pin) = (r.get::<_, i32>(0), r.get::<_, i32>(1));
        if dry {
            println!("Review {n}, pin {pin}");
            continue;
        }
        let Some(ctx) = context(db, pin).await? else {
            continue;
        };
        let source = r.get::<_, Option<&str>>(3);
        let shown:Vec<V>=db.query(r#"SELECT jsonb_build_object('mediumId',m.id,'kind',CASE WHEN m.type='1' THEN 'picture' ELSE 'video' END,'url',m."originalUrl",'weight',coalesce(pm.weight,1))
 FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=$1 AND m.type IN('1','3') AND pm."utcDeletedDateTime" IS NULL ORDER BY coalesce(pm.weight,1) DESC,pm.id LIMIT 8"#,&[&pin]).await?.into_iter().enumerate().map(|(i,r)|{let mut m:V=r.get(0);m["label"]=format!("M{}",i+1).into();m}).collect();
        let input =
            json!({"pin":ctx,"feedback":r.get::<_,&str>(2),"sourceUrl":source,"media":shown});
        if export.is_some() {
            prompts.push(json!({"id":n,"pinId":pin,"system":PROMPT,"schema":schema(),"input":input.to_string()}));
            continue;
        }
        let (v, model, verified) = if let Some(records) = &manual {
            (records[&n].clone(), "manual", None)
        } else {
            let Some(p) = provider.as_ref() else { continue };
            let Some((reply, seen)) = research::run(p, input, &shown).await else {
                continue;
            };
            if check(&reply).is_err() {
                db.execute(r#"UPDATE "AiFeedback" SET "reviewAttempts"="reviewAttempts"+1 WHERE id=$1 AND status='open' AND xmin::text=$2 AND "reviewAttempts"<32767"#,&[&n,&r.get::<_,&str>(5)]).await?;
                continue;
            }
            (reply, p.model.as_str(), Some(seen))
        };
        let fresh = refs(&v, verified.as_ref());
        let need = shown
            .iter()
            .filter(|m| {
                m["kind"] == "picture"
                    && array(&v["media"]).iter().any(|f| {
                        matches!(txt(f, "problem"), "poor" | "wrong")
                            && research::label(f) == m["label"]
                    })
            })
            .count();
        let available =
            replacements::prepare(db, pin, &ctx, &fresh, &v, need, provider.as_ref()).await?;
        let reason = txt(&v, "verdictReasoning")
            .chars()
            .take(4000)
            .collect::<String>();
        let tx = db.transaction().await?;
        if tx.query_opt(r#"SELECT f.id FROM "AiFeedback" f JOIN "Pin" p ON p.id=f."pinId" WHERE f.id=$1 AND f.xmin::text=$2 AND p.xmin::text=$3 AND f.status='open' AND p."utcDeletedDateTime" IS NULL FOR UPDATE OF f,p"#,&[&n,&r.get::<_,&str>(5),&txt(&ctx,"version")]).await?.is_none(){continue}

        let mut added = if let Some(user) = r.get::<_, Option<i32>>(4) {
            feed::add(&tx, pin, user, None, &fresh, wiki_key).await?
        } else {
            vec![]
        };
        for a in &mut added {
            *a = json!({"url":a["url"],"title":a["title"],"confidence":a["confidence"]});
        }
        let media = demote(&tx, pin, &shown, &v, &available).await?;
        let status = if added.is_empty() && media.is_none() {
            "dismissed"
        } else {
            "applied"
        };
        tx.execute(r#"UPDATE "AiFeedback" SET status=$2,"aiVerdict"=$3,"aiReasoning"=$4,"aiReferences"=$5,"aiModel"=$6,"aiMedia"=$7,"utcResolvedDateTime"=now() WHERE id=$1"#,&[&n,&status,&txt(&v,"verdict"),&reason,&json!(added),&model,&media]).await?;
        tx.commit().await?;
        resolved += 1;
        if !added.is_empty() {
            maintenance::refresh(db, pin, provider.as_ref(), false, false, true).await?;
        }
    }
    if let Some(path) = export.filter(|_| !dry) {
        let mut options = fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        serde_json::to_writer_pretty(options.open(path)?, &prompts)?;
    }
    println!(
        "{} open, {resolved} resolved, {} exported",
        rows.len(),
        prompts.len()
    );
    Ok(())
}
async fn demote(
    tx: &Transaction<'_>,
    pin: i32,
    shown: &[V],
    v: &V,
    available: &[replacements::Candidate],
) -> Job<Option<V>> {
    let mut seen = HashSet::new();
    let mut changes = vec![];
    for f in array(&v["media"]) {
        let Some(m) = shown.iter().find(|m| m["label"] == research::label(f)) else {
            continue;
        };
        let id = m["mediumId"].as_i64().unwrap() as i32;
        let old = m["weight"].as_f64().unwrap_or(1.) as f32;
        let weight = match txt(f, "problem") {
            "poor" => (old * 50.).round() / 100.,
            "wrong" => 0.,
            _ => continue,
        };
        if !seen.insert(id) {
            continue;
        }
        if tx.execute(r#"UPDATE "PinMedium" SET weight=$3 WHERE "pinId"=$1 AND "mediumId"=$2 AND coalesce(weight,1)=$4::real AND "utcDeletedDateTime" IS NULL"#,&[&pin,&id,&weight,&old]).await?==1{
 changes.push(json!({"mediumId":id,"originalUrl":m["url"],"weight":weight,"problem":f["problem"],"reasoning":txt(f,"reasoning").chars().take(2000).collect::<String>(),"dropped":false}));
 }
    }
    if changes.is_empty() {
        return Ok(None);
    }
    let mut pictures = changes
        .iter()
        .filter(|c| {
            shown
                .iter()
                .any(|m| m["mediumId"] == c["mediumId"] && m["kind"] == "picture")
        })
        .collect::<Vec<_>>();
    pictures.sort_by(|a, b| {
        a["weight"]
            .as_f64()
            .unwrap_or(1.)
            .total_cmp(&b["weight"].as_f64().unwrap_or(1.))
    });
    let added = replacements::attach(tx, pin, available, pictures.len()).await?;
    let replaced = pictures
        .into_iter()
        .take(added.len())
        .filter_map(|m| m["mediumId"].as_i64())
        .collect::<HashSet<_>>();
    for c in &mut changes {
        let id = c["mediumId"].as_i64().unwrap() as i32;
        c["dropped"]=(tx.execute(r#"UPDATE "PinMedium" pm SET "utcDeletedDateTime"=now() FROM "Medium" m WHERE pm."pinId"=$1 AND pm."mediumId"=$2 AND pm."utcDeletedDateTime" IS NULL AND ($3 OR pm.weight<=0.25) AND m.id=pm."mediumId" AND (m.type<>'1' OR EXISTS(SELECT 1 FROM "PinMedium" x JOIN "Medium" y ON y.id=x."mediumId" WHERE x."pinId"=$1 AND x."mediumId"<>$2 AND y.type='1' AND coalesce(x.weight,1)>0.25 AND x."utcDeletedDateTime" IS NULL))"#,&[&pin,&id,&replaced.contains(&(id as i64))]).await?==1).into();
    }
    tx.execute(
        r#"UPDATE "Pin" SET "utcUpdatedDateTime"=now() WHERE id=$1"#,
        &[&pin],
    )
    .await?;
    Ok(Some(json!({"demoted":changes,"added":added})))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_only_keeps_examined_credible_sources() {
        let v = json!({"references":[{"url":"https://example.com/a","confidence":74},{"url":"https://example.com/b","confidence":80},{"url":"https://example.com/c","confidence":69},{"url":"javascript:x","confidence":90}]});
        assert_eq!(
            refs(&v, Some(&HashSet::from(["https://example.com/a".into()]))).len(),
            1
        );
        assert_eq!(refs(&v, None).len(), 2);
        assert!(check(&v).is_err());
    }
    #[test]
    fn bad_ids_cannot_schedule_all() {
        for s in ["0", "-1", "", "2147483648", "NaN"] {
            assert!(id(&BTreeMap::from([("id".into(), s.into())])).is_err())
        }
    }
}
