use super::*;
use std::collections::BTreeSet;
#[path = "../../pages/source_wiki.rs"]
mod shared;

fn split(mut rest: &str, size: usize) -> Vec<&str> {
    let mut parts = vec![];
    rest = rest.trim();
    while !rest.is_empty() && parts.len() < 6 {
        let mut units = 0;
        let end = rest
            .char_indices()
            .find_map(|(i, c)| {
                units += c.len_utf16();
                (units > size).then_some(i)
            })
            .unwrap_or(rest.len());
        let window = &rest[..end];
        if end == rest.len() || parts.len() == 5 {
            parts.push(window);
            break;
        }
        let cut = ["\n\n", "\n", ". "]
            .into_iter()
            .find_map(|needle| {
                window
                    .rfind(needle)
                    .filter(|&i| window[..i].encode_utf16().count() >= size * 4 / 5)
            })
            .map_or(end, |i| i + 1);
        parts.push(rest[..cut].trim());
        rest = rest[cut..].trim();
    }
    parts
}
pub(crate) fn messages(url: &str, kind: &str, title: Option<&str>, body: &str) -> Vec<String> {
    let kind = match kind {
        "tweet" => "post on X",
        "youtube" => "YouTube video",
        "podcast" => "podcast episode page",
        "pdf" => "PDF document",
        _ => "web page",
    };
    let mut header = format!("Source ({kind}): {url}");
    if let Some(name) = title.filter(|s| !s.is_empty()) {
        header.push_str(&format!("\nTitle: {name}"))
    }
    let parts = split(body, 60000);
    let n = parts.len();
    parts.into_iter().enumerate().map(|(i,body)|{
let note=if n>1{format!("\n\nThis is part {} of {n} of a long source. Write the page for this part alone, and title it for what this part covers.",i+1)}else{String::new()};
format!("{header}{note}\n\n{body}")
}).collect()
}
pub(super) async fn export(db: &mut Client, args: &[String]) -> Result<()> {
    let mut iter = args.iter();
    let mut rest = vec![];
    let mut pins = BTreeSet::new();
    while let Some(a) = iter.next() {
        if a == "--pin" || a.starts_with("--pin=") {
            let pin = match a.strip_prefix("--pin=") {
                Some(v) => v,
                None => iter.next().ok_or("Expected pin id")?,
            }
            .parse::<i32>()?;
            if pin < 1 {
                return Err("Invalid pin".into());
            }
            pins.insert(pin);
        } else {
            rest.push(a.clone())
        }
    }
    let opts = parse(&rest, &["retry-failed"], &["out", "limit"])?;
    let limit = opts
        .get("limit")
        .map(|s| s.parse::<i64>())
        .transpose()?
        .unwrap_or(100000);
    if limit < 1 {
        return Err("Positive limit required".into());
    }
    let path = Path::new(opts.get("out").ok_or("Missing --out")?);
    let tx = db.transaction().await?;
    if !tx
        .query_one("SELECT pg_try_advisory_xact_lock($1)", &[&0x7a11c0de_i64])
        .await?
        .get::<_, bool>(0)
    {
        return Err("Source recovery is running".into());
    }
    let mut ids = BTreeSet::new();
    let selected = if pins.is_empty() {
        vec![None]
    } else {
        pins.into_iter().map(Some).collect()
    };
    for pin in selected {
        let data = shared::pending(&tx, limit, 0, pin, opts.contains_key("retry-failed")).await?;
        for s in data["sources"].as_array().ok_or("Missing sources")? {
            ids.insert(i32::try_from(s["id"].as_i64().ok_or("Invalid source id")?)?);
        }
    }
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(path)?;
    fs::create_dir(path.join("wikis"))?;
    fs::create_dir_all(path.join("results/wikis"))?;
    fs::write(path.join("prompts.md"), include_str!("source_prompts.md"))?;
    let mut count = 0;
    let mut missing = 0;
    for id in ids.into_iter().take(limit as usize) {
        let row = tx
            .query_one(
                r#"SELECT url,kind::text,title,text,"wikiVersion" FROM "Source" WHERE id=$1"#,
                &[&id],
            )
            .await?;
        let Some(body) = row
            .get::<_, Option<&str>>(3)
            .filter(|s| !s.trim().is_empty())
        else {
            missing += 1;
            continue;
        };
        let url: &str = row.get(0);
        let kind: &str = row.get(1);
        let parts = messages(url, kind, row.get(2), body);
        let obj = json!({"sourceId":id,"url":url,"kind":kind,"wikiVersion":row.get::<_,i32>(4),"parts":parts,"answer":format!("results/wikis/{id}.json")});
        fs::write(
            path.join(format!("wikis/{id}.json")),
            serde_json::to_vec_pretty(&obj)?,
        )?;
        count += 1;
    }
    tx.commit().await?;
    println!("{count} source jobs exported, {missing} missing cached text");
    Ok(())
}

pub(super) async fn apply(db: &mut Client, args: &[String]) -> Result<()> {
    let opts = parse(args, &["dry-run", "rewrite"], &["dir", "by"])?;
    let actor = opts
        .get("by")
        .map(String::as_str)
        .unwrap_or("process:manual-import");
    let dry = opts.contains_key("dry-run");
    let rewrite = opts.contains_key("rewrite");
    let root = Path::new(opts.get("dir").ok_or("Missing --dir")?).join("results");
    for sub in ["summaries", "contradictions"] {
        let p = root.join(sub);
        if p.exists()
            && fs::read_dir(p)?
                .any(|e| e.is_ok_and(|f| f.path().extension().is_some_and(|e| e == "json")))
        {
            return Err(
                format!("Unsupported {sub} in results, provide source pages separately").into(),
            );
        }
    }
    let mut entries = BTreeMap::new();
    for f in fs::read_dir(root.join("wikis"))? {
        let path = f?.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let v: Value = serde_json::from_reader(fs::File::open(&path)?)?;
        if v.get("unusable").is_some() {
            continue;
        }
        let id = match v.get("sourceId") {
            Some(n) => serde_json::from_value::<i32>(n.clone())?,
            None => path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("Invalid source filename")?
                .parse()?,
        };
        if entries.insert(id, v).is_some() {
            return Err(format!("Repeated source {id}").into());
        }
    }
    let tx = db.transaction().await?;
    let mut count = 0;
    for (id, data) in entries {
        let row = tx
            .query_one(
                r#"SELECT url,"urlKey","wikiVersion" FROM "Source" WHERE id=$1 FOR UPDATE"#,
                &[&id],
            )
            .await?;
        if !rewrite && row.get::<_, i32>(2) > 0 {
            continue;
        }
        let url: &str = row.get(0);
        if shared::wiki_key(url).as_deref() != Some(row.get::<_, &str>(1)) {
            return Err(format!("Source {id} has a noncanonical URL key").into());
        }
        let entry = json!({"url":url,"wiki":data,"generatedBy":actor});
        if !shared::check(&entry) {
            return Err(format!("Invalid wiki or actor for source {id}").into());
        }
        if !dry {
            let result = shared::apply(&tx, &entry, rewrite).await?;
            if result["status"] != "saved" {
                return Err(format!("Could not save source {id}: {result}").into());
            }
        }
        count += 1;
    }
    tx.commit().await?;
    println!(
        "{count} source pages {}",
        if dry { "validated" } else { "saved" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts() {
        assert_eq!(split("abcde. word", 7), ["abcde.", "word"]);
        assert_eq!(split("あ😀😀a", 3), ["あ😀", "😀a"]);
        assert_eq!(split(&"x".repeat(120), 10).len(), 6)
    }
}
