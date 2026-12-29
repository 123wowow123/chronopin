use super::*;
pub(super) async fn run(db: &mut Client, cmd: &str, args: &[String]) -> Result<()> {
    let companies = cmd == "companies:wiki";
    let f = if companies {
        parse(args, &["dry-run"], &["id"])?
    } else {
        parse(args, &["dry-run", "committees", "filings"], &[])?
    };
    let dry = f.contains_key("dry-run");
    let tx = db.transaction().await?;
    if companies {
        let sectors: Value = serde_json::from_str(include_str!("ticker_sectors.json"))?;
        let only = f.get("id").map(|s| s.parse::<i32>()).transpose()?;
        let rows = tx
            .query(include_str!("company_facts.sql"), &[&only, &sectors])
            .await?;
        for row in &rows {
            let id: i32 = row.get(0);
            let data = wiki::company(&row.get(1));
            if !dry {
                tx.execute(r#"INSERT INTO "CompanyWiki" ("companyId",page,sources,"wikiVersion","utcBuiltDateTime") VALUES ($1,$2,$3,1,now())
 ON CONFLICT ("companyId") DO UPDATE SET page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&id,&data["page"].as_str(),&data["sources"]]).await?;
            }
        }
        println!(
            "{} company wikis {}",
            rows.len(),
            if dry { "checked" } else { "built" }
        );
    } else {
        let about: Value = serde_json::from_str(include_str!("committee_about.json"))?;
        let both = !f.contains_key("committees") && !f.contains_key("filings");
        for (kind, field, sql) in [
            (
                "committee",
                "committees",
                include_str!("committee_facts.sql"),
            ),
            ("filing", "filings", include_str!("filing_facts.sql")),
        ] {
            if !both && !f.contains_key(field) {
                continue;
            }
            let rows = tx.query(sql, &[]).await?;
            for row in &rows {
                let key: &str = row.get(0);
                let v: Value = row.get(1);
                let data = if kind == "committee" {
                    wiki::committee(&v, &about)
                } else {
                    wiki::filing(&v)
                };
                if !dry {
                    tx.execute(r#"INSERT INTO "GovWiki" (kind,key,title,page,sources,"wikiVersion","utcBuiltDateTime") VALUES ($1,$2,left($3,300),$4,$5,1,now())
 ON CONFLICT (kind,key) DO UPDATE SET title=excluded.title,page=excluded.page,sources=excluded.sources,"wikiVersion"=1,"utcBuiltDateTime"=now()"#,&[&kind,&key,&data["title"].as_str(),&data["page"].as_str(),&data["sources"]]).await?;
                }
            }
            println!(
                "{} {kind} wikis {}",
                rows.len(),
                if dry { "checked" } else { "built" }
            );
        }
    }
    tx.commit().await?;
    Ok(())
}
pub(super) async fn users(db: &mut Client, args: &[String]) -> Result<()> {
    let mut ids = std::collections::BTreeSet::new();
    let mut dir = None;
    let mut iter = args.iter();
    while let Some(k) = iter.next() {
        match k.as_str() {
            "--user" => {
                let id = iter.next().ok_or("Missing user id")?.parse::<i32>()?;
                if id <= 0 {
                    return Err("User id must be positive".into());
                }
                ids.insert(id);
            }
            "--out" if dir.is_none() => {
                dir = Some(PathBuf::from(
                    iter.next().ok_or("Missing output directory")?,
                ))
            }
            _ => return Err(format!("Invalid option {k}").into()),
        }
    }
    let all = ids.is_empty();
    if all {
        let rows=db.query(r#"SELECT id FROM "User" u WHERE "utcDeletedDateTime" IS NULL AND (
 EXISTS(SELECT 1 FROM "PinView" WHERE viewer='u:'||u.id) OR EXISTS(SELECT 1 FROM "Favorite" f WHERE f."userId"=u.id AND f."utcDeletedDateTime" IS NULL)
 OR EXISTS(SELECT 1 FROM "Like" l WHERE l."userId"=u.id AND l."utcDeletedDateTime" IS NULL) OR EXISTS(SELECT 1 FROM "Comment" c WHERE c."userId"=u.id AND c."utcDeletedDateTime" IS NULL))"#,&[]).await?;
        for row in rows {
            ids.insert(row.get(0));
        }
    }
    let mut n = 0;
    for id in &ids {
        let tx = db.transaction().await?;
        if user_wiki::rebuild(&tx, *id).await? {
            n += 1
        }
        tx.commit().await?;
    }
    println!("{n} user wikis built");
    if let Some(path) = dir {
        use std::os::unix::fs::DirBuilderExt;
        let mut create = fs::DirBuilder::new();
        create.mode(0o700).create(&path)?;
        create.create(path.join("users"))?;
        let selected = (!all).then(|| ids.into_iter().collect::<Vec<_>>());
        let rows=db.query(r#"SELECT w."userId",u."userName"::text,w.page,w."utcBuiltDateTime"::date::text FROM "UserWiki" w JOIN "User" u ON u.id=w."userId" WHERE u."utcDeletedDateTime" IS NULL AND ($1::int[] IS NULL OR w."userId"=ANY($1)) ORDER BY w."userId""#,&[&selected]).await?;
        let mut index = String::from("# Users\n\n");
        let mut days = BTreeMap::<String, Vec<String>>::new();
        let invalid = regex::Regex::new("[^a-z0-9_-]+")?;
        for row in &rows {
            let id: i32 = row.get(0);
            let name: &str = row.get(1);
            let file = format!("{id}-{}.md", invalid.replace_all(&name.to_lowercase(), "-"));
            fs::write(path.join("users").join(&file), row.get::<_, &str>(2))?;
            index.push_str(&format!("* [@{name}]({file}) - preferences\n"));
            days.entry(row.get(3))
                .or_default()
                .push(format!("* Rebuilt [@{name}](/users/{file})\n"));
        }
        let mut log = String::from("# Update Log\n");
        for (day, lines) in days.into_iter().rev() {
            log.push_str(&format!("\n## {day}\n\n{}", lines.join("")));
        }
        fs::write(path.join("users/index.md"), index)?;
        fs::write(
            path.join("index.md"),
            format!(
                "---\nokf_version: '0.2'\n---\n\n# Chronopin users\n\n* [Users](users/) - {} private preference pages\n",
                rows.len()
            ),
        )?;
        fs::write(path.join("log.md"), log)?;
    }
    Ok(())
}
