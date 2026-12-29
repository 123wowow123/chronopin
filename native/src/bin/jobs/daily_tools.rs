#[path = "daily/events.rs"]
mod events;
#[path = "daily/health.rs"]
mod health;
#[path = "daily/operations.rs"]
mod operations;
#[path = "daily_predictions.rs"]
mod predictions;
#[path = "daily/queue.rs"]
mod queue;
use super::*;
#[path = "daily/catalog.rs"]
mod catalog;
#[path = "daily_media.rs"]
mod media_tasks;
use tokio_postgres::types::ToSql;
#[path = "daily_sky.rs"]
mod horoscope;
#[path = "daily_regions.rs"]
mod regions;
#[path = "signals.rs"]
mod sql;

pub(super) fn tools(full: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |name: &str, description: &str, fields: &str| {
        let mut props = json!({});
        let mut required = Vec::new();
        for field in fields.split_whitespace() {
            let key = field.trim_end_matches('!');
            if key != field {
                required.push(key);
            }
            let kind = match key {
                "radiusKm" | "minViewers" | "viewDays" | "pinId" | "days" | "limit" | "offset"
                | "windowDays" | "skipDays" | "below" => "integer",
                "failed" => "boolean",
                _ => "string",
            };
            props[key] = match key {
                "names" => json!({"type":"array","items":{"type":"string"},"maxItems":150}),
                "exclude" => json!({"type":"array","items":{"type":"integer"}}),
                _ => json!({"type":kind}),
            };
        }
        out.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}));
    };
    add(
        "pending_sentiment",
        "Unscored company pins, comments and dated review excerpts with rubrics and existing products.",
        "limit",
    );
    add(
        "company_coverage",
        "Company matches, coverage counts, last post and frequent tags.",
        "names!",
    );
    add(
        "active_user_places",
        "Coverage near active users' saved places.",
        "days radiusKm",
    );
    add(
        "traffic_places",
        "Read aggregated coverage for known viewer cities. Requires at least three viewers.",
        "days radiusKm minViewers",
    );
    add(
        "thin_pins",
        "Find short or under-sourced pins. Curators and viewed pins rank first.",
        "limit skipDays viewDays exclude",
    );
    add(
        "horoscopes_needed",
        "Group missing readings for today and tomorrow in UTC by aspects or sign, without user identifiers.",
        "",
    );
    add(
        "save_horoscope",
        "Save one local reading. Use the transits key or the fallback sign returned for that day.",
        "day! text! transits sign",
    );
    add(
        "trader_positions_status",
        "Local positions, most recent moves and archives for followed traders.",
        "",
    );
    add("pin_ads", "List local ads for a pin.", "pinId!");
    add("holiday_ads", "List local ads for a holiday.", "holiday!");
    add(
        "remove_pin_ad",
        "Remove a single reviewed local pin listing.",
        "pinId! asin!",
    );
    add(
        "remove_holiday_ad",
        "Remove a single reviewed local holiday listing.",
        "holiday! asin!",
    );
    add(
        "industry_forecast_status",
        "Stored forecast panels and latest reference dates.",
        "",
    );
    add(
        "refresh_btos",
        "Read Census BTOS national AI survey estimates and update local history.",
        "",
    );
    add(
        "refresh_ramp_tokens",
        "Read Ramp and refresh the three local token panels.",
        "",
    );
    add(
        "refresh_ornn_gpu_prices",
        "Merge Ornn daily prices into local GPU rental history.",
        "",
    );
    add(
        "category_coverage",
        "How many live, future, next-quarter and next-year pins each category has.",
        "",
    );
    add(
        "trending_categories",
        "Category opens compared with the preceding window.",
        "days",
    );
    add("most_viewed_pins", "Most opened live pins.", "days limit");
    add(
        "recent_comments",
        "Recent reader comments on live pins.",
        "days limit",
    );
    add(
        "pins_this_week",
        "Live pins on this week's calendar.",
        "limit",
    );
    add(
        "pins_changed_since_last_run",
        "New or revised pins since this job last completed.",
        "limit",
    );
    add(
        "soft_dated_soon",
        "Upcoming pins with estimated or uncertain dates.",
        "days limit",
    );
    add(
        "low_confidence_pins",
        "Low-scoring pins not already queued for revision.",
        "below skipDays limit",
    );
    add(
        "tagged_pins",
        "Count and recent pins matching the tag.",
        "tag! limit",
    );
    add(
        "find_pins",
        "Match all whole title words or an exact source URL, optionally near a date.",
        "text sourceUrl around windowDays",
    );
    add(
        "get_pin",
        "Read a live pin with references, tags, media and author.",
        "pinId!",
    );
    add(
        "read_okf",
        "Open a Markdown page inside docs/okf, optionally by section match.",
        "path! search offset",
    );
    add(
        "revisit_queue",
        "Oldest open revisit marks on live pins.",
        "limit",
    );
    add(
        "mark_revisit",
        "Mark one pin to check again with a concrete reason.",
        "pinId! reason!",
    );
    add(
        "resolve_revisit",
        "Resolve the open mark after checking a pin.",
        "pinId! resolution!",
    );
    add(
        "record_learning",
        "Store a lesson for future job prompts.",
        "topic! text!",
    );
    add(
        "person_campaigns_update",
        "Refresh local FEC finance totals and rivals for this and the previous election cycle once per quarter, three days after the reporting deadline. No remote publication.",
        "",
    );
    add(
        "person_trades_update",
        "Import new local Senate trades from the operator-configured CHRONOPIN_SENATE_FILE export only. No notifications, House, executive or production updates.",
        "",
    );
    if full {
        add("begin_job", "Open one remaining job.", "jobId!");
        add(
            "finish_job",
            "Close the current job with a report.",
            "report! failed",
        );
    }
    out.push(json!({"name":"record_sentiment","description":"Save tones from -1 to 1. Supply pins with id, sentiment, textHash and optional product, comments with id, sentiment and exact text, reviews with table, pinId, url and sentiment.","inputSchema":{"type":"object","properties":{"pins":{"type":"array","items":{"type":"object"}},"comments":{"type":"array","items":{"type":"object"}},"reviews":{"type":"array","items":{"type":"object"}}},"additionalProperties":false}}));
    out.push(json!({"name":"save_trader_positions","description":"Record up to 30 verified local positions. Include traderSlug, ticker, instrument, action, tradeDate, summary in your own words, sourceUrl and sourceTitle. No notifications or production writes.","inputSchema":{"type":"object","required":["positions"],"additionalProperties":false,"properties":{"positions":{"type":"array","maxItems":30,"items":{"type":"object"}}}}}));
    out.push(json!({"name":"save_industry_forecast","description":"Save one local forecast. Supply all prior editions and a verbatim source quotation for projections. Points are {x,value}.","inputSchema":{
     "type":"object","required":["slug","industry","title","tags","sources"],"additionalProperties":false,
     "properties":{"slug":{"type":"string"},"industry":{"type":"string"},"title":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}},"prefix":{"type":"string"},"suffix":{"type":"string"},"projection":{"type":["object","null"]},"earlier":{"type":"array","items":{"type":"object"}},"sources":{"type":"array","items":{"type":"object"}},"note":{"type":"string"}}
    }}));
    let more: Vec<Value> =
        serde_json::from_str(include_str!("daily_extra.json")).expect("bundled tool schemas");
    out.extend(more);
    out
}
pub(super) fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}
fn pin_id(input: &Value) -> Result<i32> {
    input["pinId"]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| "Invalid pinId".into())
}
fn page(root: &Path, v: &Value) -> Result<Value> {
    let path = string(v, "path")?;
    let folder = root.join("docs/okf").canonicalize()?;
    let file = folder
        .join(path.trim_start_matches("docs/okf/"))
        .canonicalize()?;
    if !file.starts_with(&folder) || !file.extension().is_some_and(|s| s == "md") {
        return Err("Only Markdown files under docs/okf are available".into());
    }
    let text = fs::read_to_string(file)?;
    if let Some(search) = v["search"].as_str() {
        let mut sections = vec![String::new()];
        for line in text.lines() {
            if ["# ", "## ", "### "].iter().any(|p| line.starts_with(p)) {
                sections.push(String::new());
            }
            let section = sections.last_mut().unwrap();
            section.push_str(line);
            section.push('\n');
        }
        let q = search.to_lowercase();
        sections.retain(|s| s.to_lowercase().contains(&q));
        return Ok(
            json!({"path":path,"matchingSections":sections.len(),"text":cut(&sections.join("\n"),30000)}),
        );
    }
    let offset = v["offset"].as_u64().unwrap_or(0).min(10_000_000) as usize;
    Ok(
        json!({"path":path,"offset":offset,"length":text.chars().count(),"text":text.chars().skip(offset).take(30000).collect::<String>()}),
    )
}
async fn rows(db: &Client, sql: &str, params: &[&(dyn ToSql + Sync)]) -> Result<Value> {
    let sql = format!("SELECT row_to_json(r) FROM ({sql}) r");
    Ok(Value::Array(
        db.query(&sql, params)
            .await?
            .iter()
            .map(|r| r.get(0))
            .collect(),
    ))
}

pub(super) async fn call(
    db: &mut Client,
    root: &Path,
    id: i32,
    tool: &str,
    v: &Value,
) -> Result<Value> {
    let run=db.query_opt(r#"SELECT coalesce((SELECT max("utcFinishedDateTime") FROM "JobRun" j WHERE j."jobId"=r."jobId" AND j.status='ok'),now()-interval '24 hours') FROM "JobRun" r WHERE r.id=$1 AND r.status='running'"#,&[&id]).await?.ok_or("No open job run")?;
    let since: chrono::DateTime<chrono::Utc> = run.get(0);
    let num = |key: &str, default: i64, max: i64| v[key].as_i64().unwrap_or(default).clamp(1, max);
    let limit = |n| num("limit", n, 200);
    let days = |n| num("days", n, 3650) as i32;
    match tool{
        "check_image"|"read_page"|"pin_health_scan"|"check_pin_health"=>health::call(db,tool,v).await,
        "restaurant_regions"|"product_candidates"|"model_scores"|"review_research_gaps"|"forecast_candidates"|"market_impact_candidates"|"duplicate_pairs"|"predicted_pins"|"predicted_date_checks"=>queue::call(db,tool,v,since).await,
        "prediction_accuracy"|"prediction_markets"=>predictions::call(db,root,id,tool,v).await,
        "storm_tracks"=>events::storms(db,id,v).await,
        "pending_event_info"|"record_event_info"=>events::call(db,id,tool,v).await,
        "google_trends"|"oil_commodity_markets"=>crate::research::daily(db,tool,v).await,
        "create_pin"|"update_pin"|"decide_duplicate"|"ticker_alerts_update"|"stock_outlook_evidence"|"save_stock_outlook"|"save_stock_week_forecast"|"scrape_url"=>operations::call(db,id,tool,v).await,
        "steam_players_sync"|"product_lifecycle_sync"|"outcome_photo_status"|"save_outcome_photos"=>media_tasks::call(db,root,id,tool,v).await,
        "pin_ads_check"|"add_pin_ad"|"holiday_ads_check"|"add_holiday_ad"|"pending_ad_translations"|"save_ad_translations"=>crate::ads::tool(db,tool,v,Some(id)).await,
        "model_rubric_gaps"|"factory_profile_gaps"|"product_sales_status"|"product_competitor_gaps"=>catalog::gaps(db,tool,v).await,
        "save_pin_sales"|"save_product_competitors"|"save_product_blurb"|"save_researched_reviews"|"save_model_rubric"|"save_model_tables"|"save_model_training"|"save_factory_profile"|"save_market_impact"|"save_pin_forecast"=>catalog::save(db,id,tool,v).await,
        "person_campaigns_update"|"person_trades_update"=>crate::filings::daily(db,id,tool).await,
        "company_coverage"|"thin_pins"|"active_user_places"|"traffic_places"=>regions::run(db,tool,v).await,
        "horoscopes_needed"=>horoscope::needed(db).await,
        "save_horoscope"=>horoscope::save(db,id,v).await,
        "pending_sentiment"=>crate::sentiment::pending(db,limit(50),None,false).await,
        "record_sentiment"=>crate::sentiment::record(db,v,Some(id),false,false).await,
        "read_okf"=>page(root,v),
        "save_industry_forecast"=>{
         let tx=db.transaction().await?;
         crate::industry::save(&tx,v,None,false).await?;
         tx.commit().await?;
         Ok(json!({"slug":v["slug"],"production":false}))
        }
        "trader_positions_status"=>crate::traders::status(db).await,
        "save_trader_positions"=>{
        let positions=v["positions"].as_array().filter(|a|a.len()<=30).ok_or("Expected up to 30 positions")?;
        crate::traders::save(db,positions,Some(id),false,false).await
        }
        "pin_ads"|"holiday_ads"|"remove_pin_ad"|"remove_holiday_ad"=>crate::ads::tool(db,tool,v,Some(id)).await,
        "industry_forecast_status"=>rows(db,r#"SELECT slug,title,tags,"checkedAt"::date AS "checkedAt",jsonb_path_query_array(live,'$[*].fredId') AS live,
 snapshot#>>'{0,points,-1,x}' AS "snapshotThrough",projection,jsonb_path_query_array(earlier,'$[*].label') AS earlier,
 (SELECT jsonb_agg(jsonb_build_object('url',s->'url','date',s->'date')) FROM jsonb_array_elements(sources) s) AS sources FROM "IndustryForecast" ORDER BY slug"#,&[]).await,
        "refresh_btos"=>crate::industry::btos(db,None,false).await,
        "refresh_ramp_tokens"|"refresh_ornn_gpu_prices"=>crate::industry::refresh(db,tool=="refresh_ornn_gpu_prices",None,false).await,
        "category_coverage"=>{
            let mut cats=rows(db,sql::CATEGORY_COVERAGE0,&[]).await?;
            let cats=cats.as_array_mut().unwrap();
            for name in sql::CATEGORIES{
                if !cats.iter().any(|r|r["name"].as_str().is_some_and(|n|n.eq_ignore_ascii_case(name))){
                    cats.push(json!({"name":name,"total":0,"future":0,"next90":0,"next365":0}));
                }
            }
            cats.sort_by_key(|r|(r["next365"].as_i64(),r["future"].as_i64(),r["total"].as_i64()));
            let totals=rows(db,sql::CATEGORY_COVERAGE1,&[]).await?;
            Ok(json!({"categories":cats,"livePins":totals[0]["live"],"futurePins":totals[0]["ahead"]}))
        }
        "trending_categories"=>rows(db,sql::TRENDING_CATEGORIES0,&[&days(7)]).await,
        "most_viewed_pins"=>rows(db,sql::MOST_VIEWED_PINS0,&[&days(7),&limit(30)]).await,
        "recent_comments"=>rows(db,sql::RECENT_COMMENTS0,&[&days(14),&limit(200)]).await,
        "pins_this_week"=>rows(db,sql::PINS_THIS_WEEK0,&[&limit(60)]).await,
        "soft_dated_soon"=>rows(db,sql::SOFT_DATED_SOON0,&[&days(30),&limit(30)]).await,
        "pins_changed_since_last_run"=>rows(db,sql::PINS_CHANGED_SINCE0,&[&since,&limit(50)]).await,
        "tagged_pins"=>{
            let tag=string(v,"tag")?;
            let counts=rows(db,sql::TAGGED_PINS0,&[&tag]).await?;
            let pins=rows(db,sql::TAGGED_PINS1,&[&tag,&limit(40).min(100)]).await?;
            Ok(json!({"tag":tag,"total":counts[0]["total"],"future":counts[0]["future"],"pins":pins}))
        }
        "revisit_queue"=>rows(db,r#"SELECT r."pinId",p.title,r.reason,r."utcCreatedDateTime" AS marked,p."sourceUrl",p."utcStartDateTime",p."dateConfidence",u."userName" AS author
            FROM "PinRevisit" r JOIN "Pin" p ON p.id=r."pinId" LEFT JOIN "User" u ON u.id=p."userId"
            WHERE r."utcResolvedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL ORDER BY r."utcCreatedDateTime" LIMIT $1"#,&[&limit(50)]).await,
        "low_confidence_pins"=>rows(db,r#"SELECT p.id,p.title,p."utcStartDateTime",p."dateConfidence",p."sourceUrl",pc.score AS confidence,u."userName" AS author
            FROM "Pin" p JOIN "PinConfidence" pc ON pc."pinId"=p.id LEFT JOIN "User" u ON u.id=p."userId"
            WHERE p."utcDeletedDateTime" IS NULL AND pc.score<$1::int AND coalesce(p."utcUpdatedDateTime",p."utcCreatedDateTime")<now()-make_interval(days=>$2)
            AND NOT EXISTS(SELECT FROM "PinRevisit" r WHERE r."pinId"=p.id AND r."utcResolvedDateTime" IS NULL)
            ORDER BY pc.score,p."utcUpdatedDateTime",p.id LIMIT $3"#,&[&(num("below",70,100) as i32),&(v["skipDays"].as_i64().unwrap_or(25).clamp(0,3650) as i32),&limit(30)]).await,
        "get_pin"=>Ok(db.query_opt(r#"SELECT to_jsonb(p) - 'location' || jsonb_build_object(
            'latitude',ST_Y(p.location::geometry),'longitude',ST_X(p.location::geometry),
            'author',u."userName",'references',ARRAY(SELECT to_jsonb(r) FROM "PinReference" r WHERE r."pinId"=p.id),
            'media',ARRAY(SELECT to_jsonb(m) FROM "Medium" m JOIN "PinMedium" pm ON pm."mediumId"=m.id WHERE pm."pinId"=p.id AND pm."utcDeletedDateTime" IS NULL),
            'tags',ARRAY(SELECT name FROM "PinTag" WHERE "pinId"=p.id AND kind<>'category'),
            'categories',ARRAY(SELECT name FROM "PinTag" WHERE "pinId"=p.id AND kind='category'))
            FROM "Pin" p LEFT JOIN "User" u ON u.id=p."userId" WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#,&[&pin_id(v)?]).await?.map(|r|r.get(0)).unwrap_or_default()),
        "find_pins"=>{
            let words=v["text"].as_str().unwrap_or("").split(|c:char|!c.is_alphanumeric()).filter(|s|!s.is_empty()).map(|s|format!(r"\m{s}\M")).collect::<Vec<_>>();
            let url=v["sourceUrl"].as_str();
            let at=v["around"].as_str();
            rows(db,r#"SELECT p.id,p.title,p."utcStartDateTime",p."sourceUrl",p."parentId",u."userName" AS author,
                ARRAY(SELECT name FROM "PinTag" WHERE "pinId"=p.id AND kind='category') AS categories
                FROM "Pin" p LEFT JOIN "User" u ON u.id=p."userId" WHERE p."utcDeletedDateTime" IS NULL
                AND (p."sourceUrl"=$1 OR (SELECT bool_and(p.title ~* w) FROM unnest($2::text[]) w))
                AND ($3::text IS NULL OR abs(extract(epoch FROM p."utcStartDateTime"-$3::text::timestamptz))<=86400*$4::integer)
                ORDER BY p."utcStartDateTime" DESC LIMIT 15"#,&[&url,&words,&at,&(num("windowDays",30,3650) as i32)]).await
        }
        "record_learning"=>{
            let learning=json!([{"at":stamp(),"topic":cut(string(v,"topic")?,120),"text":cut(string(v,"text")?,2000)}]);
            let n=db.execute(r#"UPDATE "JobRun" SET learnings=learnings||$2::jsonb WHERE id=$1 AND status='running'"#,&[&id,&learning]).await?;
            Ok(json!({"recorded":n==1}))
        }
        "mark_revisit"|"resolve_revisit"=>{
            let pin=pin_id(v)?;
            let mark=tool=="mark_revisit";
            let detail=if mark{cut(string(v,"reason")?,1000)}else{cut(string(v,"resolution")?,2000)};
            let tx=db.transaction().await?;
            let result=if mark{
                let key:i32=tx.query_one(r#"INSERT INTO "PinRevisit" ("pinId",reason,"jobRunId") VALUES($1,$2,$3)
                   ON CONFLICT ("pinId") WHERE "utcResolvedDateTime" IS NULL DO UPDATE SET reason=left("PinRevisit".reason||E'\n'||excluded.reason,1000) RETURNING id"#,&[&pin,&detail,&id]).await?.get(0);
                json!({"marked":key})
            }else{
                let n=tx.execute(r#"UPDATE "PinRevisit" SET resolution=$2,"utcResolvedDateTime"=now(),"jobRunId"=$3 WHERE "pinId"=$1 AND "utcResolvedDateTime" IS NULL"#,&[&pin,&detail,&id]).await?;
                if n==0{return Ok(json!({"resolved":false}));}
                json!({"resolved":true})
            };
            let action=json!([{"tool":tool,"at":stamp(),"pinId":pin,"detail":detail}]);
            if tx.execute(r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,&[&id,&action]).await?!=1{return Err("Job already closed".into());}
            tx.commit().await?;
            Ok(result)
        }
        _=>Err(format!("Unknown tool {tool}").into())
    }
}

fn bounded(v: &Value, k: &str, default: i64, min: i64, max: i64) -> i64 {
    v[k].as_i64().unwrap_or(default).clamp(min, max)
}
fn ids(v: &Value, k: &str) -> Result<Vec<i32>> {
    if v[k].is_null() {
        return Ok(vec![]);
    }
    v[k].as_array()
        .filter(|a| a.len() <= 10000)
        .ok_or("Expected ID list")?
        .iter()
        .map(|item| {
            item.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|&n| n > 0)
                .ok_or_else(|| "Invalid ID".into())
        })
        .collect()
}
async fn budget(tx: &tokio_postgres::Transaction<'_>, run: i32, tool: &str) -> Result<()> {
    let row=tx.query_one(r#"SELECT "jobId",actions,(SELECT value FROM "AppSetting" WHERE key='dailyJobs') FROM "JobRun" WHERE id=$1 AND status='running' FOR UPDATE"#,&[&run]).await?;
    let job = row.get::<_, &str>(0);
    let actions: Value = row.get(1);
    if !matches!(
        tool,
        "create_pin" | "update_pin" | "save_product_blurb" | "save_researched_reviews"
    ) {
        return Ok(());
    }
    let config = configured(
        row.get::<_, Option<Value>>(2).unwrap_or_default(),
        Some(job),
    )?;
    let new = tool == "create_pin";
    let cap = &config[0][if new { "maxNewPins" } else { "maxUpdates" }];
    let used = actions
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| {
            if new {
                v["tool"] == "create_pin"
            } else {
                matches!(
                    v["tool"].as_str(),
                    Some("update_pin" | "save_researched_reviews" | "save_product_blurb")
                )
            }
        })
        .count();
    if cap.as_u64().is_some_and(|c| used as u64 >= c) || (new && !cap.is_u64()) {
        return Err("Daily job write limit reached".into());
    }
    Ok(())
}
async fn log(
    tx: &tokio_postgres::Transaction<'_>,
    run: i32,
    tool: &str,
    pin: Option<i32>,
    detail: &str,
) -> Result<()> {
    let value = json!([{"tool":tool,"at":stamp(),"pinId":pin,"detail":cut(detail,1600)}]);
    if tx
        .execute(
            r#"UPDATE "JobRun" SET actions=actions||$2::jsonb WHERE id=$1 AND status='running'"#,
            &[&run, &value],
        )
        .await?
        != 1
    {
        return Err("Job already closed".into());
    }
    Ok(())
}

#[test]
fn manifest() {
    let listed = tools(false);
    let mut names = listed
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(
        names,
        include_str!("daily/tool_names.txt")
            .lines()
            .collect::<Vec<_>>()
    );
    assert_eq!(tools(true).len(), names.len() + 2);
    for tool in listed {
        let s = &tool["inputSchema"];
        for key in s["required"].as_array().into_iter().flatten() {
            assert!(
                s["properties"].get(key.as_str().unwrap()).is_some(),
                "{tool}"
            );
        }
    }
}
