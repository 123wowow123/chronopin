use super::*;
use tokio_postgres::Transaction;
#[path = "../../../pages/source_wiki.rs"]
#[allow(dead_code)]
mod source;
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
pub(super) fn draft(row: &Value, bad: bool) -> Value {
    let artist = get(row, "artist");
    let title = get(row, "title");
    let chart = get(row, "chartName");
    let country = get(row, "country");
    let summary = get(row, "summary");
    let rank = &row["rank"];
    let year = &row["year"];
    let link = get(row, "sourceUrl");
    let label = if bad {
        format!("{chart} {year}, unverified")
    } else {
        format!("{chart} #{rank} {year}")
    };
    let description = if bad {
        format!(
            "Unverified: {}",
            summary.trim_start_matches("Unverified:").trim()
        )
    } else {
        format!(
            "{artist} achieved the #{rank} music ranking of {year} on {country}'s {chart}. {summary}"
        )
    };
    let mut html = format!(
        "<p>{}<cite data-ref=\"{}\"></cite></p>",
        esc(if bad { &description } else { summary }),
        esc(link)
    );
    if !get(row, "streamsOrUnits").is_empty() {
        html.push_str(&format!(
            "<p><strong>Performance:</strong> {}</p>",
            esc(get(row, "streamsOrUnits"))
        ))
    }
    if let Some(n) = row["weeksAtNumberOne"].as_u64().filter(|n| *n > 0) {
        html.push_str(&format!("<p><strong>Weeks at number one:</strong> {n}</p>"))
    }
    let year_string = year.to_string();
    let mut tags = vec![
        get(row, "continent"),
        country,
        &year_string,
        chart,
        artist,
        "Music Ranking",
    ];
    tags.extend(
        row["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    );
    if bad {
        tags.push("Unverified chart claim")
    }
    let mut seen = BTreeSet::new();
    let tags = tags
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .map(|name| json!({"name":name,"kind":"topic","source":"user"}))
        .collect::<Vec<_>>();
    let mut media = vec![];
    let art = get(row, "artworkUrl");
    if !art.is_empty() {
        media.push(json!({"type":"1","originalUrl":art,"authorName":artist,"authorUrl":link}))
    }
    let yt = get(row, "youtubeId");
    if valid_video(yt) {
        let iframe = format!(
            "<iframe width=\"480\" height=\"270\" src=\"https://www.youtube.com/embed/{yt}?feature=oembed&amp;enablejsapi=1\" allowfullscreen title=\"{} by {}\"></iframe>",
            esc(title),
            esc(artist)
        );
        media.push(json!({"type":"3","originalUrl":format!("https://www.youtube.com/watch?v={yt}"),"authorName":artist,"authorUrl":link,"html":iframe,"thumbName":(!art.is_empty()).then_some(art)}));
    }
    let reason = if bad {
        "No source confirms this chart position. Research is pending.".to_owned()
    } else {
        format!("Chart source for the {year} #{rank} ranking.")
    };
    json!({"chartId":row["id"],"company":artist,"productName":title,"sourceUrl":link,"title":format!("{artist} — \"{title}\" ({label})"),"description":description,
 "longFormSummary":html,"categories":["Music"],"tags":tags,"address":country,"allDay":true,
 "utcStartDateTime":format!("{}T00:00:00.000Z",get(row,"releaseDate")),"media":media,
 "dateConfidence":if bad{"estimated"}else{"confirmed"},"dateConfidenceReasoning":if bad{"Song release date. The chart claim is unverified."}else{"Release date from the chart catalog."},
 "references":[{"url":link,"title":format!("{chart} — {year}"),"confidence":if bad{60}else{90},"reasoning":reason}]})
}
async fn create(tx: &Transaction<'_>, user: i32, p: &Value) -> Result<i32> {
    let artist = get(p, "company");
    let company:i32=tx.query_one(r#"INSERT INTO "Company"(name) VALUES($1::text::citext) ON CONFLICT(name) DO UPDATE SET name="Company".name RETURNING id"#,&[&artist]).await?.get(0);
    let id:i32=tx.query_one(r#"INSERT INTO "Pin"(title,description,"sourceUrl","longFormSummary",address,"companyId","productName","dateConfidence","dateConfidenceReasoning","utcStartDateTime","allDay","userId")
 SELECT title,description,"sourceUrl","longFormSummary",address,$1::integer,"productName","dateConfidence","dateConfidenceReasoning","utcStartDateTime",true,$2::integer
 FROM jsonb_populate_record(NULL::"Pin",$3) RETURNING id"#,&[&company,&user,p]).await?.get(0);
    let mut tags = p["tags"].clone();
    tags.as_array_mut()
        .unwrap()
        .push(json!({"name":"Music","kind":"category","source":"user"}));
    tx.execute(r#"INSERT INTO "PinTag"("pinId",name,kind,source)
 SELECT $1::int,t.name,t.kind,t.source FROM jsonb_populate_recordset(NULL::"PinTag",$2) t ON CONFLICT DO NOTHING"#,&[&id,&tags]).await?;
    tx.execute(r#"INSERT INTO "PinReference"("pinId",url,title,confidence,reasoning)
 SELECT $1::int,url,title,confidence,reasoning FROM jsonb_populate_recordset(NULL::"PinReference",$2)"#,&[&id,&p["references"]]).await?;
    Ok(id)
}
async fn media(tx: &Transaction<'_>, id: i32, p: &Value, apply: bool) -> Result<usize> {
    let mut added = 0;
    for m in p["media"].as_array().ok_or("Missing media")? {
        let url = get(m, "originalUrl");
        if tx.query_opt(r#"SELECT 1 FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId" WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m."originalUrl"=$2 LIMIT 1"#,&[&id,&url]).await?.is_some(){continue}
        if apply {
            let mid:i32=tx.query_one(r#"INSERT INTO "Medium"(type,"thumbName","originalUrl","authorName","authorUrl",html)
 SELECT type,"thumbName","originalUrl","authorName","authorUrl",html FROM jsonb_populate_record(NULL::"Medium",$1) RETURNING id"#,&[m]).await?.get(0);
            tx.execute(
                r#"INSERT INTO "PinMedium"("pinId","mediumId") VALUES ($1,$2)"#,
                &[&id, &mid],
            )
            .await?;
        }
        added += 1;
    }
    Ok(added)
}
async fn cite(tx: &Transaction<'_>, pin: i32, p: &Value) -> Result<()> {
    let url = get(p, "sourceUrl");
    let key = source::wiki_key(url).ok_or("Unsupported source URL")?;
    let title = get(&p["references"][0], "title");
    let id: i32 = tx
        .query_one(
            r#"INSERT INTO "Source" ("urlKey",url,title,kind) VALUES($1,$2,$3,'web')
 ON CONFLICT ("urlKey") DO UPDATE SET title=coalesce("Source".title,excluded.title) RETURNING id"#,
            &[&key, &url, &title],
        )
        .await?
        .get(0);
    tx.execute(
        r#"INSERT INTO "PinSource" ("pinId","sourceId",role) VALUES($1,$2,'source')
 ON CONFLICT ("pinId","sourceId") DO UPDATE SET "utcRemovedDateTime"=NULL,role='source'"#,
        &[&pin, &id],
    )
    .await?;
    Ok(())
}
pub(super) async fn run(
    db: &mut Client,
    dir: &Path,
    f: &Flags,
    command: &str,
    drafts: Vec<Value>,
) -> Result<()> {
    let apply = f.contains_key("apply");
    let seed = command == "music:seed";
    let wiki = command == "music:wikis";
    let mut docs = BTreeMap::new();
    if wiki {
        let input = f
            .get("wikis")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("musicWikis.json"));
        let entries: Vec<Value> = serde_json::from_reader(fs::File::open(input)?)?;
        for v in entries {
            let link = get(&v, "url").to_owned();
            if !source::check(&v) {
                return Err(format!("Invalid source wiki for {link}").into());
            }
            docs.insert(link, v);
        }
    }
    let tx = db.transaction().await?;
    if apply {
        tx.query_one("SELECT pg_advisory_xact_lock(hashtext('music:seed'))", &[])
            .await?;
    }
    let uid = f.get("user-id").map(|id| id.parse::<i32>()).transpose()?;
    let user: i32 = tx
        .query_opt(
            r#"SELECT id FROM "User" WHERE "utcDeletedDateTime" IS NULL AND
 (id=$1::integer OR ($1 IS NULL AND lower(ltrim("userName"::text,'@'))='musicdesk'))"#,
            &[&uid],
        )
        .await?
        .ok_or("Specify an existing MusicDesk account using --user-id")?
        .get(0);
    let mut mapping = BTreeMap::<String, i32>::new();
    let mut titles = BTreeSet::new();
    let mut cited = BTreeSet::new();
    let (mut missing, mut attachments, mut pages) = (0, 0, 0);
    for p in drafts {
        let title = get(&p, "title");
        let key = get(&p, "chartId");
        if !titles.insert(title.to_owned()) {
            return Err(format!("Ambiguous chart title {title}").into());
        }
        let found=tx.query_opt(r#"SELECT id,"sourceUrl" FROM "Pin" WHERE "userId"=$1 AND title=$2 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&user,&title]).await?;
        let id = if let Some(r) = found {
            if r.get::<_, Option<&str>>(1) != Some(get(&p, "sourceUrl")) {
                return Err(format!("Source mismatch on {key}").into());
            }
            r.get(0)
        } else {
            missing += 1;
            if !seed || !apply {
                if seed {
                    attachments += p["media"].as_array().unwrap().len();
                }
                continue;
            }
            create(&tx, user, &p).await?
        };
        mapping.insert(key.to_owned(), id);
        if wiki {
            if let Some(entry) = docs.get(get(&p, "sourceUrl")) {
                if apply {
                    cite(&tx, id, &p).await?;
                }
                if !cited.insert(get(&p, "sourceUrl").to_owned()) {
                    continue;
                }
                if apply {
                    let result = source::apply(&tx, entry, f.contains_key("rewrite")).await?;
                    if result["status"] == "unchanged" {
                        continue;
                    }
                    if result["status"] != "saved" {
                        return Err(format!("Wiki rejected {result}").into());
                    }
                }
                pages += 1;
            }
        } else {
            if apply && seed {
                cite(&tx, id, &p).await?
            }
            attachments += media(&tx, id, &p, apply).await?;
        }
    }
    if let Some(path) = f.get("out") {
        write(Path::new(path), &json!(mapping))?
    }
    tx.commit().await?;
    println!(
        "{} mapped, {missing} initially missing, {attachments} media, {pages} wikis, apply={apply}",
        mapping.len()
    );
    Ok(())
}

#[test]
fn uncertain_chart() {
    let p = draft(
        &json!({"artist":"A & B","title":"<X>","chartName":"Charts","rank":1,"year":2024,"summary":"<test>","youtubeId":"abcdefghijkl","genres":["Pop","pop"]}),
        true,
    );
    assert_eq!(p["title"], "A & B — \"<X>\" (Charts 2024, unverified)");
    assert_eq!(p["references"][0]["confidence"], 60);
    assert!(get(&p, "longFormSummary").contains("&lt;test&gt;"));
    assert_eq!(p["media"], json!([]));
}
