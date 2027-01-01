use super::{Client, Result, parse};
use crate::model_releases::Version;
pub(super) use crate::model_releases::releases;
use std::collections::HashMap;

type ReleaseHistory = HashMap<(i32, String), Vec<(i64, Version, i32)>>;

pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let apply = parse(args, &["apply"], &[])?.contains_key("apply");
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await?;
    let mut previous = ReleaseHistory::new();
    let mut first = HashMap::new();
    let mut changed = 0;
    let skip = tx
        .prepare(
            r#"WITH RECURSIVE below(id) AS (
        SELECT id FROM "Pin" WHERE "parentId"=$1 UNION
        SELECT p.id FROM "Pin" p JOIN below b ON p."parentId"=b.id)
        SELECT ARRAY(SELECT id FROM below UNION SELECT unnest("pinDuplicateGroup"($1)))"#,
        )
        .await?;
    for row in tx
        .query(
            r#"SELECT id,title::text,"parentId","companyId",
           (extract(epoch FROM "utcStartDateTime")*1000)::bigint
           FROM "Pin" WHERE "utcDeletedDateTime" IS NULL AND "companyId" IS NOT NULL
           ORDER BY "utcStartDateTime",id"#,
            &[],
        )
        .await?
    {
        let id: i32 = row.get(0);
        let title: &str = row.get(1);
        let parent: Option<i32> = row.get(2);
        let company: i32 = row.get(3);
        let time: i64 = row.get(4);
        let models = releases(title);
        let Some((line, version)) = models.first() else {
            continue;
        };
        let key = (company, line.clone());
        if parent.is_none_or(|p| first.get(&p) == Some(&key))
            && let Some(candidates) = previous.get(&key)
        {
            let excluded: Vec<i32> = tx.query_one(&skip, &[&id]).await?.get(0);
            if let Some((_, _, next)) = candidates
                .iter()
                .filter(|(_, v, p)| v <= version && !excluded.contains(p))
                .max()
                && Some(*next) != parent
            {
                println!("{id} {title}: {parent:?} -> {next}");
                if apply {
                    tx.execute(
                        r#"UPDATE "Pin" SET "parentId"=$2 WHERE id=$1"#,
                        &[&id, next],
                    )
                    .await?;
                }
                changed += 1;
            }
        }
        first.insert(id, key);
        let mut highest = HashMap::<String, Version>::new();
        for (line, v) in models {
            let entry = highest.entry(line).or_default();
            *entry = (*entry).max(v);
        }
        for (line, v) in highest {
            previous
                .entry((company, line))
                .or_default()
                .push((time, v, id));
        }
    }
    tx.commit().await?;
    println!(
        "{changed} pins {}",
        if apply { "threaded" } else { "would change" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiers_and_versions() {
        assert_eq!(
            releases("Claude 3.5 Sonnet and Claude Opus 4.10"),
            vec![
                ("claude sonnet".into(), (3, 5)),
                ("claude opus".into(), (4, 10))
            ]
        );
        assert_eq!(
            releases("GPT‑5.3‑Codex and GPT-5.4 Thinking"),
            vec![("gpt codex".into(), (5, 3)), ("gpt".into(), (5, 4))]
        );
        assert_eq!(releases("o3 and o4-mini")[1], ("o mini".into(), (4, 0)));
        assert!(releases("Claude Code update").is_empty());
    }
    #[test]
    fn special_generations() {
        assert_eq!(releases("HappyWan"), releases("Wan 4.0"));
        assert_eq!(releases("GLM-4.5V"), releases("GLM-4.5"));
        assert_eq!(releases("Gemini 2.5 Flash-Lite")[0].0, "gemini flash-lite");
        assert_eq!(releases("DeepSeek-V3.2"), releases("DeepSeekV3.2"));
        assert_eq!(releases("GPT-4o mini")[0].0, "gpt mini");
    }
}
