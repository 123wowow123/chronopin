use super::*;

pub async fn cache(db: &mut Client, flags: Flags) -> Result<()> {
    let tx = db.transaction().await?;
    if flags.contains_key("rebuild") {
        if flags.contains_key("fix") {
            return Err("Choose --fix or --rebuild".into());
        }
        tx.batch_execute(r#"SELECT "pinTagCacheRebuild"(); SELECT "pinBaseCacheRebuild"()"#)
            .await?;
    }
    let mut failed = false;
    for (name, key, view) in [
        ("Tag", "pinId", "PinTagBaseView"),
        ("Base", "id", "PinBaseView"),
    ] {
        let cache = format!("Pin{name}Cache");
        let digest = |source: &str| {
            format!(
                r#"SELECT "{key}" AS id, array_agg(md5(row_to_json(r)::text) ORDER BY md5(row_to_json(r)::text)) AS rows FROM "{source}" AS r GROUP BY "{key}""#
            )
        };
        let sql = format!(
            "SELECT coalesce(v.id,c.id) FROM ({}) v FULL JOIN ({}) c USING(id) WHERE v.rows IS DISTINCT FROM c.rows ORDER BY 1",
            digest(view),
            digest(&cache)
        );
        let ids: Vec<i32> = tx
            .query(&sql, &[])
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect();
        if !ids.is_empty() {
            eprintln!(
                "{cache} differs on {} pins, first IDs {:?}",
                ids.len(),
                &ids[..ids.len().min(50)]
            );
            if flags.contains_key("fix") {
                tx.query(
                    &format!(r#"SELECT "pin{name}CacheRefresh"($1::integer[])"#),
                    &[&ids],
                )
                .await?;
                if !tx.query(&sql, &[]).await?.is_empty() {
                    return Err(format!("Failed to refresh {cache}").into());
                }
            } else {
                failed = true;
                continue;
            }
        }
        println!("{cache} matches {view}");
    }
    tx.commit().await?;
    if failed {
        return Err("Detected inconsistent pin caches".into());
    }
    Ok(())
}

pub async fn export(db: &Client, id: i32) -> Result<()> {
    let row=db.query_opt(r#"SELECT json_build_object('id',j.id,'jobId',j."jobId",'status',j.status,'actions',j.actions,
      'sentiments',CASE WHEN j.actions @> '[{"tool":"record_sentiment"}]'::jsonb THEN
        (SELECT coalesce(json_agg(s ORDER BY s."pinId"),'[]') FROM (
           SELECT "pinId",sentiment,"textHash",product,"productHash",to_char("utcScoredDateTime",'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS "utcScoredDateTime"
           FROM "PinSentiment" WHERE "utcScoredDateTime" BETWEEN j."utcStartedDateTime" AND coalesce(j."utcFinishedDateTime",now())
         ) s) ELSE '[]'::json END)
      FROM "JobRun" j WHERE j.id=$1"#,&[&id]).await?.ok_or("No such run")?;
    println!("{}", row.get::<_, Value>(0));
    Ok(())
}

pub async fn locations(db: &mut Client) -> Result<()> {
    let tx = db.transaction().await?;
    // Exercise the installed trigger function without dropping the actual
    // Pin trigger or locking the user's live table.
    tx.batch_execute(r#"CREATE TEMP TABLE "EstimatedLocationCheck" (
        id integer PRIMARY KEY, address text, "longFormSummary" text, location geography(Point, 4326)) ON COMMIT DROP;
        CREATE TRIGGER "estimatedLocationCheck" BEFORE INSERT OR UPDATE OF address,location,"longFormSummary"
        ON "EstimatedLocationCheck" FOR EACH ROW EXECUTE FUNCTION "pinEstimatedLocation"()"#).await?;
    let place = "Tempe, Arizona";
    let exact = "123 Warner Road, Tempe, Arizona";
    let cases = [
        (Some("Tempe, Arizona (approximate campus point)"), "", true),
        (Some("Estimated: Tempe, Arizona"), "", false),
        (Some("Estimated location: Tempe, Arizona"), "", false),
        (
            Some(place),
            "<p>Map position is <b>approximate</b>, based on area geocoding.</p>",
            true,
        ),
        (
            Some(place),
            "Map location: Location is approximate locality; coordinates are not a surveyed entrance.",
            true,
        ),
        (
            Some(place),
            "An approximate location is shown for the new factory.",
            true,
        ),
        (
            Some(exact),
            "An estimated $500 million budget and approximately 600 jobs. Opening estimated for 2028.",
            false,
        ),
        (Some(exact), "Verified factory entrance.", false),
        (Some("Tempe, Arizona (approximate)"), "", false),
        (None, "Map position is approximate.", false),
    ];
    for (i, (address, summary, prefix)) in cases.iter().enumerate() {
        let id = i as i32;
        let point = (i != 8).then_some("SRID=4326;POINT(-111.9594285 33.3356129)");
        let row=tx.query_one(r#"INSERT INTO "EstimatedLocationCheck" (id,address,"longFormSummary",location)
           VALUES ($1,$2,$3,$4::text::geography) RETURNING address,"longFormSummary",ST_AsEWKT(location)"#,&[&id,address,summary,&point]).await?;
        let expected = address.map(|s| {
            if *prefix {
                format!("Estimated: {s}")
            } else {
                s.to_owned()
            }
        });
        let again=tx.query_one(r#"UPDATE "EstimatedLocationCheck" SET address=address WHERE id=$1 RETURNING address"#,&[&id]).await?;
        if row.get::<_, Option<String>>(0) != expected
            || row.get::<_, &str>(1) != *summary
            || row.get::<_, Option<&str>>(2) != point
            || again.get::<_, Option<String>>(0) != expected
        {
            return Err(format!("Location trigger failed case {id}").into());
        }
    }
    for (sql, expected) in [
        (
            r#"UPDATE "EstimatedLocationCheck" SET "longFormSummary"='Map position is approximate.' WHERE id=7 RETURNING address"#,
            "Estimated: 123 Warner Road, Tempe, Arizona",
        ),
        (
            r#"UPDATE "EstimatedLocationCheck" SET location='SRID=4326;POINT(-111.96 33.34)'::geography WHERE id=8 RETURNING address"#,
            "Estimated: Tempe, Arizona (approximate)",
        ),
    ] {
        if tx.query_one(sql, &[]).await?.get::<_, &str>(0) != expected {
            return Err("Location partial update failed".into());
        }
    }
    tx.rollback().await?;
    println!("10 location cases, repeat edits and partial edits passed. Rolled back.");
    Ok(())
}
