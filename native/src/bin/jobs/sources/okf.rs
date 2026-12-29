use super::*;
const CHECKS: [&str; 7] = [
    "conformance",
    "quality",
    "orphan",
    "stale",
    "contradiction",
    "imprecise",
    "cluster",
];
fn validate(path: &str, body: &str) -> Option<&'static str> {
    let head = body
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---"))
        .map(|(head, _)| head);
    if path == "index.md" {
        if head.is_some_and(|s| s.lines().any(|l| !l.trim().starts_with("okf_version:"))) {
            return Some("Invalid root index frontmatter");
        }
    } else if path.ends_with("/index.md") || path == "log.md" {
        if head.is_some() {
            return Some("Unexpected frontmatter");
        }
    } else {
        let Some(head) = head else {
            return Some("Concept missing frontmatter");
        };
        if !head.lines().any(|l| {
            l.strip_prefix("type:")
                .is_some_and(|s| !s.trim().trim_matches('"').is_empty())
        }) {
            return Some("Concept missing type");
        }
        if !head.lines().any(|l| {
            l.strip_prefix("title:")
                .is_some_and(|s| !s.trim().trim_matches('"').is_empty())
        }) {
            return Some("Concept missing title");
        }
    }
    None
}
fn walk(root: &Path, path: &Path, files: &mut Files) -> Job<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let p = entry.path();
        if entry.file_type()?.is_dir() {
            walk(root, &p, files)?
        } else if entry.file_type()?.is_file() && p.extension().is_some_and(|s| s == "md") {
            files.insert(
                p.strip_prefix(root)?.to_string_lossy().to_string(),
                fs::read_to_string(&p)?.replace("\r\n", "\n"),
            );
        }
    }
    Ok(())
}
pub(super) fn directory(args: &[String]) -> Job<()> {
    let opts = parse(args, &[], &["dir"])?;
    let root = Path::new(opts.get("dir").ok_or("Missing --dir")?);
    let mut files = Files::new();
    walk(root, root, &mut files)?;
    let mut issues = 0;
    for (path, body) in &files {
        if let Some(msg) = validate(path, body) {
            issues += 1;
            println!("{path}: {msg}")
        }
    }
    if !files.contains_key("index.md") {
        issues += 1;
        println!("Missing index.md")
    }
    println!("{} files, {issues} errors", files.len());
    if issues > 0 {
        return Err("OKF validation errors".into());
    }
    Ok(())
}
fn merge(files: &mut Files, one: Files) {
    for (file, text) in one {
        if let Some(existing) = files.get_mut(&file) {
            if file.ends_with("/index.md") || file == "log.md" || file.starts_with("tags/") {
                for bullet in text
                    .lines()
                    .filter(|l| l.starts_with("* ") || l.starts_with("## "))
                {
                    if !existing.lines().any(|s| s == bullet) {
                        existing.push_str(&format!("\n{bullet}\n"))
                    }
                }
            }
        } else {
            files.insert(file, text);
        }
    }
}
pub(super) async fn export(db: &mut Client, args: &[String]) -> Job<()> {
    let (rest, ids) = selected(args, "--pin")?;
    let opts = parse(&rest, &[], &["out"])?;
    let out = Path::new(opts.get("out").map(String::as_str).unwrap_or("okf-bundle"));
    if out.exists() {
        return Err("Choose a new export directory".into());
    }
    let tx = db
        .build_transaction()
        .read_only(true)
        .isolation_level(tokio_postgres::IsolationLevel::RepeatableRead)
        .start()
        .await?;
    let origin = env::var("SITE_URL").unwrap_or_else(|_| "https://www.chronopin.com".into());
    let mut files = Files::new();
    let mut count = 0;
    for row in tx.query(r#"SELECT DISTINCT l."pinId" FROM "PinSource" l JOIN "Pin" p ON p.id=l."pinId" WHERE p."utcDeletedDateTime" IS NULL AND l."utcRemovedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) ORDER BY 1"#,&[&ids]).await?{
 let id:i32=row.try_get(0)?;
 let pin:V=tx.query_one(PIN,&[&id]).await?.try_get(0)?;
 let mut links=as_job(load(&tx,id).await)?;
 links.retain(|s|s["removed"]!=true);
 merge(&mut files,build(&pin,&links,&origin));count+=1;
 }
    tx.commit().await?;
    let mut index =
        format!("# Chronopin\n\n* [Pins](pins/) - {count} pins\n* [Sources](sources/)\n");
    if files.contains_key("tags/index.md") {
        index.push_str("* [Tags](tags/)\n")
    }
    files.insert(
        "index.md".into(),
        front(json!({"okf_version":"0.2"}), index),
    );
    for key in ["pins", "sources"] {
        files
            .entry(format!("{key}/index.md"))
            .or_insert_with(|| format!("# {key}\n"));
    }
    fs::create_dir(out)?;
    for (name, text) in &files {
        if !Path::new(name)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err("Invalid export path".into());
        }
        let path = out.join(name);
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?
        }
        fs::write(path, text)?;
    }
    println!("{} files written to {}", files.len(), out.display());
    Ok(())
}
fn issues(page: &V, parent: Option<&str>, findings: &mut HashSet<&'static str>) {
    let body = txt(page, "body").trim();
    if ["title", "summary", "body"]
        .iter()
        .any(|k| txt(page, k).trim().is_empty())
    {
        findings.insert("Blank title, summary or body");
    }
    if array(&page["tags"]).is_empty() {
        findings.insert("Untagged page");
    }
    if let Some(parent) = parent
        && body.len() > 40
    {
        let words = body.split_whitespace().collect::<HashSet<_>>();
        let other = parent.split_whitespace().collect::<HashSet<_>>();
        if words.intersection(&other).count() * 5 >= words.len() * 4 {
            findings.insert("Subpage repeats parent");
        }
    }
    for child in array(&page["children"]) {
        issues(child, Some(body), findings)
    }
}
struct Finding {
    pin: Option<i32>,
    source: Option<i32>,
    message: String,
    path: Option<String>,
}
impl Finding {
    fn new(pin: Option<i32>, source: Option<i32>, msg: &str) -> Self {
        Self {
            pin,
            source,
            message: msg.chars().take(2000).collect(),
            path: None,
        }
    }
}
async fn persist(
    db: &mut Client,
    check: &str,
    ids: &[i32],
    assessed: &[i32],
    list: &[Finding],
) -> Job<()> {
    let tx = db.transaction().await?;
    // A limit, failed fetch, or malformed model result must preserve unexamined findings.
    match check {
        "stale" => {
            tx.execute(r#"DELETE FROM "OkfLintFinding" WHERE "check"='stale' AND "sourceId"=ANY($1::int[])"#,&[&assessed]).await?;
        }
        "contradiction" => {
            tx.execute(r#"DELETE FROM "OkfLintFinding" WHERE "check"='contradiction' AND "pinId"=ANY($1::int[])"#,&[&assessed]).await?;
        }
        _ => {
            tx.execute(r#"DELETE FROM "OkfLintFinding" WHERE "check"=$1 AND (cardinality($2::int[])=0 OR "pinId"=ANY($2) OR "sourceId" IN (SELECT "sourceId" FROM "PinSource" WHERE "pinId"=ANY($2)))"#,&[&check,&ids]).await?;
        }
    }
    for finding in list {
        let severity = match check {
            "imprecise" => "info",
            "conformance" => "error",
            _ => "warning",
        };
        println!(
            "{} {:?} {:?}: {}",
            check, finding.pin, finding.source, finding.message
        );
        tx.execute(r#"INSERT INTO "OkfLintFinding" ("check",severity,"pinId","sourceId",message,path) VALUES ($1,$2,$3,$4,$5,$6)"#,&[&check,&severity,&finding.pin,&finding.source,&finding.message,&finding.path]).await?;
    }
    tx.commit().await?;
    Ok(())
}
pub(super) async fn lint(db: &mut Client, args: &[String]) -> Job<()> {
    let (rest, ids) = selected(args, "--pin")?;
    let (rest, mut checks) = repeated(&rest, "--check")?;
    if checks.is_empty() {
        checks = CHECKS.iter().map(|s| s.to_string()).collect()
    }
    if checks.iter().any(|s| !CHECKS.contains(&s.as_str())) {
        return Err("Unknown OKF check".into());
    }
    let opts = parse(
        &rest,
        &["viewed", "fix"],
        &["orphan-days", "recheck-days", "limit"],
    )?;
    let fix = opts.contains_key("fix");
    let limit = number(&opts, "limit", 100000)?;
    let days = i32::try_from(number(&opts, "orphan-days", 7)?)?;
    let recheck = opts
        .get("recheck-days")
        .map(|s| s.parse::<u32>())
        .transpose()?
        .map(i32::try_from)
        .transpose()?;
    let viewed = opts.contains_key("viewed");
    let model = Provider::new();
    let mut refresh = HashSet::new();
    for check in checks {
        let mut list = vec![];
        let mut assessed = vec![];
        match check.as_str() {
            "imprecise" | "cluster" => {
                let sql = if check == "imprecise" {
                    r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "allDay" AND "dateConfidence" IN ('estimated','delayed') AND to_char("utcStartDateTime",'MM-DD') IN ('01-01','12-31') AND "utcStartDateTime">now() AND (cardinality($1::int[])=0 OR id=ANY($1))"#
                } else {
                    r#"SELECT unnest(array_agg(id)) FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "allDay" AND "userId" IS NOT NULL AND to_char("utcStartDateTime",'MM-DD') NOT IN ('01-01','12-31') AND (cardinality($1::int[])=0 OR id=ANY($1)) GROUP BY "userId","utcStartDateTime"::date HAVING count(*)>=8 AND count(DISTINCT split_part(split_part("sourceUrl",'//',2),'/',1))>=4 AND count(*) FILTER(WHERE "dateConfidence"='confirmed')>=5"#
                };
                let msg = if check == "imprecise" {
                    "Year-only date, check for a more precise source"
                } else {
                    "Check the event date across this author's date cluster"
                };
                for r in db.query(sql, &[&ids]).await? {
                    list.push(Finding::new(Some(r.get(0)), None, msg))
                }
            }
            "orphan" => {
                if !ids.is_empty() {
                    continue;
                }
                for row in db.query(r#"SELECT s.id FROM "Source" s WHERE s."utcCreatedDateTime"<now()-make_interval(days=>$1) AND NOT EXISTS(SELECT FROM "PinSource" l JOIN "Pin" p ON p.id=l."pinId" WHERE l."sourceId"=s.id AND l."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL)"#,&[&days]).await?{
 let id:i32=row.get(0);
 if fix{db.execute(r#"DELETE FROM "Source" s WHERE id=$1 AND NOT EXISTS(SELECT FROM "PinSource" l JOIN "Pin" p ON p.id=l."pinId" WHERE l."sourceId"=s.id AND l."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL)"#,&[&id]).await?;}
 else{list.push(Finding::new(None,Some(id),"No active pin cites this source"))}
 }
            }
            "stale" => {
                if (!viewed && recheck.is_none()) || !online() {
                    continue;
                }
                let rows=db.query(r#"SELECT s.id,s.url,s.kind,s."textHash",s."wikiVersion",s.text,array_agg(DISTINCT p.id) FROM "Source" s JOIN "PinSource" l ON l."sourceId"=s.id JOIN "Pin" p ON p.id=l."pinId" WHERE l."utcRemovedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL AND s."wikiVersion">0 AND (cardinality($1::int[])=0 OR p.id=ANY($1)) AND (($2::int IS NOT NULL AND s."utcFetchedDateTime"<now()-make_interval(days=>$2)) OR ($3 AND EXISTS(SELECT FROM "PinView" v WHERE v."pinId"=p.id AND v."utcCreatedDateTime">s."utcFetchedDateTime"))) GROUP BY s.id ORDER BY s.id LIMIT $4"#,&[&ids,&recheck,&viewed,&i64::try_from(limit)?]).await?;
                for r in rows {
                    let sid: i32 = r.get(0);
                    let Some(text) = read_text(r.get(1), r.get(2))
                        .await
                        .filter(|s| !maintenance::blocked(s))
                    else {
                        continue;
                    };
                    assessed.push(sid);
                    if Some(hex::encode(Sha256::digest(text.as_bytes())))
                        != r.get::<_, Option<String>>(3)
                    {
                        list.push(Finding::new(None, Some(sid), "Fetched content has changed"));
                        if fix && maintenance::store(db, sid, r.get(4), &text, r.get(5)).await? {
                            refresh.extend(r.get::<_, Vec<i32>>(6))
                        }
                    }
                }
            }
            _ => {
                if check == "contradiction" && model.is_none() {
                    continue;
                }
                let mut seen = HashSet::new();
                let mut asked = 0;
                for row in db.query(r#"SELECT DISTINCT p.id FROM "Pin" p JOIN "PinSource" l ON l."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL AND l."utcRemovedDateTime" IS NULL AND (cardinality($1::int[])=0 OR p.id=ANY($1)) ORDER BY 1"#,&[&ids]).await?{
 let id:i32=row.get(0);
 let tx=db.transaction().await?;
 let pin:V=tx.query_one(PIN,&[&id]).await?.try_get(0)?;
 let mut links=as_job(load(&tx,id).await)?;tx.commit().await?;
 links.retain(|s|s["removed"]==false);
 if check=="conformance"{
 for (path,body) in build(&pin,&links,"https://www.chronopin.com"){
 if let Some(issue)=validate(&path,&body){let mut f=Finding::new(Some(id),None,issue);f.path=Some(path);list.push(f)}
 }
 continue
 }
 links.retain(|s|s["wiki"].is_object());
 if check=="contradiction"{
 if links.len()<2{assessed.push(id);continue}
 if asked<limit&&let Some(provider)=model.as_ref(){
 asked+=1;
 if let Some(answer)=provider.generate("Compare cited source wikis about this event. Report a specific factual disagreement only if supported. Return a contradiction string or null.",json!({"title":pin["title"],"sources":links.iter().map(|s|&s["wiki"]).collect::<Vec<_>>() })).await{
 match answer.get("contradiction"){
 Some(V::String(msg))=>{assessed.push(id);if !msg.trim().is_empty(){list.push(Finding::new(Some(id),None,msg));}}
 Some(V::Null)=>assessed.push(id),
 _=>{}
 }
 }
 }
 continue
 }
 if !links.is_empty()&&txt(&pin,"longFormSummary").trim().is_empty(){list.push(Finding::new(Some(id),None,"Pin has source wikis but no summary"));if fix{refresh.insert(id);}}
 for source in links{
 let sid=source["id"].as_i64().ok_or("Missing id")? as i32;
 if !seen.insert(sid){continue}
 let size:i32=db.query_one(r#"SELECT length(coalesce(text,'')) FROM "Source" WHERE id=$1"#,&[&sid]).await?.get(0);
 let mut found=HashSet::new();issues(&source["wiki"],None,&mut found);
 if size>3000&&txt(&source["wiki"],"body").trim().chars().count()<300{found.insert("Thin wiki");}
 for issue in &found{list.push(Finding::new(None,Some(sid),issue))}
 if fix&&found.iter().any(|s|*s!="Untagged page"){
 db.execute(r#"UPDATE "Source" SET status='pending',attempts=0 WHERE id=$1 AND "wikiVersion"=$2"#,&[&sid,&(source["wikiVersion"].as_i64().unwrap_or_default()as i32)]).await?;
 refresh.insert(id);
 }
 }
 }
            }
        }
        println!("{check}: {} findings", list.len());
        persist(db, &check, &ids, &assessed, &list).await?;
    }
    for id in refresh {
        maintenance::refresh(db, id, model.as_ref(), false, false, true).await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frontmatter() {
        assert!(validate("pins/p.md", "No fields").is_some());
        assert!(validate("index.md", "---\ntype: Wrong\n---").is_some());
        assert!(validate("pins/a.md", "---\ntype: Event\ntitle: Event\n---\nExample").is_none());
    }
}
