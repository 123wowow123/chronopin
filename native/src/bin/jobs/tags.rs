use super::*;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

fn market(raw: &str) -> Option<&'static str> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    let host = url.host_str()?;
    let path: Vec<_> = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy())
        .collect();
    if path.len() < 2 {
        return None;
    }
    match host.strip_prefix("www.").unwrap_or(host) {
        "kalshi.com" if path[0] == "markets" => Some("Kalshi"),
        "polymarket.us" if path[0] == "event" => Some("Polymarket US"),
        "polymarket.com"
            if path[..path.len() - 1]
                .iter()
                .any(|s| matches!(s.as_ref(), "event" | "market")) =>
        {
            Some("Polymarket")
        }
        _ => None,
    }
}
fn awards(text: &str) -> Vec<String> {
    static HTML: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:\b((?:19|20)\d\d)\s+)?\b((?:(?:[A-Z][a-zA-Z0-9_'’.&-]*|\d{1,3}(?:st|nd|rd|th))\s+(?:(?:of|and|&|for|the|de|du|des|la|le)\s+){0,2}){0,5}(?:Award Festival|Film Festival|Awards?|Prize|Prix|Oscars|Emmys|Grammys|Golden Globes?|BAFTAs?))\b(?:\s+((?:19|20)\d\d)\b)?").unwrap()
    });
    static SENTENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.;!?](?:\s|$)").unwrap());
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(won|wins?|winner|winning|nominat\w*|shortlisted|up for)\b").unwrap()
    });
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(?:The|A|An|At|In|On|Its|His|Her|Their|This|That|Won|Wins|Winner|Winning|Best|Also|And|For|of|and|&|for|the|de|du|des|la|le)\s+)+").unwrap()
    });
    static ORDINAL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([0-9]{1,3})(?:st|nd|rd|th)\s+(.+)$").unwrap());
    let plain = HTML
        .replace_all(text, " ")
        .replace("&amp;", "&")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = vec![];
    for m in NAME.captures_iter(&plain) {
        let lead = SENTENCE
            .split(&plain[..m.get(0).unwrap().start()])
            .last()
            .unwrap_or_default();
        let nom = CUE
            .find_iter(lead)
            .last()
            .is_some_and(|v| !v.as_str().to_ascii_lowercase().starts_with('w'));
        let raw = LEAD.replace(&m[2], "");
        let name = if raw == "Game Awards" {
            "The Game Awards"
        } else {
            raw.as_ref()
        };
        if !name.contains(' ') {
            continue;
        }
        let edition = ORDINAL.captures(name);
        let body = edition
            .as_ref()
            .map(|e| e.get(2).unwrap().as_str())
            .unwrap_or(name);
        let year = edition
            .as_ref()
            .and_then(|e| {
                let base = match body.to_ascii_lowercase().as_str() {
                    "crunchyroll anime awards" => 2016,
                    "academy awards" => 1928,
                    "golden globe awards" => 1943,
                    "annie awards" => 1973,
                    _ => return None,
                };
                Some((base + e[1].parse::<i32>().ok()?).to_string())
            })
            .or_else(|| m.get(3).or_else(|| m.get(1)).map(|x| x.as_str().to_owned()));
        let mut tag = if let Some(y) = year {
            format!("{body} {y}")
        } else if edition.is_some() {
            name.to_string()
        } else {
            continue;
        };
        if nom {
            tag.push_str(" Nominee")
        }
        out.push(
            tag.chars()
                .take(80)
                .collect::<String>()
                .trim_end()
                .to_string(),
        );
    }
    out
}
fn filters(args: &[String]) -> Result<(bool, Option<Vec<i32>>)> {
    let mut dry = false;
    let mut ids = vec![];
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--dry-run" {
            dry = true;
            continue;
        }
        let val = if arg == "--pin" {
            it.next().ok_or("Missing pin id")?
        } else {
            arg.strip_prefix("--pin=")
                .ok_or("Expected --pin ID or --dry-run")?
        };
        for v in val.split(',') {
            let id = v.parse::<i32>()?;
            if id <= 0 {
                return Err("Pin ids must be positive".into());
            }
            ids.push(id)
        }
    }
    Ok((dry, (!ids.is_empty()).then_some(ids)))
}
pub(super) async fn sync(db: &mut Client, args: &[String]) -> Result<()> {
    let (dry, ids) = filters(args)?;
    let (mut last, mut checked, mut changed, mut tagged) = (0_i32, 0, 0, 0);
    loop {
        let tx = db.transaction().await?;
        let rows=tx.query(r#"SELECT p.id,p.title,p.description,p."longFormSummary",p."sourceUrl",p."dateConfidence",
 ARRAY(SELECT r.url::text FROM "PinReference" r WHERE r."pinId"=p.id AND r.url IS NOT NULL),
 ARRAY(SELECT t.name::text FROM "PinTag" t WHERE t."pinId"=p.id AND source='auto' AND kind<>'category'),
 ARRAY(SELECT lower(t.name::text) FROM "PinTag" t WHERE t."pinId"=p.id AND (source<>'auto' OR kind='category'))
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND ($1::integer[] IS NULL OR p.id=ANY($1)) AND p.id>$2 ORDER BY p.id LIMIT 200 FOR UPDATE OF p"#,&[&ids,&last]).await?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            let id: i32 = row.get(0);
            last = id;
            checked += 1;
            let mut found = BTreeMap::new();
            for index in [2, 3] {
                if let Some(text) = row.get::<_, Option<&str>>(index) {
                    for name in awards(text) {
                        let kind = if name.ends_with(" Nominee") {
                            "nomination"
                        } else {
                            "award"
                        };
                        found.entry(name.to_lowercase()).or_insert((name, kind));
                    }
                }
            }
            let urls: Vec<String> = row.get(6);
            let exchanges: BTreeSet<_> = row
                .get::<_, Option<&str>>(4)
                .into_iter()
                .chain(urls.iter().map(String::as_str))
                .filter_map(market)
                .collect();
            let market = !exchanges.is_empty();
            if market {
                for name in exchanges.into_iter().chain(["Prediction Market"]) {
                    found.insert(name.to_lowercase(), (name.to_owned(), "topic"));
                }
            }
            if !found.is_empty() {
                tagged += 1;
                let predicted = market && row.get::<_, Option<&str>>(5) == Some("estimated");
                // Predicted is a reserved, derived filter, never persisted by syncAutoTags.
                println!(
                    "pin {id} {}: {}{}",
                    row.get::<_, &str>(1).chars().take(50).collect::<String>(),
                    found
                        .values()
                        .map(|v| v.0.as_str())
                        .collect::<Vec<_>>()
                        .join(" | "),
                    if predicted { " | Predicted" } else { "" }
                );
            }
            for name in row.get::<_, Vec<String>>(8) {
                found.remove(&name);
            }
            let old: BTreeSet<String> = row.get::<_, Vec<String>>(7).into_iter().collect();
            if old == found.values().map(|v| v.0.clone()).collect() {
                continue;
            }
            changed += 1;
            if dry {
                continue;
            }
            tx.execute(
                r#"DELETE FROM "PinTag" WHERE "pinId"=$1 AND source='auto' AND kind<>'category'"#,
                &[&id],
            )
            .await?;
            for (name, kind) in found.into_values() {
                tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) VALUES($1,$2::text,$3,'auto') ON CONFLICT ("pinId",name) DO NOTHING"#,&[&id,&name,&kind]).await?;
            }
        }
        tx.commit().await?;
    }
    println!(
        "{checked} pins, {tagged} with auto tags, {changed} {}",
        if dry { "would change" } else { "changed" }
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn award_editions() {
        assert_eq!(
            awards(
                "Nominated for Best Action at the 8th Crunchyroll Anime Awards. It won the 97th Academy Awards."
            ),
            [
                "Crunchyroll Anime Awards 2024 Nominee",
                "Academy Awards 2025"
            ]
        );
        assert_eq!(
            awards("won at <b>The Game Awards</b> 2025"),
            ["The Game Awards 2025"]
        );
        assert!(awards("Won an award at the Academy Awards.").is_empty());
    }
    #[test]
    fn market_sources() {
        assert_eq!(market("https://www.kalshi.com/markets/abc"), Some("Kalshi"));
        assert_eq!(
            market("https://polymarket.com/ja/event/title"),
            Some("Polymarket")
        );
        assert_eq!(
            market("https://polymarket.us/event/title"),
            Some("Polymarket US")
        );
        assert_eq!(market("https://notpolymarket.com/event/demo"), None);
        assert_eq!(market("https://kalshi.com/markets/"), None);
    }
}
