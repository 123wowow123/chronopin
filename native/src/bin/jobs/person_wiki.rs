use super::*;
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(
        args,
        &["all", "sources", "dry-run"],
        &["id", "out", "limit"],
    )?;
    let limit = f
        .get("limit")
        .map(|v| v.parse::<u32>())
        .transpose()?
        .unwrap_or(100000) as i64;
    let only = f.get("id").map(|s| s.parse::<i32>()).transpose()?;
    let tx = db.transaction().await?;
    let rows=tx.query(r#"SELECT p.id FROM "Person" p WHERE ($1::int IS NULL OR p.id=$1)
        AND ($2 OR $1 IS NOT NULL OR NOT EXISTS(SELECT FROM "PersonWiki" WHERE "personId"=p.id)) ORDER BY p.id"#,&[&only,&f.contains_key("all")]).await?;
    println!("{} wiki(s) to compile", rows.len());
    let dry = f.contains_key("dry-run");
    if !dry {
        for r in rows {
            rebuild(&tx, r.get(0)).await?;
        }
    }
    tx.commit().await?;
    if f.contains_key("sources") && crate::sources::person_links::ingest(db, limit, dry).await? {
        let tx = db.transaction().await?;
        for row in tx
            .query(r#"SELECT id FROM "Person" ORDER BY id"#, &[])
            .await?
        {
            rebuild(&tx, row.get(0)).await?;
        }
        tx.commit().await?;
    }
    if dry {
        return Ok(());
    }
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
