// Shared by the HTTP server and administrative CLI.
const LOAD: &str = r#"SELECT jsonb_build_object('id',s.id,'url',s.url,'role',l.role,'kind',s.kind,'title',s.title,
 'status',s.status,'attempts',s.attempts,'lastError',s."lastError",'wikiVersion',s."wikiVersion",'summarizedWikiVersion',l."summarizedWikiVersion",'removed',l."utcRemovedDateTime" IS NOT NULL,'utcBuiltDateTime',s."utcBuiltDateTime",
 'sourceModifiedDate',s."sourceModifiedDate",'generatedBy',s."generatedBy") FROM "PinSource" l JOIN "Source" s ON s.id=l."sourceId" WHERE l."pinId"=$1 ORDER BY l.role DESC,l."utcCreatedDateTime",l."sourceId""#;
const TREES: &str = r#"SELECT jsonb_build_object('id',w.id,'sourceId',w."sourceId",'parentId',w."parentId",'position',w.position,'type',w.type,'title',w.title,'summary',w.summary,'body',w.body,'tags',w.tags)
 FROM "SourceWiki" w WHERE w."sourceId"=ANY($1::int[]) ORDER BY w.position,w.id"#;
const PIN: &str = r#"SELECT jsonb_build_object('id',p.id,'title',p.title,'description',p.description,'utcStartDateTime',p."utcStartDateTime",'utcEndDateTime',p."utcEndDateTime",'allDay',p."allDay",'company',c.name,'longFormSummary',p."longFormSummary",
 'sentiment',CASE WHEN s."pinId" IS NOT NULL AND p."companyId" IS NOT NULL THEN jsonb_strip_nulls(jsonb_build_object('score',s.sentiment,'product',s.product,'text_hash',left(s."textHash",12))) END,
 'tags',coalesce((SELECT jsonb_agg(jsonb_build_object('name',t.name,'kind',t.kind) ORDER BY t.kind='award' DESC,lower(t.name)) FROM "PinTagView" t WHERE t."pinId"=p.id),'[]'::jsonb))
 FROM "Pin" p LEFT JOIN "Company" c ON c.id=p."companyId" LEFT JOIN "PinSentiment" s ON s."pinId"=p.id WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL"#;
fn array(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn txt<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn child(mut node: V, children: &mut HashMap<(i64, i64), Vec<V>>, level: u8) -> V {
    let key = (
        node["sourceId"].as_i64().unwrap_or_default(),
        node["id"].as_i64().unwrap_or_default(),
    );
    let items = if level < 32 {
        children
            .remove(&key)
            .unwrap_or_default()
            .into_iter()
            .map(|row| child(row, children, level + 1))
            .collect()
    } else {
        vec![]
    };
    node["children"] = V::Array(items);
    node
}
async fn load(tx: &Transaction<'_>, id: i32) -> Result<Vec<V>> {
    let mut links = tx
        .query(LOAD, &[&id])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| row.try_get::<_, V>(0).map_err(db_error))
        .collect::<Result<Vec<V>>>()?;
    let ids = links
        .iter()
        .filter_map(|v| v["id"].as_i64().map(|n| n as i32))
        .collect::<Vec<_>>();
    let mut roots = HashMap::new();
    let mut children = HashMap::new();
    for row in tx.query(TREES, &[&ids]).await.map_err(db_error)? {
        let node: V = row.try_get(0).map_err(db_error)?;
        let sid = node["sourceId"].as_i64().ok_or(S::SERVICE_UNAVAILABLE)?;
        if let Some(pid) = node["parentId"].as_i64() {
            children
                .entry((sid, pid))
                .or_insert_with(Vec::new)
                .push(node)
        } else {
            roots.insert(sid, node);
        }
    }
    for link in &mut links {
        timestamp(link, "utcBuiltDateTime");
        link["wiki"] = link["id"]
            .as_i64()
            .and_then(|sid| roots.remove(&sid))
            .map(|v| child(v, &mut children, 0))
            .unwrap_or_default();
    }
    Ok(links)
}
fn stale(rows: &[V]) -> bool {
    rows.iter().any(|row| {
        row["removed"] == true
            || row["wikiVersion"].as_i64().unwrap_or_default()
                > row["summarizedWikiVersion"].as_i64().unwrap_or_default()
    })
}
type Files = BTreeMap<String, String>;
fn slug(title: &str, n: usize, fallback: &str) -> String {
    let title = pin_path(1, title);
    let title = title
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .chars()
        .take(n)
        .collect::<String>();
    if title.trim_end_matches('-').is_empty() {
        fallback.to_string()
    } else {
        title.trim_end_matches('-').to_owned()
    }
}
fn bullet(title: &str, href: &str, desc: &str) -> String {
    let mut out = format!("* [{}]({href})", title.replace(['[', ']'], ""));
    if !desc.is_empty() {
        out.push_str(" - ");
        out.push_str(&desc.split_whitespace().collect::<Vec<_>>().join(" "))
    }
    out
}
fn front(fields: V, body: String) -> String {
    let mut lines = vec!["---".into()];
    if let V::Object(m) = fields {
        for (k, value) in m {
            if !value.is_null() && !value.as_array().is_some_and(Vec::is_empty) {
                lines.push(format!("{k}: {value}"))
            }
        }
    }
    format!("{}\n---\n\n{body}\n", lines.join("\n"))
}
fn link(src: &V, id: String, resource: &str) -> V {
    let mut ref_ = json!({"id":id,"resource":resource});
    if src["title"].is_string() {
        ref_["title"] = src["title"].clone()
    }
    if let Some(day) = src["sourceModifiedDate"].as_str() {
        ref_["last_modified"] = format!("{day}T00:00:00Z").into()
    }
    ref_
}
fn write_wiki(files: &mut Files, src: &V, w: &V, path: &str, parent: Option<(&str, &str)>) {
    let title = txt(w, "title");
    let mut body = String::new();
    if let Some((parent, root)) = parent {
        body.push_str(&format!("Part of [{parent}](/{root}.md).\n\n"))
    }
    body.push_str(txt(w, "body"));
    let mut index = vec![];
    for (i, page) in array(&w["children"]).iter().enumerate() {
        let name = txt(page, "title");
        let child = format!("{}-{}", i + 1, slug(name, 60, "page"));
        let sub = format!("{path}/{child}");
        let summary = txt(page, "summary");
        if index.is_empty() {
            body.push_str("\n\n# Pages\n")
        }
        body.push('\n');
        body.push_str(&bullet(name, &format!("/{sub}.md"), summary));
        index.push(bullet(name, &format!("{child}.md"), summary));
        write_wiki(files, src, page, &sub, Some((title, path)))
    }
    if !index.is_empty() {
        files.insert(
            format!("{path}/index.md"),
            format!("# {title}\n\n{}\n", index.join("\n")),
        );
    }
    let generated = src["generatedBy"]
        .as_str()
        .map(|by| json!({"by":by,"at":src["utcBuiltDateTime"]}));
    files.insert(format!("{path}.md"),front(json!({"type":w["type"],"title":title,"description":w["summary"],"resource":parent.is_none().then_some(&src["url"]),"tags":w["tags"],"generated":generated,"sources":[link(src,"link".into(),txt(src,"url"))]}),body));
}
fn markdown(raw: &str, links: &[V]) -> String {
    let mut body = raw.to_owned();
    let cite =
        Regex::new(r#"(?i)<cite\b[^>]*?\bdata-ref\s*=\s*["']([^"']+)["'][^>]*>(?:\s*</cite>)?"#)
            .unwrap();
    body = cite
        .replace_all(&body, |cap: &regex::Captures| {
            let Some(key) = wiki_key(&cap[1].replace("&amp;", "&")) else {
                return String::new();
            };
            links
                .iter()
                .find(|s| wiki_key(txt(s, "url")).as_ref() == Some(&key))
                .map(|s| format!("[^source-{}]", s["id"]))
                .unwrap_or_default()
        })
        .into_owned();
    for (html, md) in [
        ("</p>", "\n\n"),
        ("<br>", "\n"),
        ("<li>", "* "),
        ("</li>", "\n"),
        ("<strong>", "**"),
        ("</strong>", "**"),
        ("<em>", "*"),
        ("</em>", "*"),
        ("<h2>", "## "),
        ("</h2>", "\n\n"),
    ] {
        body = body.replace(html, md)
    }
    scraper::Html::parse_fragment(&body)
        .root_element()
        .text()
        .collect::<String>()
        .trim()
        .to_string()
}
fn build(pin: &V, links: &[V], origin: &str) -> Files {
    let mut files = Files::new();
    let mut pages = vec![];
    let mut logs = BTreeMap::new();
    let mut refs = vec![];
    let mut notes = vec![];
    let mut urls = vec![];
    let id = pin["id"].as_i64().unwrap_or_default() as i32;
    let title = txt(pin, "title");
    let name = format!("{id}-{}.md", slug(title, 60, "pin"));
    let summary = markdown(txt(pin, "longFormSummary"), links);
    for src in links {
        let w = &src["wiki"];
        let url = txt(src, "url");
        let label = src["title"].as_str().unwrap_or(url);
        let resource = if w.is_object() {
            let page_title = txt(w, "title");
            let file = format!("{}-{}", src["id"], slug(page_title, 60, "source"));
            let path = format!("sources/{file}");
            write_wiki(&mut files, src, w, &path, None);
            pages.push(bullet(page_title, &format!("{file}.md"), txt(w, "summary")));
            if let Some(day) = txt(src, "utcBuiltDateTime").get(0..10) {
                let verb = if src["wikiVersion"].as_i64().unwrap_or_default() > 1 {
                    format!("**Update**: Rewrote (version {})", src["wikiVersion"])
                } else {
                    "**Creation**: Wrote".into()
                };
                logs.entry(day)
                    .or_insert_with(Vec::new)
                    .push(format!("* {verb} [{page_title}](/{path}.md) from {url}"));
            }
            format!("/{path}.md")
        } else {
            url.into()
        };
        let key = format!("source-{}", src["id"]);
        if summary.contains(&format!("[^{key}]")) {
            notes.push(format!("[^{key}]: {label}"))
        }
        refs.push(link(src, key, &resource));
        let role = if src["role"] == "source" {
            "Source"
        } else {
            "Reference"
        };
        urls.push(bullet(label, &resource, &format!("{role}: {url}")));
    }
    let mut tags = BTreeMap::new();
    let mut tag_links = vec![];
    let mut labels = vec![];
    if let Some(company) = pin["company"].as_str() {
        labels.push(company.to_lowercase())
    }
    for tag in array(&pin["tags"]) {
        let label = txt(tag, "name");
        let file = format!("{}.md", slug(label, 80, "tag"));
        let kind = match txt(tag, "kind") {
            "award" => "Award",
            "nomination" => "Nomination",
            _ => "Tag",
        };
        let body = format!(
            "# Pins\n\n{}",
            bullet(title, &format!("/pins/{name}"), txt(pin, "description"))
        );
        files.insert(
            format!("tags/{file}"),
            front(
                json!({"type":kind,"title":label,"description":format!("1 pin(s) tagged {label}")}),
                body,
            ),
        );
        tags.insert(label, bullet(label, &file, "1 pin(s)"));
        tag_links.push(bullet(label, &format!("/tags/{file}"), ""));
        if !labels.contains(&label.to_lowercase()) {
            labels.push(label.to_lowercase())
        }
    }
    let mut body = vec![];
    if !summary.is_empty() {
        body.push(format!("# Summary\n\n{summary}"))
    }
    if !urls.is_empty() {
        body.push(format!("# Links\n\n{}", urls.join("\n")))
    }
    if !tags.is_empty() {
        body.push(format!("# Tags\n\n{}", tag_links.join("\n")));
        files.insert(
            "tags/index.md".into(),
            format!(
                "# Tags\n\n{}\n",
                tags.values().cloned().collect::<Vec<_>>().join("\n")
            ),
        );
    }
    if !notes.is_empty() {
        body.push(notes.join("\n"))
    }
    let resource = format!(
        "{}{}",
        origin.trim_end_matches('/'),
        pin_path(id, title)
    );
    files.insert(format!("pins/{name}"),front(json!({"type":"Event","title":title,"description":pin["description"],"resource":resource,"tags":labels,"sources":refs,"event_start":pin["utcStartDateTime"],"event_end":pin["utcEndDateTime"],"all_day":pin["allDay"],"sentiment":pin["sentiment"]}),body.join("\n\n")));
    files.insert(
        "pins/index.md".into(),
        format!(
            "# Pins\n\n{}\n",
            bullet(title, &name, txt(pin, "description"))
        ),
    );
    files.insert(
        "sources/index.md".into(),
        format!("# Sources\n\n{}\n", pages.join("\n")),
    );
    let mut index = format!(
        "# Chronopin\n\n* [Pins](pins/) - 1 event pin(s), each summarized from the wikis of the links it cites\n* [Sources](sources/) - {} link(s) - web pages, videos, posts and podcast episodes - each written up as a wiki",
        pages.len()
    );
    if !tags.is_empty() {
        index.push_str(&format!(
            "\n* [Tags](tags/) - {} tag(s), awards among them, each listing the pins that carry it",
            tags.len()
        ))
    }
    files.insert(
        "index.md".into(),
        front(json!({"okf_version":"0.2"}), index),
    );
    files.insert(
        "log.md".into(),
        format!(
            "# Update Log\n{}\n",
            logs.into_iter()
                .rev()
                .map(|(day, list)| format!("\n## {day}\n{}", list.join("\n")))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    );
    files
}
