use super::*;
use crate::{imports::photos::remote, media};
use scraper::{Html, Selector};
use std::time::Duration;
fn page_text(html: &str, start: usize) -> Value {
    let doc = Html::parse_document(html);
    let first = |s: &str| doc.select(&Selector::parse(s).unwrap()).next();
    let title = first("title")
        .map(|el| el.text().collect::<String>())
        .unwrap_or_default();
    let root = first("main")
        .or_else(|| first("article"))
        .or_else(|| first("body"))
        .unwrap_or_else(|| doc.root_element());
    let mut words = vec![];
    for node in root.descendants() {
        let Some(t) = node.value().as_text() else {
            continue;
        };
        if node
            .ancestors()
            .filter_map(|n| n.value().as_element())
            .any(|el| {
                matches!(
                    el.name(),
                    "script" | "style" | "noscript" | "template" | "svg"
                ) || el.attr("hidden").is_some()
                    || el.attr("aria-hidden") == Some("true")
            })
        {
            continue;
        }
        words.extend(t.split_whitespace());
    }
    let body = words.join(" ");
    let count = body.chars().count();
    let start = start.min(count);
    json!({"title":cut(&title,512),"length":count,"offset":start,"text":body.chars().skip(start).take(28000).collect::<String>()})
}
async fn fetch(s: &str, limit: usize) -> Result<Vec<u8>> {
    let url = remote::address(s).map_err(|_| "Expected a public HTTP(S) URL")?;
    let (_, bytes) = remote::bounded(url, limit)
        .await
        .map_err(|e| format!("Source unavailable ({e})"))?;
    Ok(bytes)
}
async fn check_image(db: &Client, v: &Value) -> Result<Value> {
    let url = string(v, "url")?;
    let bytes = fetch(url, 12 * 1024 * 1024).await?;
    let len = bytes.len();
    let mime = image::guess_format(&bytes)?.to_mime_type();
    let img = media::decode(bytes)?;
    let hash = crate::sources::replacements::difference_hash(&img);
    let mut result = json!({"width":img.width(),"height":img.height(),"type":mime,"bytes":len,"hash":format!("{hash:016x}")});
    if v.get("pinId").is_some() {
        let pin = pin_id(v)?;
        let mut duplicates = vec![];
        let mut f = Flags::new();
        if let Ok(dir) = env::var("CHRONOPIN_THUMBS_DIR") {
            f.insert("dir".into(), dir);
        }
        let store = media::store(&f, false).ok();
        for r in db.query(r#"SELECT m.id,m."originalUrl",m."thumbName" FROM "PinMedium" pm JOIN "Medium" m ON pm."mediumId"=m.id WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL AND m.type='1' ORDER BY m.id"#,&[&pin]).await?{
 let src=r.get::<_,Option<&str>>(1);
 let mut other=None;
 if let (Some(storage),Some(name))=(&store,r.get::<_,Option<&str>>(2))&&let Ok(bytes)=storage.read(name).await{other=media::decode(bytes).ok();}
 if other.is_none()&&let Some(s)=src&&s!=url&&let Ok(bytes)=fetch(s,12*1024*1024).await{other=media::decode(bytes).ok();}
 if src==Some(url)||other.is_some_and(|img|(crate::sources::replacements::difference_hash(&img)^hash).count_ones()<=6){
 duplicates.push(json!({"mediumId":r.get::<_,i32>(0),"originalUrl":src}));
 }
 }
        result["repeatsPictureOnPin"] = json!(duplicates);
    }
    Ok(result)
}
async fn probe(mut check: Value) -> Option<Value> {
    let url = check["url"].as_str().unwrap_or_default();
    let url = match remote::address(url) {
        Ok(u) => u,
        Err(_) => {
            check["state"] = json!("unreachable");
            check["detail"] = json!("Invalid or private address");
            return Some(check);
        }
    };
    if env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1") {
        return None;
    }
    let picture = check["what"] == "picture";
    let result = remote::bounded_with_timeout(
        url,
        if picture {
            12 * 1024 * 1024
        } else {
            4 * 1024 * 1024
        },
        Duration::from_secs(5),
        Duration::from_secs(8),
    )
    .await;
    let (state, detail) = match result {
        Ok((_, data)) if picture && image::guess_format(&data).is_err() => {
            ("broken", "Does not return an image".to_owned())
        }
        Ok(_) => return None,
        Err(status) => ("unreachable", status.to_string()),
    };
    check["state"] = json!(state);
    check["detail"] = json!(detail);
    Some(check)
}
async fn check(db: &Client, id: i32, refs: bool) -> Result<Value> {
    let Some(row) = db
        .query_opt(
            r#"SELECT title,"sourceUrl" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
            &[&id],
        )
        .await?
    else {
        return Ok(Value::Null);
    };
    let mut checks = vec![];
    let mut counts = json!({"pictures":0,"videos":0,"posts":0});
    for r in db.query(r#"SELECT m.id,m.type,m."originalUrl",m.html FROM "PinMedium" pm JOIN "Medium" m ON pm."mediumId"=m.id WHERE pm."pinId"=$1 AND pm."utcDeletedDateTime" IS NULL"#,&[&id]).await?{
 let (what,key)=match r.get::<_,&str>(1){"1"=>("picture","pictures"),"2"=>("post","posts"),"3"=>("video","videos"),_=>continue};
 counts[key]=json!(counts[key].as_u64().unwrap_or(0)+1);
 let url=r.get::<_,Option<&str>>(2).or_else(||r.get::<_,Option<&str>>(3)?.split_once("src=\"")?.1.split('"').next());
 if let Some(url)=url{checks.push(json!({"mediumId":r.get::<_,i32>(0),"url":url,"what":what}));}
 }
    if let Some(url) = row.get::<_, Option<&str>>(1) {
        checks.push(json!({"url":url,"what":"source"}));
    }
    if refs {
        for r in db
            .query(r#"SELECT url FROM "PinReference" WHERE "pinId"=$1"#, &[&id])
            .await?
        {
            checks.push(json!({"url":r.get::<_,&str>(0),"what":"reference"}));
        }
    }
    let mut problems = vec![];
    let offline = env::var("CHRONOPIN_OFFLINE").as_deref() == Ok("1");
    for chunk in checks.chunks(4) {
        let mut workers = tokio::task::JoinSet::new();
        for c in chunk {
            workers.spawn(probe(c.clone()));
        }
        while let Some(item) = workers.join_next().await {
            if let Some(p) = item? {
                problems.push(p);
            }
        }
    }
    Ok(
        json!({"pinId":id,"title":row.get::<_,&str>(0),"media":counts,"problems":problems,"networkChecked":!offline}),
    )
}
pub(super) async fn call(db: &Client, tool: &str, v: &Value) -> Result<Value> {
    match tool {
        "read_page" => {
            let body = fetch(string(v, "url")?, 4 * 1024 * 1024).await?;
            Ok(page_text(
                &String::from_utf8_lossy(&body),
                bounded(v, "offset", 0, 0, 4 * 1024 * 1024) as usize,
            ))
        }
        "check_image" => check_image(db, v).await,
        "check_pin_health" => check(db, pin_id(v)?, v["references"] == true).await,
        "pin_health_scan" => {
            let ids = db
                .query(
                    include_str!("health.sql"),
                    &[&bounded(v, "limit", 25, 1, 60)],
                )
                .await?;
            let mut found = vec![];
            for id in &ids {
                let item = check(db, id.get(0), false).await?;
                if item["problems"].as_array().is_some_and(|a| !a.is_empty()) {
                    found.push(item);
                }
            }
            Ok(
                json!({"checked":ids.len(),"withProblems":found,"networkChecked":env::var("CHRONOPIN_OFFLINE").as_deref()!=Ok("1")}),
            )
        }
        _ => Err("Unknown health tool".into()),
    }
}
#[test]
fn readable_text_and_unicode() {
    let s = "<title>Source</title><main>één <style>ignored</style><div hidden>skip</div><b>fact</b><script>ignore()</script></main>";
    assert_eq!(
        page_text(s, 1),
        json!({"title":"Source","length":8,"text":"én fact","offset":1})
    );
    assert_eq!(page_text(s, 99)["offset"], 8);
    assert!(remote::address("http://127.0.0.1/").is_err());
}
