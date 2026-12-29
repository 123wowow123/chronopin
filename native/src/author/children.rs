use super::*;
use std::collections::{HashMap, HashSet};
fn names(v: &V) -> Vec<String> {
    let input = match v {
        V::String(s) => s.split([',', '\n']).collect(),
        V::Array(a) => a
            .iter()
            .filter_map(|item| item.as_str().or_else(|| item["name"].as_str()))
            .collect::<Vec<_>>(),
        _ => vec![],
    };
    let mut seen = HashSet::new();
    input
        .into_iter()
        .map(|s| {
            let raw = s
                .replace(['"', '“', '”', '„', '‟', '″'], "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let name = raw
                .trim_start_matches('#')
                .trim_end_matches([',', ';'])
                .trim()
                .chars()
                .take(80)
                .collect::<String>();
            match name.to_lowercase().as_str() {
                "data center" | "data centers" | "data centre" | "data centres" | "datacenter"
                | "datacenters" => "Data Centers".into(),
                "unitedstates" => "United States".into(),
                "spinoff" | "spin-off" => "Spin-off".into(),
                _ => name,
            }
        })
        .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase()))
        .take(20)
        .collect()
}
fn category(s: &str) -> Option<&'static str> {
    include_str!("categories.txt")
        .lines()
        .find(|c| c.eq_ignore_ascii_case(s))
}
fn kind(s: &str) -> Option<&'static str> {
    static AWARD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(awards?|prize|prix|oscars?|emmys?|grammys?|tonys?|golden globes?|baftas?|annies?|razzies?|medal|trophy|laureates?|film festival|award festival)\b").unwrap()
    });
    if include_str!("reserved.txt")
        .lines()
        .any(|r| r.eq_ignore_ascii_case(s))
    {
        None
    } else if category(s).is_some() {
        Some("category")
    } else if s.to_lowercase().ends_with(" nominee") {
        Some("nomination")
    } else if AWARD.is_match(s) {
        Some("award")
    } else {
        Some("topic")
    }
}
pub(super) async fn write(
    tx: &Transaction<'_>,
    id: i32,
    editor: i32,
    owner: i32,
    v: &V,
) -> Result<()> {
    let tags = names(&v["tags"]);
    let explicit = v
        .get("categories")
        .or_else(|| v.get("category"))
        .filter(|x| !x.is_null());
    let mut categories = explicit.map(names).unwrap_or_default();
    categories.extend(tags.iter().filter(|s| category(s).is_some()).cloned());
    for (is_category, items) in [(true, &categories), (false, &tags)] {
        if (is_category && explicit.is_none() && categories.is_empty())
            || (!is_category && v["tags"].is_null())
        {
            continue;
        }
        tx.execute(
            r#"DELETE FROM "PinTag" WHERE "pinId"=$1 AND source='user' AND (kind='category')=$2"#,
            &[&id, &is_category],
        )
        .await
        .map_err(db_error)?;
        for name in items {
            let Some(k) = kind(name) else { continue };
            if (k == "category") != is_category {
                continue;
            }
            let label = category(name).unwrap_or(name);
            tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) VALUES ($1,$2::text::citext,$3,'user') ON CONFLICT ("pinId",name) DO NOTHING"#,&[&id,&label,&k]).await.map_err(write_error)?;
        }
    }
    if let Some(refs) = v.get("references").filter(|r| !r.is_null()) {
        references(tx, id, editor, owner, refs.as_array().ok_or(BAD)?, true).await?;
    }
    if let Some(ratings) = v.get("ratings").filter(|r| !r.is_null()) {
        tx.execute(r#"DELETE FROM "PinRating" WHERE "pinId"=$1"#, &[&id])
            .await
            .map_err(db_error)?;
        for rating in ratings.as_array().ok_or(BAD)? {
            let src = rating["source"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(BAD)?;
            let score = rating["score"].as_f64().ok_or(BAD)?;
            let max = rating["scoreMax"].as_f64().ok_or(BAD)?;
            let url = rating["url"].as_str();
            if max <= 0. || score < 0. || score > max || url.is_some_and(|s| !http(s)) {
                return Err(BAD);
            }
            tx.execute(r#"INSERT INTO "PinRating" ("pinId",source,score,"scoreMax",url) VALUES ($1,$2,$3::float8,$4::float8,$5)"#,&[&id,&src,&score,&max,&url]).await.map_err(write_error)?;
        }
    }
    Ok(())
}
pub(super) async fn references(
    tx: &Transaction<'_>,
    id: i32,
    editor: i32,
    owner: i32,
    refs: &[V],
    replace: bool,
) -> Result<usize> {
    let old: HashMap<String, i32> = tx
        .query(
            r#"SELECT url,"addedByUserId" FROM "PinReference" WHERE "pinId"=$1"#,
            &[&id],
        )
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| (r.get(0), r.get::<_, Option<i32>>(1).unwrap_or(owner)))
        .collect();
    if replace {
        tx.execute(r#"DELETE FROM "PinReference" WHERE "pinId"=$1"#, &[&id])
            .await
            .map_err(db_error)?;
    }
    let mut seen = HashSet::new();
    let mut added = 0;
    for item in refs {
        let url = item["url"].as_str().filter(|s| http(s)).ok_or(BAD)?;
        let confidence = item["confidence"]
            .as_i64()
            .filter(|n| (0..=100).contains(n))
            .ok_or(BAD)? as i16;
        if !seen.insert(url) || (!replace && old.contains_key(url)) {
            continue;
        }
        let date = |k: &str| -> Result<Option<chrono::NaiveDate>> {
            if item[k].is_null() || item[k] == "" {
                return Ok(None);
            }
            let s = item[k].as_str().ok_or(BAD)?;
            Ok(Some(
                s.parse::<chrono::NaiveDate>()
                    .ok()
                    .filter(|d| d.to_string() == s)
                    .ok_or(BAD)?,
            ))
        };
        let (start, end, published) =
            (date("startDate")?, date("endDate")?, date("publishedDate")?);
        if start.zip(end).is_some_and(|(a, b)| a > b) {
            return Err(BAD);
        }
        let by = old.get(url).copied().unwrap_or(editor);
        let title = item["title"].as_str();
        let reason = item["reasoning"].as_str();
        if title.is_some_and(|s| s.chars().count() > 1024)
            || reason.is_some_and(|s| s.chars().count() > 2000)
        {
            return Err(BAD);
        }
        tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning,"startDate","endDate","publishedDate","addedByUserId") VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"#,&[&id,&url,&title,&confidence,&reason,&start,&end,&published,&by]).await.map_err(write_error)?;
        added += 1;
    }
    Ok(added)
}
#[test]
fn tag_rules() {
    assert_eq!(
        names(&json!([" #AI", "ai", "data centre", "UnitedStates"])),
        vec!["AI", "Data Centers", "United States"]
    );
    assert_eq!(kind("Estimated"), None);
    assert_eq!(kind("AI"), Some("category"));
}
