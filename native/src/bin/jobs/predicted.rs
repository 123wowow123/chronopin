use super::*;
use regex::Regex;
use std::{collections::BTreeSet, sync::LazyLock};
use tokio_postgres::Transaction;

const PREDICTED: &str = r#"SELECT p.id,p.title::text,p."parentId",p."companyId" FROM "Pin" p
WHERE p."utcDeletedDateTime" IS NULL AND ($1 OR p."parentId" IS NULL) AND (cardinality($2::integer[])=0 OR p.id=ANY($2)) AND (
 EXISTS (SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND lower(t.name)='predicted') OR
 (p."dateConfidence"='estimated' AND (p."sourceUrl" ~* '(kalshi\.com|polymarket\.(com|us))/'
 OR EXISTS(SELECT FROM "PinReference" r WHERE r."pinId"=p.id AND r.url ~* '(kalshi\.com|polymarket\.(com|us))/'))))
ORDER BY p."utcStartDateTime",p.id"#;
const RANKED: &str = r#"SELECT p.id,p."parentId" FROM "Pin" p WHERE p.id=ANY($1::integer[]) AND p."utcDeletedDateTime" IS NULL
ORDER BY (p."parentId" IS NOT NULL AND p."parentId"<>ALL($1)) DESC,
 (SELECT count(*) FROM "Pin" c WHERE c."parentId"=p.id AND c."utcDeletedDateTime" IS NULL AND c.id<>ALL($1)) DESC,
 (SELECT count(*) FROM "Favorite" f WHERE f."pinId"=p.id) DESC,
 (SELECT count(*) FROM "PinView" v WHERE v."pinId"=p.id) DESC,
 (SELECT count(*) FROM "Like" l WHERE l."pinId"=p.id) DESC,
 p."utcCreatedDateTime",p.id"#;
const EXCLUDED: &str = r#"WITH RECURSIVE below(id) AS (
 SELECT $1::int UNION SELECT p.id FROM "Pin" p JOIN below b ON p."parentId"=b.id)
SELECT id FROM below UNION SELECT unnest("pinDuplicateGroup"($1))"#;

fn patterns(title: &str) -> Vec<Vec<String>> {
    static SUBJECTS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"claude\s+(opus|sonnet|haiku)", "claude"),
            (r"gemini\s+(flash-lite|flash|pro|ultra)", "gemini"),
            ("grok", "grok"),
            (r"deepseek.*(pro|flash|v\d+|r\d+)", "deepseek"),
            ("starship", "starship"),
            (
                r"artemis|moon\s+landing|astronauts\s+on\s+the\s+moon",
                "artemis",
            ),
            (r"nba\s+finals", "nba finals"),
            (r"stanley\s+cup", "stanley cup"),
            (r"james\s+bond", "james bond"),
            ("bundestag", "bundestag"),
            (r"india.*general\s+election", "india election"),
            ("brent", "brent"),
            ("wti", "wti"),
        ]
        .into_iter()
        .map(|(r, w)| (Regex::new(&format!("(?i){r}")).unwrap(), w))
        .collect()
    });
    let mut patterns = SUBJECTS
        .iter()
        .filter(|(r, _)| r.is_match(title))
        .map(|(_, w)| w.split(' ').map(|s| format!("%{s}%")).collect())
        .collect::<Vec<_>>();
    let words = title
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| {
            s.len() > 4
                && !matches!(
                    *s,
                    "expected"
                        | "releases"
                        | "release"
                        | "announces"
                        | "announce"
                        | "names"
                        | "crown"
                        | "decides"
                        | "picks"
                        | "files"
                        | "lands"
                        | "climbs"
                        | "weigh"
                        | "before"
                        | "through"
                        | "again"
                        | "their"
                        | "about"
                )
        })
        .take(2)
        .map(|s| format!("%{s}%"))
        .collect::<Vec<_>>();
    if words.len() == 2 {
        patterns.push(words)
    }
    patterns
}
async fn duplicates(tx: &Transaction<'_>, apply: bool) -> Result<(BTreeMap<i32, i32>, usize)> {
    let mut canon = BTreeMap::new();
    let groups=tx.query(r#"SELECT DISTINCT "pinDuplicateGroup"(d."pinId") FROM "PinDuplicate" d JOIN "Pin" a ON a.id=d."pinId" JOIN "Pin" b ON b.id=d."otherPinId" WHERE d.status='confirmed' AND a."utcDeletedDateTime" IS NULL AND b."utcDeletedDateTime" IS NULL"#,&[]).await?;
    let mut count = 0;
    for row in groups {
        let Some(group) = row.get::<_, Option<Vec<i32>>>(0) else {
            continue;
        };
        let ranked = tx.query(RANKED, &[&group]).await?;
        let Some(top) = ranked.first() else { continue };
        let primary: i32 = top.get(0);
        for p in &ranked {
            let id: i32 = p.get(0);
            canon.insert(id, primary);
            if p.get::<_, Option<i32>>(1)
                .is_some_and(|parent| id != primary || group.contains(&parent))
            {
                count += 1;
                if apply {
                    tx.execute(r#"UPDATE "Pin" SET "parentId"=NULL WHERE id=$1"#, &[&id])
                        .await?;
                }
            }
        }
        let children=tx.query(r#"SELECT id FROM "Pin" WHERE "parentId"=ANY($1::integer[]) AND "parentId"<>$2 AND id<>ALL($1) AND "utcDeletedDateTime" IS NULL"#,&[&group,&primary]).await?;
        for row in children {
            let child: i32 = row.get(0);
            if tx
                .query(EXCLUDED, &[&child])
                .await?
                .iter()
                .any(|r| r.get::<_, i32>(0) == primary)
            {
                continue;
            }
            count += 1;
            if apply {
                tx.execute(
                    r#"UPDATE "Pin" SET "parentId"=$1 WHERE id=$2"#,
                    &[&primary, &child],
                )
                .await?;
            }
        }
    }
    Ok((canon, count))
}
pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let f = parse(args, &["apply", "all"], &["ids"])?;
    let ids = f
        .get("ids")
        .map(|s| {
            s.split(',')
                .map(|v| v.trim().parse::<i32>())
                .collect::<std::result::Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await?;
    let apply = f.contains_key("apply");
    let (canonical, count) = duplicates(&tx, apply).await?;
    println!("{count} duplicate thread corrections");
    let mut changed = 0;
    for p in tx.query(PREDICTED, &[&f.contains_key("all"), &ids]).await? {
        let id: i32 = p.get(0);
        if canonical.get(&id).is_some_and(|&other| other != id) {
            continue;
        }
        let parent: Option<i32> = p.get(2);
        let best = best(&tx, id, p.get(1), p.get(3), &canonical).await?;
        if let Some(target) = best.filter(|v| Some(*v) != parent) {
            println!("{id} -> {target}");
            changed += 1;
            if apply {
                tx.execute(
                    r#"UPDATE "Pin" SET "parentId"=$1 WHERE id=$2"#,
                    &[&target, &id],
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    println!(
        "{changed} predicted pins {}",
        if apply { "threaded" } else { "would change" }
    );
    Ok(())
}
#[cfg(test)]
#[test]
fn subjects() {
    assert_eq!(
        patterns("Will India hold a general election?")[0],
        ["%india%", "%election%"]
    );
    assert_eq!(
        patterns("Expected orbital launch releases")[0],
        ["%orbital%", "%launch%"]
    );
    assert!(patterns("The next one").is_empty());
}

async fn best(
    tx: &Transaction<'_>,
    id: i32,
    title: &str,
    company: Option<i32>,
    canonical: &BTreeMap<i32, i32>,
) -> Result<Option<i32>> {
    let skip = tx
        .query(EXCLUDED, &[&id])
        .await?
        .into_iter()
        .map(|r| r.get(0))
        .collect::<BTreeSet<i32>>();
    let eligible = |candidate: i32| {
        let target = canonical.get(&candidate).copied().unwrap_or(candidate);
        (!skip.contains(&candidate) && !skip.contains(&target)).then_some(target)
    };
    let mut best = None;
    if let Some(company) = company
        && let Some((family, version)) = models::releases(title).first()
    {
        let mut matches = vec![];
        for r in tx.query(r#"SELECT c.id,c.title::text,(extract(epoch FROM c."utcStartDateTime")*1000)::bigint FROM "Pin" c JOIN "Pin" p ON p.id=$1 WHERE c."companyId"=$2 AND c."utcDeletedDateTime" IS NULL AND (c."utcStartDateTime",c.id)<(p."utcStartDateTime",p.id)"#,&[&id,&company]).await?{
if let Some(target)=eligible(r.get(0))&&let Some(v)=models::releases(r.get(1)).into_iter().filter(|(line,v)|line==family&&v<=version).map(|(_,v)|v).max(){matches.push((r.get::<_,i64>(2),v,target))}
}
        best = matches.into_iter().max().map(|(_, _, id)| id);
    }
    for words in patterns(title) {
        if best.is_some() {
            break;
        }
        best=tx.query(r#"SELECT c.id FROM "Pin" c JOIN "Pin" p ON p.id=$1 WHERE c.id<>p.id AND c."utcDeletedDateTime" IS NULL AND c."utcStartDateTime"<=p."utcStartDateTime" AND c.title ILIKE ALL($2::text[]) ORDER BY c."utcStartDateTime" DESC,c.id DESC LIMIT 5"#,&[&id,&words]).await?.iter().find_map(|r|eligible(r.get(0)));
    }

    Ok(best)
}
pub(super) async fn suggest(db: &mut Client, pins: &mut [Value]) -> Result<usize> {
    let tx = db.transaction().await?;
    let (canonical, count) = duplicates(&tx, false).await?;
    for pin in pins {
        let id = i32::try_from(pin["id"].as_i64().ok_or("Missing pin")?)?;
        let company = tx
            .query_one(r#"SELECT "companyId" FROM "Pin" WHERE id=$1"#, &[&id])
            .await?
            .get(0);
        pin["candidates"] = json!([]);
        if let Some(target) = best(
            &tx,
            id,
            pin["title"].as_str().unwrap_or_default(),
            company,
            &canonical,
        )
        .await?
        {
            let row=tx.query_one(r#"SELECT json_build_object('id',id,'title',title,'utcStartDateTime',"utcStartDateTime",'reason','prior release or matching subject') FROM "Pin" WHERE id=$1"#,&[&target]).await?;
            pin["candidates"] = json!([row.get::<_, Value>(0)]);
        }
    }
    tx.commit().await?;
    Ok(count)
}
