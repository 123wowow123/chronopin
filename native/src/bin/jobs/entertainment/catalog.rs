#[path = "awards.rs"]
mod awards;
use super::*;
#[path = "scores.rs"]
mod scores;
#[path = "streaming.rs"]
mod streaming;
#[path = "videos.rs"]
mod videos;
use regex::Regex;
use tokio_postgres::Transaction;
fn link<'a>(v: &'a Value, k: &str, domains: &[&str]) -> Result<&'a str> {
    let raw = v[k].as_str().ok_or("Missing URL")?;
    let url = remote::address(raw).map_err(|_| "Expected a web URL")?;
    let d = url.domain().ok_or("Missing host")?;
    if url.scheme() != "https"
        || !domains.is_empty()
            && !domains
                .iter()
                .any(|x| d == *x || d.ends_with(&format!(".{x}")))
    {
        return Err("Unexpected provider URL".into());
    }
    Ok(raw)
}
async fn fetch(url: Url) -> Result<Value> {
    let (_, data) = remote::bounded(url, 4 * 1024 * 1024)
        .await
        .map_err(|_| "Lookup failed")?;
    Ok(serde_json::from_slice(&data)?)
}
fn query(base: &str, key: &str, title: &str) -> Result<Url> {
    let mut u = Url::parse(base)?;
    u.query_pairs_mut().append_pair(key, title);
    Ok(u)
}
fn exact(title: &str, candidate: &str) -> bool {
    !candidate.is_empty() && norm(title) == norm(candidate)
}
fn film(title: &str, year: i32, s: &str) -> Option<Value> {
    Regex::new(r#"href="(/([a-z0-9-]+)-(\d{4})-\d+/movie-overview)""#).ok()?.captures_iter(s)
 .find(|m|m[3].parse::<i32>()==Ok(year)&&exact(title,&m[2]))
 .map(|m|json!({"merchants":[{"label":"Fandango","url":format!("https://www.fandango.com{}",&m[1])}]}))
}
fn series_match(hit: &Value, title: &str) -> bool {
    ["title", "title_english", "title_japanese"]
        .into_iter()
        .filter_map(|k| hit[k].as_str())
        .chain(
            hit["title_synonyms"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .chain(
            hit["titles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["title"].as_str()),
        )
        .any(|s| exact(s, title))
}
fn series_candidates(data: &mut Value, title: &str, year: i32) {
    if let Some(rows) = data["data"].as_array_mut() {
        rows.retain(|hit| {
            series_match(hit, title)
                && hit["year"]
                    .as_i64()
                    .is_none_or(|n| n <= i64::from(year) + 1)
        });
        if rows.len() > 1 && rows.iter().any(|r| r["year"] == year) {
            rows.retain(|r| r["year"] == year)
        }
        if rows.len() > 1 {
            rows.clear()
        }
    }
}
fn screen(data: &Value, title: &str, manga: bool) -> Option<Value> {
    let hit = data["data"]
        .as_array()?
        .iter()
        .find(|hit| series_match(hit, title))?;
    let mut v = json!({});
    if let Some(score) = hit["score"].as_f64() {
        v["ratings"] =
            json!([{"source":"MyAnimeList","score":score,"scoreMax":10,"url":hit["url"]}])
    }
    if !manga {
        v["streaming"] = json!(streaming::links(&hit["streaming"]));
        if let Some(s) = hit["source"].as_str().filter(|s| {
            matches!(
                *s,
                "Manga" | "Light novel" | "Novel" | "Game" | "Visual novel" | "Web manga"
            )
        }) {
            v["adaptedFrom"] = json!(s);
        }
        if let Some(n) = hit["episodes"].as_i64() {
            v["episodes"] = json!({"episodeCount":n,"episodeStatus":if hit["airing"]==true{"ongoing"}else{"complete"}})
        }
        if let Some(key) = hit["trailer"]["youtube_id"].as_str() {
            v["video"] = json!({"url":format!("https://www.youtube.com/watch?v={key}"),"authorName":"MyAnimeList","authorUrl":hit["url"]})
        }
    }
    Some(v)
}
async fn discover(cmd: &str, title: &str, year: i32) -> Result<Option<Value>> {
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return Ok(None);
    }
    match cmd {
        "merchants:movies" => {
            let u = query("https://www.fandango.com/search?mode=general", "q", title)?;
            let (_, data) = remote::bounded(u, 4 * 1024 * 1024)
                .await
                .map_err(|_| "Ticket search failed")?;
            Ok(film(title, year, &String::from_utf8_lossy(&data)))
        }
        "media:manga-scores" | "media:screen" => {
            let manga = cmd == "media:manga-scores";
            let base = if manga {
                "https://api.jikan.moe/v4/manga?limit=8"
            } else {
                "https://api.jikan.moe/v4/anime?limit=8"
            };
            let mut data = fetch(query(base, "q", title)?).await?;
            if !manga {
                series_candidates(&mut data, title, year)
            }
            if !manga
                && let Some(hit) = data["data"]
                    .as_array_mut()
                    .and_then(|rows| rows.first_mut())
                && let Some(id) = hit["mal_id"].as_u64()
                && hit["streaming"].is_null()
            {
                tokio::time::sleep(Duration::from_millis(450)).await;
                if let Ok(full) = fetch(Url::parse(&format!(
                    "https://api.jikan.moe/v4/anime/{id}/full"
                ))?)
                .await
                {
                    hit["streaming"] = full["data"]["streaming"].clone();
                }
            }
            Ok(screen(&data, title, manga))
        }
        "media:alt-videos" => {
            let data=fetch(query("https://api.dailymotion.com/videos?fields=id,title,owner.screenname,owner.url&limit=15","search",title)?).await?;
            Ok(data["list"].as_array().into_iter().flatten().find(|x|x["title"].as_str().is_some_and(|s|exact(s,title))).map(|x|json!({"video":{"url":format!("https://www.dailymotion.com/embed/video/{}",x["id"].as_str().unwrap_or_default()),"authorName":x["owner.screenname"],"authorUrl":x["owner.url"]}})))
        }
        "games:markets" => {
            let data = fetch(query(
                "https://gamma-api.polymarket.com/public-search?limit_per_type=10",
                "q",
                title,
            )?)
            .await?;
            let refs=data["events"].as_array().into_iter().flatten().filter_map(|e|{
 let question=e["title"].as_str()?;
 let slug=e["slug"].as_str()?;
 if norm(title).len()<5||!norm(question).contains(&norm(title)){return None}
 Some(json!({"title":question,"url":format!("https://polymarket.com/event/{slug}"),"confidence":50,"reasoning":"Prediction market matching the game title"}))
 }).collect::<Vec<_>>();
            Ok((!refs.is_empty()).then(|| json!({"references":refs})))
        }
        _ => Ok(None),
    }
}
async fn ratings(tx: &Transaction<'_>, id: i32, v: &Value) -> Result<()> {
    for r in v["ratings"].as_array().into_iter().flatten() {
        let source = r["source"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
            .ok_or("Rating source missing")?;
        let max = r["scoreMax"]
            .as_f64()
            .filter(|n| *n > 0.)
            .ok_or("Invalid scale")?;
        let score = r["score"]
            .as_f64()
            .filter(|n| *n >= 0. && *n <= max)
            .ok_or("Score outside scale")?;
        let url = link(r, "url", &[])?;
        tx.execute(r#"INSERT INTO "PinRating" ("pinId",source,score,"scoreMax",url) VALUES($1,$2,$3::float8,$4::float8,$5) ON CONFLICT("pinId",source) DO UPDATE SET score=excluded.score,"scoreMax"=excluded."scoreMax",url=excluded.url"#,&[&id,&source,&score,&max,&url]).await?;
    }
    Ok(())
}
async fn refs(tx: &Transaction<'_>, id: i32, v: &Value) -> Result<()> {
    for r in v["references"].as_array().into_iter().flatten() {
        let url = link(r, "url", &["polymarket.com", "kalshi.com", "twitch.tv"])?;
        let title = r["title"].as_str().ok_or("Missing reference title")?;
        let confidence = r["confidence"]
            .as_i64()
            .filter(|n| (0..=100).contains(n))
            .unwrap_or(50) as i16;
        let reasoning = r["reasoning"].as_str();
        tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning) SELECT $1,$2::text,$3,$4,$5 WHERE NOT EXISTS(SELECT 1 FROM "PinReference" WHERE "pinId"=$1 AND url=$2)"#,&[&id,&url,&title,&confidence,&reasoning]).await?;
    }
    Ok(())
}
async fn video(tx: &Transaction<'_>, id: i32, v: &Value, cmd: &str) -> Result<()> {
    let m = &v["video"];
    let url = link(
        m,
        "url",
        match cmd {
            "media:twitch" => &["clips.twitch.tv"],
            "media:alt-videos" => &["dailymotion.com", "player.vimeo.com"],
            _ => &["youtube.com", "youtu.be"],
        },
    )?;
    let author = m["authorName"].as_str();
    let credit = if m["authorUrl"].is_string() {
        Some(link(m, "authorUrl", &[])?)
    } else {
        None
    };
    let existing=tx.query(r#"SELECT m."originalUrl" FROM "Medium" m JOIN "PinMedium" pm ON m.id=pm."mediumId" WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m.type='3'"#,&[&id]).await?;
    if matches!(cmd, "media:videos" | "media:screen") && !existing.is_empty()
        || cmd == "media:alt-videos" && existing.len() != 1
        || existing
            .iter()
            .any(|r| r.get::<_, Option<&str>>(0) == Some(url))
    {
        return Ok(());
    }
    tx.execute(r#"WITH m AS (INSERT INTO "Medium"(type,"originalUrl","authorName","authorUrl") VALUES ('3',$2,$3,$4) RETURNING id) INSERT INTO "PinMedium" ("pinId","mediumId") SELECT $1,id FROM m"#,&[&id,&url,&author,&credit]).await?;
    Ok(())
}
async fn apply_row(tx: &Transaction<'_>, cmd: &str, id: i32, v: &Value) -> Result<()> {
    tx.query_one(
        r#"SELECT 1 FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,
        &[&id],
    )
    .await?;
    match cmd {
        "media:studio-locations" => {
            tx.execute(r#"UPDATE "Pin" p SET location=ST_SetSRID(ST_MakePoint(c."hqLongitude",c."hqLatitude"),4326)::geography,address=c."hqAddress" FROM "Company" c WHERE p.id=$1 AND p."companyId"=c.id AND p.location IS NULL AND COALESCE(p.address,'')='' AND c."hqLatitude" IS NOT NULL AND c."hqLongitude" IS NOT NULL AND c."hqAddress" IS NOT NULL"#,&[&id]).await?;
        }
        "games:markets" => refs(tx, id, v).await?,
        "media:manga-scores" => ratings(tx, id, v).await?,
        "media:screen" => {
            streaming::save(tx, id, v).await?;
            ratings(tx, id, v).await?;
            if v["video"].is_object() {
                video(tx, id, v, cmd).await?
            }
            if v["episodes"].is_object() {
                let count = v["episodes"]["episodeCount"]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or("Bad episode count")?;
                let status = v["episodes"]["episodeStatus"]
                    .as_str()
                    .ok_or("Missing status")?;
                tx.execute(r#"UPDATE "Pin" SET "episodeCount"=$2,"episodeStatus"=$3 WHERE id=$1 AND "episodeCount" IS NULL"#,&[&id,&count,&status]).await?;
            }
        }
        "media:videos" | "media:twitch" | "media:alt-videos" => {
            video(tx, id, v, cmd).await?;
            if cmd == "media:twitch" {
                refs(tx, id, v).await?
            }
        }
        "media:score-markets" => {
            let m = &v["market"];
            let site = m["site"].as_str().ok_or("Missing market site")?;
            let forecast = match site {
                "Metacritic" => "Kalshi Metacritic forecast",
                "Rotten Tomatoes" => "Kalshi RT forecast",
                _ => return Err("Unsupported review site".into()),
            };
            let settled = m["settled"] == true;
            if settled {
                tx.execute(
                    r#"DELETE FROM "PinRating" WHERE "pinId"=$1 AND source=$2"#,
                    &[&id, &forecast],
                )
                .await?;
            }
            if tx
                .query_opt(
                    r#"SELECT 1 FROM "PinRating" WHERE "pinId"=$1 AND source=$2"#,
                    &[&id, &site],
                )
                .await?
                .is_none()
            {
                let url = if settled && m["siteUrl"].is_string() {
                    &m["siteUrl"]
                } else {
                    &m["url"]
                };
                ratings(tx,id,&json!({"ratings":[{"source":if settled{site}else{forecast},"score":m["score"],"scoreMax":100,"url":url}]})).await?
            }
        }
        "merchants:movies" => {
            for m in v["merchants"].as_array().ok_or("Missing merchants")? {
                let url = link(m, "url", &["fandango.com", "amazon.com"])?;
                let label = m["label"]
                    .as_str()
                    .filter(|s| matches!(*s, "Amazon" | "Fandango"))
                    .ok_or("Bad movie store")?;
                let price = m["price"].as_f64().filter(|n| *n >= 0.);
                tx.execute(r#"INSERT INTO "Merchant" ("pinId",label,url,price) SELECT $1,$2::text,$3::text,$4::float8 WHERE NOT EXISTS(SELECT 1 FROM "Merchant" WHERE "pinId"=$1 AND (url=$3 OR label=$2))"#,&[&id,&label,&url,&price]).await?;
            }
        }
        "media:awards" => {
            for row in v["awards"].as_array().ok_or("Missing awards")? {
                link(row, "sourceUrl", &[])?;
                tx.execute(r#"INSERT INTO "PinAward" ("pinId",body,award,year,work,result,"sourceUrl") SELECT $1,body,award,year,work,result,"sourceUrl" FROM jsonb_populate_record(NULL::"PinAward",$2) ON CONFLICT ("pinId",body,award,year,work) DO UPDATE SET result=excluded.result,"sourceUrl"=excluded."sourceUrl""#,&[&id,row]).await?;
            }
        }
        _ => return Err("Unknown catalog command".into()),
    }
    Ok(())
}
pub(super) async fn run(
    db: &mut Client,
    cmd: &str,
    f: &Flags,
    ids: &[i32],
    limit: i64,
    apply: bool,
) -> Result<()> {
    let supplied = if let Some(path) = f.get("file") {
        input(path)?
    } else {
        Value::Null
    };
    let first = f
        .get("from-id")
        .map(|s| s.parse::<i32>())
        .transpose()?
        .unwrap_or(0);
    let offset = f
        .get("offset")
        .map(|s| s.parse::<i64>())
        .transpose()?
        .unwrap_or(0);
    let delay = f
        .get("delay")
        .map(|s| s.parse::<f64>())
        .transpose()?
        .unwrap_or(if cmd == "media:alt-videos" { 0.4 } else { 0.6 });
    let category = f.get("category");
    let mut data = BTreeMap::new();
    if !supplied.is_null() {
        for v in supplied.as_array().ok_or("Expected an array of findings")? {
            let id = v["pinId"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or("Missing pinId")?;
            if id < first {
                continue;
            }
            if let Some(tag)=category && db.query_opt(r#"SELECT 1 FROM "PinTag" WHERE "pinId"=$1 AND kind='category' AND name=$2::text LIMIT 1"#,&[&id,&tag]).await?.is_none(){continue}
            if (ids.is_empty() || ids.contains(&id)) && data.insert(id, v.clone()).is_some() {
                return Err("Duplicate pinId".into());
            }
        }
        data = data
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect();
    } else {
        let categories = if let Some(k) = category {
            vec![k.as_str()]
        } else {
            match cmd {
                "media:manga-scores" => vec!["Manga", "Comics"],
                "merchants:movies" => vec!["Movie"],
                "games:markets" | "media:twitch" => vec!["Gaming"],
                "media:screen" => vec!["Anime"],
                _ => vec!["Movie", "TV", "Gaming", "Anime"],
            }
        };
        let rows=db.query(r#"SELECT p.id,coalesce(nullif(p."productName",''),p.title),extract(year FROM p."utcStartDateTime")::int,EXISTS(SELECT 1 FROM "PinBaseCache" g WHERE g.id=p.id AND 'Gaming'=ANY(g.categories) AND NOT g.categories::text[] && ARRAY['Anime','Movie','TV']) FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND EXISTS(SELECT FROM "PinBaseCache" c WHERE c.id=p.id AND c.categories::text[] && $2::text[]) AND ($3::bool IS FALSE OR p.location IS NULL AND coalesce(p.address,'')='' AND EXISTS(SELECT 1 FROM "Company" c WHERE c.id=p."companyId" AND c."hqLatitude" IS NOT NULL AND c."hqLongitude" IS NOT NULL AND c."hqAddress" IS NOT NULL)) AND p.id>=$5 ORDER BY p.id LIMIT $4 OFFSET $6"#,&[&ids,&categories,&(cmd=="media:studio-locations"),&limit,&first,&offset]).await?;
        let awards = if cmd == "media:awards" && !rows.is_empty() {
            awards::catalogue().await?
        } else {
            vec![]
        };
        let mut index = scores::Index::default();
        let mut videos = videos::Lookup::default();
        for r in rows {
            let id: i32 = r.get(0);
            let title: &str = r.get(1);
            let year = r.get::<_, Option<i32>>(2).unwrap_or_default();
            if cmd == "media:studio-locations" {
                data.insert(id, json!({"pinId":id,"title":title}));
                continue;
            }
            let finding = match cmd {
                "media:awards" => awards::find(&awards, title),
                "media:score-markets" => index.find(title, year, r.get(3)).await?,
                "media:twitch" | "media:videos" => {
                    videos.lookup(cmd == "media:twitch", title).await?
                }
                _ => discover(cmd, title, year).await?,
            };
            if let Some(mut v) = finding {
                v["pinId"] = json!(id);
                data.insert(id, v);
            }
            if cmd != "media:awards" {
                tokio::time::sleep(Duration::from_secs_f64(delay)).await;
            }
        }
    }
    if cmd == "media:screen" {
        let skip = f.get("skip-trailer");
        let all = skip.is_some_and(|s| s == "all");
        let exclude = if all {
            vec![]
        } else {
            skip.into_iter()
                .flat_map(|s| s.split(','))
                .map(|s| s.trim().parse::<i32>())
                .collect::<std::result::Result<Vec<_>, _>>()?
        };
        for (id, row) in &mut data {
            streaming::project(
                row,
                all || exclude.contains(id),
                f.contains_key("streaming-only"),
            );
        }
    }
    let plan = json!(data.values().collect::<Vec<_>>());
    if let Some(p) = f.get("out") {
        write(p, &plan)?
    }
    if apply {
        let tx = db.transaction().await?;
        for (id, v) in &data {
            apply_row(&tx, cmd, *id, v).await?
        }
        tx.commit().await?;
    }
    println!("{plan}");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_aliases_and_remakes() {
        let mut data = json!({"data":[{"year":2021,"title":"Example"},{"year":2026,"title_synonyms":["Example"]},{"year":2026,"title":"Example II"}]});
        series_candidates(&mut data, "Example", 2026);
        assert_eq!(data["data"].as_array().unwrap().len(), 1);
        assert_eq!(data["data"][0]["year"], 2026);
        let mut ambiguous = json!({"data":[{"title":"Example"},{"title":"Example"}]});
        series_candidates(&mut ambiguous, "Example", 2026);
        assert!(screen(&ambiguous, "Example", false).is_none());
    }
    #[test]
    fn movies() {
        let s = r#"<a href="/a-film-2026-123/movie-overview">"#;
        assert!(film("A film", 2026, s).is_some());
        assert!(film("Another film", 2026, s).is_none());
        assert!(film("A film", 2025, s).is_none());
    }
    #[test]
    fn comics() {
        let data = json!({"data":[{"title":"A series","score":8.8,"url":"https://example.org"}]});
        assert!(screen(&data, "A series volume 1", true).is_none());
        assert_eq!(
            screen(&data, "A Series", true).unwrap()["ratings"][0]["score"],
            8.8
        );
    }
    #[test]
    fn domains() {
        assert!(
            link(
                &json!({"url":"https://evilkalshi.com/"}),
                "url",
                &["kalshi.com"]
            )
            .is_err()
        );
    }
}
