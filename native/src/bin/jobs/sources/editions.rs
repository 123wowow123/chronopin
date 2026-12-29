use super::*;
use crate::remote_admin::Admin;

fn drafts(paths: &[String]) -> Job<Vec<PathBuf>> {
    let mut files = vec![];
    for raw in paths {
        let p = Path::new(raw);
        if p.is_symlink() {
            return Err("Refusing a symlink draft path".into());
        }
        if p.is_dir() {
            for r in fs::read_dir(p)? {
                let r = r?;
                if r.file_type()?.is_file() && r.path().extension().is_some_and(|s| s == "json") {
                    files.push(r.path())
                }
            }
        } else {
            files.push(p.to_owned())
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}
fn links(draft: &V) -> Vec<V> {
    let mut seen = HashSet::new();
    std::iter::once(&draft["sourceUrl"])
        .chain(array(&draft["references"]).iter().map(|r| &r["url"]))
        .filter_map(|v| {
            let url = v.as_str()?.trim();
            let key = wiki_key(url)?;
            seen.insert(key)
                .then(|| json!({"url":url,"kind":kind(url)}))
        })
        .collect()
}
fn read(path: &Path) -> Job<V> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn write(path: &Path, value: &V) -> Job<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}
fn answers(dir: &Path, by: &str) -> Job<Vec<V>> {
    let index = read(&dir.join("index.json"))?;
    let mut out = vec![];
    for (key, row) in index.as_object().ok_or("Expected a link index")? {
        let n = key.parse::<u32>()?;
        let answer = dir.join(format!("results/wikis/{n}.json"));
        if !answer.try_exists()? {
            continue;
        }
        let wiki = read(&answer)?;
        if wiki.get("unusable").is_some() {
            continue;
        }
        let mut data = json!({"url":row["url"],"kind":row["kind"],"wiki":wiki,"generatedBy":by});
        let file = dir.join(format!("text/{n}.json"));
        if file.try_exists()? {
            let record = read(&file)?;
            for field in ["title", "text"] {
                if record[field].is_string() {
                    data[field] = record[field].clone()
                }
            }
        }
        if !shared::check(&data) {
            return Err(format!("Invalid wiki schema or actor for result {n}").into());
        }
        out.push(data)
    }
    Ok(out)
}
fn admin(root: &Path, opts: &BTreeMap<String, String>) -> Job<Admin> {
    let base = opts
        .get("base")
        .cloned()
        .or_else(|| env::var("CHRONOPIN_URL").ok())
        .ok_or("Specify --base or CHRONOPIN_URL")?;
    let token = if base.trim_end_matches('/') == "https://www.chronopin.com"
        && env::var_os("CHRONOPIN_ADMIN_TOKEN").is_none()
    {
        fs::read_to_string(root.join(".scrape/admin.token"))
            .ok()
            .map(|s| s.trim().to_owned())
    } else {
        None
    };
    Admin::new(&base, token)
}
pub(super) async fn run(root: &Path, args: &[String]) -> Job<()> {
    let (mode, args) = args
        .split_first()
        .ok_or("Specify export, attach, or push")?;
    let (rest, paths) = repeated(args, "--drafts")?;
    let (rest, pins) = selected(&rest, "--pin")?;
    let opts = parse(
        &rest,
        &["pending", "rewrite", "dry-run"],
        &["out", "dir", "by", "base", "limit", "links"],
    )?;
    let dry = opts.contains_key("dry-run");
    if mode == "export" {
        let limit = number(&opts, "limit", 1000)?;
        let out = Path::new(opts.get("out").ok_or("Missing --out")?);
        let mut records = vec![];
        if opts.contains_key("pending") {
            let remote = admin(root, &opts)?;
            let pins = if pins.is_empty() {
                vec![None]
            } else {
                pins.into_iter().map(Some).collect()
            };
            for pin in pins {
                let mut offset = 0;
                while records.len() < limit {
                    let suffix = pin.map(|n| format!("&pinId={n}")).unwrap_or_default();
                    let page = remote
                        .call(
                            "GET",
                            &format!("/api/admin/source-wikis?limit=200&offset={offset}{suffix}"),
                            None,
                        )
                        .await?;
                    if array(&page["sources"]).is_empty() {
                        break;
                    }
                    records.extend_from_slice(array(&page["sources"]));
                    offset += 200;
                    if offset >= page["total"].as_u64().unwrap_or_default() {
                        break;
                    }
                }
            }
        } else if let Some(file) = opts.get("links") {
            let text = fs::read_to_string(file)?;
            records = if text.trim().starts_with('[') {
                serde_json::from_str(&text)?
            } else {
                text.lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(V::from)
                    .collect()
            };
        } else if !paths.is_empty() {
            for file in drafts(&paths)? {
                records.extend(links(&read(&file)?))
            }
        } else {
            return Err("Expected --pending, --drafts or --links".into());
        }
        let mut seen = HashSet::new();
        let mut index = json!({});
        if !dry {
            fs::create_dir(out)?;
            for folder in ["text", "wikis", "results/wikis", "blocked"] {
                fs::create_dir_all(out.join(folder))?
            }
            fs::write(out.join("prompts.md"), include_str!("../source_prompts.md"))?;
        }
        for item in records {
            if seen.len() >= limit {
                break;
            }
            let url = item.as_str().unwrap_or(txt(&item, "url")).trim();
            let Some(key) = wiki_key(url) else {
                return Err("Expected a public HTTP(S) URL".into());
            };
            if !seen.insert(key) || dry {
                continue;
            }
            let n = seen.len();
            let typ = item["kind"].as_str().unwrap_or_else(|| kind(url));
            index[n.to_string()] =
                json!({"url":url,"kind":typ,"title":item["title"],"pinIds":item["pinIds"]});
            let text = if let Some(t) = item["text"].as_str().filter(|s| !s.trim().is_empty()) {
                Some(t.to_owned())
            } else {
                read_text(url, typ).await
            };
            if let Some(text) = text {
                let parts = crate::source_cli::messages(url, typ, item["title"].as_str(), &text);
                write(
                    &out.join(format!("text/{n}.json")),
                    &json!({"url":url,"title":item["title"],"text":text}),
                )?;
                write(
                    &out.join(format!("wikis/{n}.json")),
                    &json!({"n":n,"url":url,"kind":typ,"parts":parts,"answer":format!("results/wikis/{n}.json")}),
                )?;
            } else {
                fs::write(
                    out.join(format!("blocked/{n}.txt")),
                    format!("{url}\nNo readable text\n"),
                )?
            }
        }
        if !dry {
            write(&out.join("index.json"), &index)?
        }
        println!("{} unique links", seen.len());
        return Ok(());
    }
    let dir = Path::new(opts.get("dir").ok_or("Missing --dir")?);
    let rows = answers(
        dir,
        opts.get("by")
            .map(String::as_str)
            .unwrap_or("process:manual-import"),
    )?;
    match mode.as_str() {
        "attach" => {
            if paths.is_empty() {
                return Err("Expected --drafts".into());
            }
            for file in drafts(&paths)? {
                let mut draft = read(&file)?;
                if !draft.is_object() {
                    return Err("Invalid draft".into());
                }
                let keys = links(&draft)
                    .iter()
                    .filter_map(|v| wiki_key(txt(v, "url")))
                    .collect::<HashSet<_>>();
                let matched = rows
                    .iter()
                    .filter(|v| wiki_key(txt(v, "url")).is_some_and(|s| keys.contains(&s)))
                    .collect::<Vec<_>>();
                if matched.len() > 25 {
                    return Err("Maximum of 25 wikis per draft".into());
                }
                println!("{}: {} matches", file.display(), matched.len());
                if !dry && !matched.is_empty() {
                    draft["sourceWikis"] = json!(matched);
                    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
                    let mut handle = fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .open(&tmp)?;
                    fs::set_permissions(&tmp, fs::metadata(&file)?.permissions())?;
                    serde_json::to_writer_pretty(&mut handle, &draft)?;
                    handle.sync_all()?;
                    fs::rename(tmp, file)?;
                }
            }
        }
        "push" => {
            println!("{} validated wiki answers", rows.len());
            if !dry && !rows.is_empty() {
                let remote = admin(root, &opts)?;
                for (i, batch) in rows.chunks(25).enumerate() {
                    if i > 0 {
                        tokio::time::sleep(Duration::from_secs(15)).await
                    }
                    let body = json!({"wikis":batch,"rewrite":opts.contains_key("rewrite")});
                    let response = remote
                        .call("POST", "/api/admin/source-wikis", Some(&body))
                        .await?;
                    for result in array(&response["results"]) {
                        println!("{}: {}", txt(result, "url"), txt(result, "status"))
                    }
                }
            }
        }
        _ => return Err("Unknown wiki:prod operation".into()),
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_citations_deduplicate() {
        let draft = json!({"sourceUrl":"https://www.example.invalid/a","references":[{"url":"https://example.invalid/a#old"},{"url":"https://example.invalid/b.pdf"}]});
        let links = links(&draft);
        assert_eq!(links.len(), 2);
        assert_eq!(links[1]["kind"], "pdf")
    }
}
