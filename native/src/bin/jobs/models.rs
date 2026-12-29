use super::{Client, Result, parse};
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};

type Version = (u32, u32);
type Release = (String, Version);

// The first release determines a pin's own line. All releases it names
// are eligible as predecessors, using the highest version of each line.
fn releases(title: &str) -> Vec<Release> {
    static RX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?x)\b(?:
        claude[-\x20](?P<reverse>[0-9]+(?:\.[0-9]+)?)[-\x20](?P<tier>opus|sonnet|haiku)\b
        |(?P<fixed>gpt-oss|command[-\x20][ar]|trinity[-\x20](?:large|mini|nano)|happy[-\x20]?wan|ministral[-\x20]?[0-9]+b)\b
        |(?P<gpt>gpt)[-\x20]?(?P<gv>[0-9]+(?:\.[0-9]+)?)o?(?P<variants>(?:[-\x20](?:mini|nano|pro|instant|thinking|codex|max|sol|turbo))*)\b
        |(?P<o>o)(?P<ov>[0-9])(?:[-\x20](?P<ot>mini|pro|preview))?\b
        |gemini[-\x20](?P<gem>[0-9]+(?:\.[0-9]+)?)(?:[-\x20](?P<gt>pro|flash-lite|flash|ultra|nano|live))?\b
        |(?P<family>claude[-\x20](?:opus|sonnet|haiku|fable|mythos)|fable|mythos|mistral[-\x20](?:small|medium|large)|solar[-\x20]pro|gpt[-\x20]image|composer|llama|grok|deepseek[-\x20]?[vr]|qwen|glm|kimi[-\x20]?k|minimax[-\x20]?m|gemma|mimo[-\x20]?v|granite|phi|step|ministral|veo|imagen|lyria|sora|wan|kling|seedance|grok[-\x20]imagine(?:[-\x20]video)?[-\x20]?v?|gemini[-\x20]omni|hailuo|runway[-\x20]gen|luma[-\x20]ray|pixverse[-\x20]?v?|skyreels[-\x20]?v?|happyhorse|nemotron|falcon|olmo|ernie|muse[-\x20]spark)[-\x20]?(?P<ver>[0-9]+(?:\.[0-9]+)?)
        |(?P<muse>muse[-\x20]spark)\b
    )").unwrap()
    });
    let text = title.to_lowercase().replace(['‐', '‑', '‒', '–'], "-");
    RX.captures_iter(&text)
        .filter_map(|c| {
            let mut line;
            let version;
            if let Some(f) = c.name("fixed") {
                let key = f.as_str().replace('-', " ");
                return Some(match key.as_str() {
                    "command r" => ("command".into(), (1, 0)),
                    "command a" => ("command".into(), (2, 0)),
                    "happywan" | "happy wan" => ("wan".into(), (4, 0)),
                    _ if key.starts_with("ministral") => ("ministral".into(), (0, 0)),
                    _ => (key, (0, 0)),
                });
            } else if c.name("muse").is_some() {
                return Some(("muse spark".into(), (0, 0)));
            } else if let Some(v) = c.name("reverse") {
                line = format!("claude {}", &c["tier"]);
                version = v.as_str();
            } else if let Some(v) = c.name("gv") {
                line = "gpt".to_owned();
                for term in c["variants"]
                    .split(['-', ' '])
                    .filter(|x| !matches!(*x, "" | "thinking" | "sol"))
                {
                    line.push(' ');
                    line.push_str(term);
                }
                version = v.as_str();
            } else if c.name("gem").is_some() || c.name("o").is_some() {
                let (base, key, tier) = if c.name("gem").is_some() {
                    ("gemini", "gem", "gt")
                } else {
                    ("o", "ov", "ot")
                };
                line = base.to_owned();
                if let Some(t) = c.name(tier) {
                    line.push(' ');
                    line.push_str(t.as_str());
                }
                version = &c[key];
            } else {
                line = c["family"].replace('-', " ").trim().to_owned();
                for base in [
                    "kimi",
                    "minimax",
                    "mimo",
                    "grok imagine",
                    "pixverse",
                    "skyreels",
                ] {
                    if line.starts_with(base) {
                        line = base.to_owned();
                        break;
                    }
                }
                if line == "deepseekv" || line == "deepseekr" {
                    line.insert(8, ' ');
                }
                if matches!(line.as_str(), "fable" | "mythos") {
                    line = format!("claude {line}");
                }
                version = &c["ver"];
            }
            let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
            Some((line, (major.parse().ok()?, minor.parse().ok()?)))
        })
        .collect()
}

pub(super) async fn run(db: &mut Client, args: &[String]) -> Result<()> {
    let apply = parse(args, &["apply"], &[])?.contains_key("apply");
    let tx = db
        .build_transaction()
        .isolation_level(tokio_postgres::IsolationLevel::Serializable)
        .start()
        .await?;
    let mut previous: HashMap<(i32, String), Vec<(i64, Version, i32)>> = HashMap::new();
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
