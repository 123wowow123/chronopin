use super::*;

fn references(profile: &Value) -> Vec<(String, bool)> {
    let mut rows = vec![];
    if let Some(id) = profile["bioguideId"].as_str().filter(|s| {
        s.len() == 7
            && s.as_bytes()[0].is_ascii_uppercase()
            && s.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    }) {
        rows.push((
            format!("https://bioguide.congress.gov/search/bio/{id}"),
            true,
        ));
    }
    for k in [
        "wikiUrl",
        "politicsSourceUrl",
        "religionSourceUrl",
        "weightSourceUrl",
        "healthSourceUrl",
        "educationSourceUrl",
    ] {
        if let Some(url) = https(&profile[k]) {
            rows.push((url.into(), k == "wikiUrl"));
        }
    }
    for group in [
        "earnings",
        "contributions",
        "properties",
        "trips",
        "matters",
        "phases",
    ] {
        for line in profile[group].as_array().into_iter().flatten() {
            for link in [&line["sourceUrl"], &line["impact"]["evidenceUrl"]] {
                if let Some(url) = https(link) {
                    rows.push((url.into(), false));
                }
            }
            if let Some(axes) = line["axes"].as_object() {
                for axis in axes.values() {
                    if let Some(url) = https(&axis["evidenceUrl"]) {
                        rows.push((url.into(), false));
                    }
                }
            }
        }
    }
    rows
}
fn source(url: &str) -> Result<(String, String, &'static str)> {
    let u = url::Url::parse(url)?;
    let host = u.host_str().unwrap_or_default().trim_start_matches("www.");
    let path = u.path().to_ascii_lowercase();
    let kind = match host {
        "youtube.com" | "youtu.be" | "m.youtube.com" | "music.youtube.com" => "youtube",
        "x.com" | "twitter.com" => "tweet",
        _ if path.ends_with(".pdf") => "pdf",
        _ if host == "podcasts.apple.com"
            || host == "open.spotify.com"
            || [".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav"]
                .iter()
                .any(|ext| path.ends_with(ext)) =>
        {
            "podcast"
        }
        _ => "web",
    };
    let key = format!(
        "{}{}{}",
        host,
        u.path().trim_end_matches('/'),
        &u[url::Position::AfterPath..url::Position::AfterQuery]
    );
    Ok((key, host.into(), kind))
}

pub(in crate::people) async fn build(tx: &Transaction<'_>, id: i32) -> Result<Value> {
    let mut p: Value = tx
        .query_one(include_str!("person_profile.sql"), &[&id])
        .await?
        .get(0);
    let old = tx
        .query(
            r#"SELECT "sourceId","utcAddedDateTime" FROM "PersonSource" WHERE "personId"=$1"#,
            &[&id],
        )
        .await?
        .into_iter()
        .map(|r| (r.get::<_, i32>(0), r.get::<_, chrono::DateTime<Utc>>(1)))
        .collect::<BTreeMap<_, _>>();
    tx.execute(r#"DELETE FROM "PersonSource" WHERE "personId"=$1"#, &[&id])
        .await?;
    let mut ids = BTreeMap::new();
    let mut refs = json!({});
    let mut basics = BTreeSet::new();
    let mut sources = vec![];
    let now = Utc::now();
    for (url, basic) in references(&p) {
        let (key, host, kind) = source(&url)?;
        let n = if let Some(n) = ids.get(&key) {
            *n
        } else {
            let n = i16::try_from(sources.len() + 1)?;
            let mut title = None;
            let mut recorded = now;
            if key.len() <= 2000 {
                let record=tx.query_one(r#"INSERT INTO "Source" ("urlKey",url,kind) VALUES($1,$2,$3)
                  ON CONFLICT ("urlKey") DO UPDATE SET "urlKey"=excluded."urlKey" RETURNING id,title"#,&[&key,&url,&kind]).await?;
                let sid: i32 = record.get(0);
                title = record.get::<_, Option<String>>(1);
                recorded = old.get(&sid).copied().unwrap_or(now);
                tx.execute(r#"INSERT INTO "PersonSource" ("personId","sourceId",ref,"utcAddedDateTime") VALUES($1,$2,$3,$4)"#,&[&id,&sid,&n,&recorded]).await?;
            }
            ids.insert(key, n);
            sources.push(json!({"ref":n,"url":url,"host":host,"title":title,"recorded":recorded.date_naive()}));
            n
        };
        if basic {
            basics.insert(n);
        }
        refs[&url] = json!(n);
    }
    p["references"] = Value::Array(sources);
    p["refs"] = refs;
    p["basics"] = json!(basics);
    p["builtAt"] = json!(now);
    p["wikiVersion"] = json!(1);
    Ok(p)
}

fn page(p: &Value) -> String {
    let mut body = String::new();
    let source = |v: &Value| {
        v.as_str()
            .and_then(|s| p["refs"][s].as_i64())
            .map(|n| format!("[^s{n}]"))
            .unwrap_or_default()
    };
    let basic = p["basics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| format!("[^s{v}]"))
        .collect::<String>();
    let title = p["name"].as_str().unwrap_or("");
    let slug = p["slug"].as_str().unwrap_or("");
    let refs=p["references"].as_array().into_iter().flatten().map(|s|json!({"id":format!("s{}",s["ref"]),"resource":s["url"],"title":s["title"].as_str().or(s["host"].as_str())})).collect::<Vec<_>>();
    body.push_str(&format!("---\ntype: Person\ntitle: {}\nresource: {}\ntags: {}\nsources: {}\ngenerated: {}\n---\n\n# {title}\n\n",p["name"],json!(format!("https://www.chronopin.com/person/{slug}")),json!(["person",p["role"]]),json!(refs),json!({"by":"chronopin-person-wiki/1","at":p["builtAt"]})));
    for (field, label) in [
        ("office", "Office"),
        ("party", "Party"),
        ("birthDate", "Born"),
        ("leftOfficeDate", "Left office"),
        ("deathDate", "Died"),
        ("inOfficeSince", "In office since"),
        ("description", "Description"),
    ] {
        if let Some(text) = p[field].as_str() {
            body.push_str(&format!("- {label}: {text}{basic}\n"));
        }
    }
    for (field, url) in [
        ("politics", "politicsSourceUrl"),
        ("religion", "religionSourceUrl"),
        ("weightKg", "weightSourceUrl"),
        ("health", "healthSourceUrl"),
        ("educationNote", "educationSourceUrl"),
    ] {
        if !p[field].is_null() && https(&p[url]).is_some() {
            body.push_str(&format!(
                "- {field}: {}{}\n",
                p[field]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| p[field].to_string()),
                source(&p[url])
            ));
        }
    }
    for (group, label, keys) in [
        (
            "earnings",
            "Earnings",
            &[
                "year",
                "label",
                "currency",
                "amount",
                "amountLow",
                "amountHigh",
                "note",
            ][..],
        ),
        (
            "contributions",
            "Contributions",
            &["date", "kind", "title", "summary", "role", "reference"][..],
        ),
        (
            "properties",
            "Property",
            &[
                "name",
                "kind",
                "location",
                "acquiredYear",
                "currency",
                "valueLow",
                "valueHigh",
                "note",
            ][..],
        ),
        (
            "trips",
            "Trips",
            &["startDate", "endDate", "destination", "kind", "note"][..],
        ),
        (
            "matters",
            "Matters",
            &[
                "filedDate",
                "resolvedDate",
                "title",
                "authority",
                "status",
                "summary",
            ][..],
        ),
        (
            "phases",
            "Phases",
            &["label", "startYear", "endYear", "summary"][..],
        ),
        (
            "researchNotes",
            "Research notes",
            &["topic", "checkedDate", "coverage", "note"][..],
        ),
    ] {
        if let Some(entries) = p[group].as_array().filter(|a| !a.is_empty()) {
            body.push_str(&format!("\n## {label}\n\n"));
            if group == "researchNotes" {
                body.push_str("These notes describe research coverage. Each factual claim needs a cited source.\n\n");
            }
            for item in entries {
                let fields = keys
                    .iter()
                    .filter_map(|&k| {
                        let v = &item[k];
                        if v.is_null() {
                            None
                        } else {
                            Some(
                                v.as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| v.to_string()),
                            )
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                body.push_str(&format!(
                    "- {fields}{}{}\n",
                    source(&item["sourceUrl"]),
                    source(&item["impact"]["evidenceUrl"])
                ));
            }
        }
    }
    if let Some(refs) = p["references"].as_array().filter(|a| !a.is_empty()) {
        body.push_str("\n## Sources\n\n");
        for item in refs {
            body.push_str(&format!(
                "[^s{}]: {}. {}\n",
                item["ref"],
                item["title"]
                    .as_str()
                    .or(item["host"].as_str())
                    .unwrap_or(""),
                item["url"].as_str().unwrap_or("")
            ));
        }
    }
    body
}
pub(crate) async fn rebuild(tx: &Transaction<'_>, id: i32) -> Result<()> {
    let profile = build(tx, id).await?;
    tx.execute(r#"INSERT INTO "PersonWiki" ("personId",profile,page,"wikiVersion","utcBuiltDateTime") VALUES($1,$2,$3,1,now())
    ON CONFLICT ("personId") DO UPDATE SET profile=excluded.profile,page=excluded.page,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&id,&profile,&page(&profile)]).await?;
    Ok(())
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["all", "dry-run"], &["id", "out"])?;
    let only = f.get("id").map(|s| s.parse::<i32>()).transpose()?;
    let tx = db.transaction().await?;
    let rows=tx.query(r#"SELECT p.id FROM "Person" p WHERE ($1::int IS NULL OR p.id=$1)
        AND ($2 OR $1 IS NOT NULL OR NOT EXISTS(SELECT FROM "PersonWiki" WHERE "personId"=p.id)) ORDER BY p.id"#,&[&only,&f.contains_key("all")]).await?;
    println!("{} wiki(s) to compile", rows.len());
    if f.contains_key("dry-run") {
        return Ok(());
    }
    for r in rows {
        rebuild(&tx, r.get(0)).await?;
    }
    tx.commit().await?;
    if let Some(path) = f.get("out") {
        let root = Path::new(path);
        let dir = root.join("people");
        fs::create_dir_all(&dir)?;
        let mut index = String::from("# People\n\n");
        let mut log = String::from("# Update Log\n");
        let mut previous = String::new();
        for row in db.query(r#"SELECT p.slug,p.name::text,p.role,w.page,w."utcBuiltDateTime"::date::text FROM "PersonWiki" w
          JOIN "Person" p ON p.id=w."personId" WHERE ($1::int IS NULL OR p.id=$1) ORDER BY 5 DESC,p.slug"#,&[&only]).await?{
            let slug:&str=row.get(0);
            if slug.contains(['/', '\\'])||slug.starts_with('.')||slug.is_empty(){return Err("Invalid wiki slug".into());}
            let name:&str=row.get(1);let date:&str=row.get(4);
            fs::write(dir.join(format!("{slug}.md")),row.get::<_,&str>(3))?;
            index.push_str(&format!("* [{name}]({slug}.md) - {}\n",row.get::<_,&str>(2)));
            if date!=previous{previous=date.to_string();log.push_str(&format!("\n## {date}\n"));}
            log.push_str(&format!("* **Update**: Rebuilt [{name}](/people/{slug}.md)\n"));
        }
        fs::write(dir.join("index.md"), index)?;
        fs::write(
            root.join("index.md"),
            "---\nokf_version: '0.2'\n---\n\n# Chronopin people\n\n* [People](people/)\n",
        )?;
        fs::write(root.join("log.md"), log)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_source_keys() {
        assert_eq!(
            source("https://www.Example.org/path/#fragment").unwrap().0,
            "example.org/path"
        );
        assert_eq!(source("https://example.org/f.pdf?part=1").unwrap().2, "pdf");
    }
}
