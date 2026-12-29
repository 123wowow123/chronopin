use super::*;
use scraper::{ElementRef, Html, Selector};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
fn key(s: &str) -> String {
    s.nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('&', " and ")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn matches(title: &str, work: &str) -> bool {
    static SEASON: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(?:the )?final season|season (?:\d+|[ivx]+)|\d+(?:st|nd|rd|th) season|part (?:\d+|[ivx]+)|cour \d+|(?:ii|iii|iv|v|vi|r\d|s|\d+)(?: |$))").unwrap()
    });
    const WORDS: &str = "premieres premiere premiered releases release released announced announces announcement returns return debuts debut airs airing opens arrives launches launch streams streaming in on at to for the a an of and new date set gets exact finally trailer teaser visual key japanese japan theaters theatres cinemas worldwide us north america tv broadcast netflix crunchyroll hulu disney prime video amazon hidive max";
    work.len() >= 5
        && (title == work
            || title
                .strip_prefix(work)
                .and_then(|s| s.strip_prefix(' '))
                .is_some_and(|s| {
                    SEASON.is_match(s)
                        || s.split_whitespace()
                            .all(|w| WORDS.split_whitespace().any(|v| v == w))
                }))
}
fn text(e: ElementRef) -> String {
    e.text()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}
fn parse(html: &str, page: &str, n: i32) -> Vec<Value> {
    let url = format!("https://en.wikipedia.org/wiki/{}", page.replace(' ', "_"));
    let doc = Html::parse_document(html);
    let mut found = vec![];
    let mut add = |body: &str, award: &str, year: i32, work: &str, won: bool| {
        if !work.is_empty() && !award.is_empty() && (1900..2100).contains(&year) {
            found.push(json!({"body":body,"award":award,"year":year,"work":work,"result":if won{"won"}else{"nominated"},"sourceUrl":url}))
        }
    };
    let italic = sel("i");
    if n > 0 {
        for cell in doc.select(&sel("td[style*='vertical-align:top']")) {
            let Some(award) = cell.select(&sel("div > b")).next().map(text) else {
                continue;
            };
            let bold = sel("b i");
            for item in cell.select(&sel("li")) {
                let winner = item
                    .select(&bold)
                    .next()
                    .filter(|_| text(item).contains('‡'));
                if let Some(work) = winner.or_else(|| item.select(&italic).next()) {
                    add(
                        "Crunchyroll Anime Awards",
                        &award,
                        2016 + n,
                        &text(work),
                        winner.is_some(),
                    );
                }
            }
        }
    } else if page.starts_with("Tokyo") {
        let mut heading = String::new();
        for part in doc.select(&sel("h2,h3,h4,table.wikitable")) {
            if part.value().name() != "table" {
                heading = text(part).replace("[edit]", "").trim().into();
                continue;
            }
            let mut carried = String::new();
            let mut span = 0usize;
            for row in part.select(&sel("tr")) {
                let Some(year) = row
                    .select(&sel("th"))
                    .next()
                    .and_then(|c| text(c).parse().ok())
                else {
                    continue;
                };
                if span == 0
                    && let Some(cell) = row.select(&sel("td")).next()
                {
                    carried = cell.select(&italic).next().map(text).unwrap_or_default();
                    span = cell
                        .value()
                        .attr("rowspan")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(1);
                }
                if span > 0 {
                    add("Tokyo Anime Award Festival", &heading, year, &carried, true);
                    span -= 1;
                }
            }
        }
    } else {
        for row in doc.select(&sel("tr")) {
            let cells = row.select(&sel("td")).collect::<Vec<_>>();
            let Some(year) = cells.first().and_then(|c| text(*c).parse().ok()) else {
                continue;
            };
            for (i, cell) in cells.iter().enumerate().take(3).skip(1) {
                for w in cell
                    .select(&italic)
                    .take(if i == 1 { 1 } else { usize::MAX })
                {
                    add(
                        "Japan Academy Film Prize",
                        "Animation of the Year",
                        year,
                        &text(w),
                        i == 1,
                    );
                }
            }
        }
    }
    found
}
async fn load(title: &str, n: i32) -> Result<Option<Vec<Value>>> {
    let data=fetch(query("https://en.wikipedia.org/w/api.php?action=parse&format=json&formatversion=2&prop=text&redirects=1","page",title)?).await?;
    if data["error"]["code"] == "missingtitle" {
        return Ok(None);
    }
    Ok(Some(parse(
        data["parse"]["text"]
            .as_str()
            .ok_or("No awards page body")?,
        title,
        n,
    )))
}
pub(super) async fn catalogue() -> Result<Vec<Value>> {
    let mut rows = vec![];
    for title in [
        "Tokyo Anime Award",
        "Japan Academy Film Prize for Animation of the Year",
    ] {
        if let Some(batch) = load(title, 0).await? {
            rows.extend(batch)
        }
    }
    for n in 1..=40 {
        let suffix = match (n / 10, n % 10) {
            (1, _) => "th",
            (_, 1) => "st",
            (_, 2) => "nd",
            (_, 3) => "rd",
            _ => "th",
        };
        let Some(batch) = load(&format!("{n}{suffix} Crunchyroll Anime Awards"), n).await? else {
            break;
        };
        rows.extend(batch);
    }
    Ok(rows)
}
pub(super) fn find(entries: &[Value], title: &str) -> Option<Value> {
    let title = key(title);
    let mut data = entries
        .iter()
        .filter(|e| matches(&title, &key(e["work"].as_str().unwrap_or(""))))
        .collect::<Vec<_>>();
    data.sort_by_key(|e| (e["result"] != "won", std::cmp::Reverse(e["year"].as_i64())));
    let mut seen = BTreeSet::new();
    data.retain(|e| {
        seen.insert((
            e["body"].to_string(),
            e["award"].to_string(),
            e["year"].as_i64(),
            key(e["work"].as_str().unwrap()),
        ))
    });
    (!data.is_empty()).then(|| json!({"awards":data}))
}
#[test]
fn tables() {
    let html = "<h3>Best film</h3><table class=wikitable><tr><th>2025<td rowspan=2><i>Example</i><tr><th>2026</table>";
    let rows = parse(html, "Tokyo Anime Award", 0);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        find(&rows, "Example Season 2").unwrap()["awards"][0]["year"],
        2026
    );
    assert!(find(&rows, "Example: Episode of Something").is_none());
    let japan = parse(
        "<table><tr><td>2026<td><i>First</i><td><i>Another</i></table>",
        "Japan",
        0,
    );
    assert_eq!(japan[1]["result"], "nominated");
    let roll = parse(
        "<table><td style='vertical-align:top'><div><b>Series</b></div><ul><li><b><i>Example</i></b>‡<ul><li><i>Second</i></ul></ul></table>",
        "Crunchyroll",
        10,
    );
    assert_eq!(roll[0]["year"], 2026);
    assert_eq!(roll[1]["result"], "nominated");
    assert!(matches(&key("Pokémon premieres"), "pokemon"));
}
