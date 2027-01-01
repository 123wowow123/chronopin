use super::*;
use crate::source_wiki::{apply as apply_wiki, wiki_key};
use crate::sources::sync_tx;
fn entry(rows: &[&V], url: &str) -> Option<V> {
    let first = rows.first()?;
    let mut body = vec![];
    for r in rows {
        let line = txt(r, "summary");
        if !line.is_empty() && !body.contains(&line) {
            body.push(line)
        }
    }
    if body.is_empty() || txt(first, "title").is_empty() {
        return None;
    }
    Some(
        json!({"url":url,"generatedBy":"process:datacenter-research","wiki":{"title":first["title"],"summary":body[0],"body":body.join("\n\n"),"tags":first["tags"].as_array().cloned().unwrap_or_default()}}),
    )
}
pub(super) async fn run(
    tx: &Transaction<'_>,
    root: &Path,
    f: &Flags,
    selected: &[i32],
    apply: bool,
) -> Result<Vec<V>> {
    let docs = facilities::snapshot(root, f)?;
    let mut backed = BTreeMap::<String, Vec<&V>>::new();
    for r in &docs {
        for w in items(&r["backingWikis"]) {
            if let Some(k) = wiki_key(txt(w, "url")) {
                backed.entry(k).or_default().push(w)
            }
        }
    }
    let pins=tx.query(r#"SELECT p.id,p.title,p."sourceUrl",ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id ORDER BY r.id)
 FROM "Pin" p JOIN "PinDatacenter" d ON d."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) ORDER BY p.id"#,&[&selected]).await?;
    let mut links = BTreeMap::<String, String>::new();
    for p in pins {
        let id: i32 = p.get(0);
        if apply {
            sync_tx(tx, id)
                .await
                .map_err(|s| format!("Unable to sync pin {id} ({s})"))?
        }
        for url in p
            .get::<_, Option<String>>(2)
            .into_iter()
            .chain(p.get::<_, Vec<String>>(3))
        {
            if let Some(k) = wiki_key(&url) {
                links.entry(k).or_insert(url);
            }
        }
    }
    let mut out = vec![];
    for (key, url) in links {
        let Some(rows) = backed.get(&key) else {
            continue;
        };
        if tx.query_opt(r#"SELECT id FROM "Source" WHERE "urlKey"=$1 AND status='ready' AND "wikiVersion">0"#,&[&key]).await?.is_some(){continue}
        let Some(v) = entry(rows, &url) else { continue };
        if apply {
            let status = apply_wiki(tx, &v, false).await?;
            if status["status"] == "error" {
                return Err(format!("Invalid wiki {url}").into());
            }
            if status["status"] != "saved" {
                continue;
            }
        }
        out.push(v)
    }
    Ok(out)
}
#[test]
fn conservative_wikis() {
    let v = json!({"title":"Example","summary":"Published capacity","tags":["power"]});
    let url = "https://example.invalid";
    assert_eq!(
        entry(&[&v, &v], url).unwrap()["wiki"]["body"],
        "Published capacity"
    );
    assert!(entry(&[&json!({"title":"No evidence"})], url).is_none());
}
