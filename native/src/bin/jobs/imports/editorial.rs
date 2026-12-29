use super::*;
use regex::Regex;
use std::sync::LazyLock;
fn preserve(old: &str, current: &str, credits: bool, catalog: bool) -> String {
    static BULLETS: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?s)<li>.*?</li>").unwrap());
    let mut out = current.to_owned();
    if credits
        && !out.contains("redit:")
        && let Some(prefix) = out.trim_end().strip_suffix("</ul>")
    {
        let bullets = BULLETS
            .find_iter(old)
            .map(|m| m.as_str())
            .filter(|s| s.contains("redit:"))
            .collect::<String>();
        if !bullets.is_empty() {
            out = format!("{prefix}{bullets}</ul>")
        }
    }
    if catalog
        && old.contains("series catalog")
        && !out.contains("series catalog")
        && let Some(idx) = old.find("Part of the")
    {
        out.push_str("\n\n");
        out.push_str(&old[idx..]);
    }
    out
}
fn cited(summary: &str) -> BTreeSet<String> {
    let doc = scraper::Html::parse_fragment(summary);
    doc.select(&scraper::Selector::parse("[data-ref]").unwrap())
        .filter_map(|e| e.value().attr("data-ref").map(str::to_owned))
        .collect()
}
fn additions(
    summary: &str,
    source: Option<&str>,
    existing: &[String],
    draft: &Value,
) -> Result<Vec<Value>> {
    let refs = cited(summary);
    let mut known: BTreeSet<_> = existing.iter().cloned().collect();
    if let Some(url) = source.filter(|u| !u.is_empty()) {
        known.insert(url.into());
    }
    let mut candidates = draft["addReferences"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    candidates.sort_by_key(|v| {
        std::cmp::Reverse((
            refs.contains(v["url"].as_str().unwrap_or("")),
            v["confidence"].as_i64().unwrap_or(0),
        ))
    });
    let mut out = vec![];
    for v in candidates {
        if out.len() + existing.len() >= 5 {
            break;
        }
        let url = v["url"].as_str().ok_or("Missing URL")?;
        if !known.insert(url.into()) {
            continue;
        }
        if !url::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.username().is_empty()
                && u.password().is_none()
                && u.host_str().is_some()
        }) || !v["confidence"]
            .as_i64()
            .is_some_and(|n| (0..=100).contains(&n))
        {
            return Err("Invalid reference".into());
        }
        out.push(v);
    }
    if !refs.is_subset(&known) {
        return Err("Summary cites an unknown URL".into());
    }
    if known.len() < 3
        || scraper::Html::parse_fragment(summary)
            .root_element()
            .text()
            .map(|s| s.chars().count())
            .sum::<usize>()
            < 900
    {
        return Err("Need 3 sources and 900 characters".into());
    }
    Ok(out)
}
pub(super) async fn edit(tx: &Transaction<'_>, cmd: &str, f: &Flags) -> Result<u64> {
    let file = read(Path::new(f.get("file").ok_or("Expected --file")?))?;
    let ids = f
        .get("ids")
        .ok_or("Expected --ids")?
        .split(',')
        .map(|s| s.trim().parse::<i32>())
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let rows: Vec<_> = if let Some(a) = file.as_array().or_else(|| file["pins"].as_array()) {
        a.iter().collect()
    } else {
        file.as_object()
            .ok_or("Invalid archive")?
            .values()
            .collect()
    };
    let mut count = 0;
    for v in rows {
        let n = id(&v["id"])?;
        if !ids.contains(&n) || v["skip"] == true {
            continue;
        }
        let row=tx.query_one(r#"SELECT p.title,p."sourceUrl",coalesce(p."longFormSummary",''),ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id) FROM "Pin" p WHERE id=$1 AND "utcDeletedDateTime" IS NULL FOR UPDATE"#,&[&n]).await?;
        let old: &str = row.get(2);
        let text = v["longFormSummary"].as_str().ok_or("Missing summary")?;
        let mut description = None;
        let summary = if cmd == "jobs:thin-drafts" {
            let next = preserve(old, text, true, true);
            let adds = additions(&next, row.get(1), &row.get::<_, Vec<String>>(3), v)
                .map_err(|e| format!("Pin {n}: {e}"))?;
            for entry in adds {
                tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning,"publishedDate") SELECT $1,url,title,confidence,reasoning,"publishedDate" FROM jsonb_populate_record(NULL::"PinReference",$2)"#,&[&n,&entry]).await?;
            }
            description = v["description"].as_str().filter(|s| !s.trim().is_empty());
            next
        } else {
            let catalog = cmd == "jobs:restore-series";
            if catalog
                && (v["title"] != row.get::<_, &str>(0)
                    || !text.contains("Nintendo series catalog"))
            {
                continue;
            }
            preserve(text, old, !catalog, catalog)
        };
        count+=tx.execute(r#"UPDATE "Pin" SET "longFormSummary"=$2,description=coalesce($3,description),"utcUpdatedDateTime"=now() WHERE id=$1 AND ("longFormSummary" IS DISTINCT FROM $2 OR ($3::text IS NOT NULL AND description IS DISTINCT FROM $3))"#,&[&n,&summary,&description]).await?;
    }
    Ok(count)
}
pub(super) async fn audit(db: &Client) -> Result<Value> {
    let mut tables = vec![];
    for table in [
        "PinTaste",
        "PinCarPerf",
        "PinGasCarPerf",
        "PinAircraftPerf",
        "PinLlmPerf",
        "PinVideoPerf",
        "PinHotel",
        "PinDining",
        "PinCriticReview",
    ] {
        let rows=db.query(&format!(r#"SELECT t."pinId",p.title,p."sourceUrl",t.reviews FROM "{table}" t JOIN "Pin" p ON p.id=t."pinId" WHERE p."utcDeletedDateTime" IS NULL ORDER BY t."pinId""#),&[]).await?;
        let min = if table == "PinTaste" { 1 } else { 3 };
        let (mut below, mut total, mut unscored) = (0, 0, 0);
        let mut three = vec![];
        let mut undated = vec![];
        for row in &rows {
            let pin: i32 = row.get(0);
            let title: &str = row.get(1);
            let reviews: Value = row.get::<_, Option<Value>>(3).unwrap_or(json!([]));
            let list = reviews.as_array().ok_or("Invalid reviews")?;
            total += list.len();
            if list.len() < min {
                below += 1
            }
            if list.len() < 3 {
                three.push(json!({"pinId":pin,"title":title,"sourceUrl":row.get::<_,Option<&str>>(2),"reviews":list}))
            }
            for v in list {
                if v["publishedDate"].as_str().is_none_or(str::is_empty) {
                    undated.push(json!({"pinId":pin,"title":title,"review":v}))
                } else if v["quote"].as_str().is_some_and(|s| !s.is_empty())
                    && v["sentiment"].is_null()
                {
                    unscored += 1
                }
            }
        }
        tables.push(json!({"table":table,"pins":rows.len(),"reviews":total,"minimum":min,"belowMinimum":below,"belowThree":three,"undated":undated,"unscored":unscored}));
    }
    let candidates=db.query(r#"SELECT row_to_json(c) FROM (SELECT p.id,p.title,p."sourceUrl",p."utcStartDateTime",ARRAY(SELECT t.name FROM "PinTag" t WHERE t."pinId"=p.id AND t.kind='category') AS categories FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND p."utcStartDateTime"<=now() AND EXISTS (SELECT 1 FROM "PinTag" t WHERE t."pinId"=p.id AND t.name IN ('Movie','TV','Music','Computing','Fashion','Gaming')) AND NOT EXISTS (SELECT 1 FROM "PinCriticReview" r WHERE r."pinId"=p.id AND jsonb_array_length(r.reviews)>=3) ORDER BY p."utcStartDateTime" DESC,p.id)c"#,&[]).await?.iter().map(|r|r.get::<_,Value>(0)).collect::<Vec<_>>();
    Ok(json!({"checkedAt":chrono::Utc::now(),"tables":tables,"candidates":candidates}))
}
#[test]
fn keeps_attribution() {
    let original = "<ul><li>Credit: Example</li></ul>Part of the Nintendo series catalog";
    let new = preserve(original, "<ul><li>Test</li></ul>", true, true);
    assert!(new.contains("Credit:") && new.contains("Nintendo"));
    assert_eq!(new, preserve(original, &new, true, true));
    let draft = json!({"addReferences":[{"url":"https://b.com","confidence":12},{"url":"https://c.com","confidence":99}]});
    let summary = format!("<cite data-ref='https://b.com'>{}</cite>", "A".repeat(901));
    let refs = additions(&summary, Some("https://a.com"), &[], &draft).unwrap();
    assert_eq!(refs[0]["confidence"], 12);
    assert!(additions(&summary, None, &[], &draft).is_err());
}
