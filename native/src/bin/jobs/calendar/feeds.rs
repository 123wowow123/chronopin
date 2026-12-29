use super::*;
use scraper::{Html, Selector};
fn dates() -> impl Iterator<Item = NaiveDate> {
    let first = NaiveDate::from_ymd_opt(2028, 1, 1).unwrap();
    (0..366).map(move |n| first + chrono::Duration::days(n))
}
fn normalize(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
type Food = BTreeMap<String, BTreeSet<String>>;
fn foods(wiki: &str) -> Food {
    let mut data = Food::new();
    let Some((_, section)) = wiki.split_once("==United States==") else {
        return data;
    };
    let section = Regex::new(r"\n==[^=]")
        .unwrap()
        .split(section)
        .next()
        .unwrap_or("");
    let refs = Regex::new(r"(?s)<ref[^>]*?/>|<ref[^>]*>.*?</ref>|\{\{[^}]*\}\}|'{2,}").unwrap();
    let links = Regex::new(r"\[\[(?:[^|\]]*\|)?([^\]]*)\]\]").unwrap();
    let spans = Regex::new(r#"^\s*rowspan="(\d+)"\s*\|(.*)$"#).unwrap();
    let rows = Regex::new(r"\n\|-[^\n]*").unwrap();
    let mut left = 0usize;
    let mut current = String::new();
    for row in rows.split(section) {
        let mut cells: Vec<String> = vec![];
        for line in row.trim().lines() {
            if line.starts_with("|}") {
                break;
            }
            if line.starts_with('!') || line.starts_with("{|") {
                cells.clear();
                break;
            }
            if let Some(v) = line.strip_prefix('|') {
                cells.extend(v.split("||").map(String::from))
            } else if let Some(last) = cells.last_mut() {
                last.push(' ');
                last.push_str(line)
            }
        }
        let Some(first) = cells.first() else { continue };
        let clean = |s: &str| {
            links
                .replace_all(&refs.replace_all(s, ""), "$1")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut first = first.clone();
        if let Some(m) = spans.captures(&first) {
            left = m[1].parse().unwrap_or(0);
            first = m[2].to_string();
        }
        let label = if let Ok(date) =
            NaiveDate::parse_from_str(&format!("2028 {}", clean(&first)), "%Y %B %e")
        {
            current = date.format("%m-%d").to_string();
            cells.get(1)
        } else if left > 0 && !current.is_empty() {
            cells.first()
        } else {
            current.clear();
            continue;
        };
        left = left.saturating_sub(1);
        if let Some(s) = label {
            let name = normalize(&clean(s));
            if !name.is_empty() {
                data.entry(current.clone()).or_default().insert(name);
            }
        }
    }
    data
}
fn names(html: &str, date: NaiveDate, food: Option<&BTreeSet<String>>) -> Result<Vec<String>> {
    let page = Html::parse_document(html);
    let titles = Selector::parse("h2.mdl-card__title-text a").unwrap();
    let notes = Selector::parse(".mdl-card__supporting-text").unwrap();
    let fixed = Regex::new(&format!(
        r"Observed annually on {} {}(?:st|nd|rd|th)\b",
        date.format("%B"),
        date.day()
    ))?;
    let mut output = vec![];
    let text = |e: scraper::ElementRef<'_>| {
        e.text()
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut count = 0;
    for (title, description) in page.select(&titles).zip(page.select(&notes)) {
        count += 1;
        let name = text(title);
        if fixed.is_match(&text(description)) && !name.is_empty() && !output.contains(&name) {
            output.push(name)
        }
    }
    if count == 0 {
        return Err(format!("No observance cards found for {date}").into());
    }
    output.sort_by_key(|s| {
        if s.ends_with(')') && s.contains('(') {
            3
        } else if food.is_some_and(|f| f.contains(&normalize(s))) {
            0
        } else if s.starts_with("National ") {
            1
        } else {
            2
        }
    });
    Ok(output)
}
fn history(entries: &Value, kind: &str) -> Vec<(usize, Value)> {
    static EXTRA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s*\((?:pictured|depicted)[^)]*\)").unwrap());
    entries[kind]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let pages = e["pages"].as_array()?;
            let url = pages.first()?["content_urls"]["desktop"]["page"]
                .as_str()?
                .strip_prefix("https://")?;
            let title = EXTRA
                .replace_all(e["text"].as_str()?, "")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if title.is_empty() {
                return None;
            }
            Some((
                pages.len(),
                json!({"year":e["year"].as_i64()?,"text":title,"url":format!("https://{url}")}),
            ))
        })
        .collect()
}
fn short(event: &Value) -> bool {
    event["text"]
        .as_str()
        .is_some_and(|s| s.encode_utf16().count() <= 70)
}
fn select(chosen: &[(usize, Value)], events: &[(usize, Value)]) -> Option<Value> {
    if let Some((_, entry)) = chosen.iter().find(|(_, e)| short(e)).or_else(|| {
        events
            .iter()
            .filter(|(_, e)| short(e))
            .min_by_key(|(count, _)| std::cmp::Reverse(*count))
    }) {
        return Some(entry.clone());
    }
    let mut event = chosen.first().or_else(|| events.first())?.1.clone();
    let mut text = String::new();
    for part in event["text"].as_str()?.split_whitespace() {
        if text.encode_utf16().count() + part.encode_utf16().count() + 1 > 70 {
            break;
        }
        if !text.is_empty() {
            text.push(' ')
        }
        text.push_str(part);
    }
    if text.is_empty() {
        text = event["text"].as_str()?.chars().take(35).collect();
    }
    event["text"] = format!("{}…", text.trim_end_matches([',', ';', ':'])).into();
    Some(event)
}
async fn feed(
    source: &Sources,
    date: NaiveDate,
    key: &str,
    kind: &str,
) -> Result<Vec<(usize, Value)>> {
    let url = format!(
        "https://api.wikimedia.org/feed/v1/wikipedia/en/onthisday/{kind}/{}/{}",
        date.month(),
        date.day()
    );
    let v = source
        .load(&format!("{kind}-{key}.json"), &url, 500)
        .await?;
    Ok(history(&serde_json::from_str(&v)?, kind))
}
pub(super) async fn build(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let f = parse(args, &["dry-run"], &["fixtures", "date", "out"])?;
    let source = Sources::new(&f)?;
    let specialty = cmd == "specialty-days:build";
    let file = if specialty {
        "specialtyDays.json"
    } else {
        "onThisDay.json"
    };
    let path = f
        .get("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("src/server/data").join(file));
    let mut data = if f.contains_key("date") && path.exists() {
        read(&path)?
    } else {
        json!({})
    };
    if !data.is_object() {
        return Err("Invalid date catalog".into());
    }
    let food = if specialty {
        let text = source
            .load(
                "food-days.txt",
                "https://en.wikipedia.org/w/index.php?title=List_of_food_days&action=raw",
                0,
            )
            .await?;
        let days = foods(&text);
        if days.is_empty() {
            return Err("Food day table missing".into());
        }
        days
    } else {
        Food::new()
    };
    let mut total = 0;
    for date in dates() {
        let key = date.format("%m-%d").to_string();
        if f.get("date").is_some_and(|s| s != &key) {
            continue;
        }
        let value = if specialty {
            let html = source
                .load(
                    &format!("checkiday-{key}.html"),
                    &format!(
                        "https://www.checkiday.com/{}/{}/2028",
                        date.month(),
                        date.day()
                    ),
                    1000,
                )
                .await?;
            json!(names(&html, date, food.get(&key))?)
        } else {
            let selected = feed(&source, date, &key, "selected").await?;
            let all = if selected.iter().any(|(_, e)| short(e)) {
                vec![]
            } else {
                feed(&source, date, &key, "events").await?
            };
            select(&selected, &all).ok_or_else(|| format!("No events for {key}"))?
        };
        total += 1;
        data[key] = value;
    }
    if total == 0 {
        return Err("Use --date MM-DD".into());
    }
    if !f.contains_key("dry-run") {
        save_json(&path, &data)?
    }
    println!("{total} dates processed for {}", path.display());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leap_year_and_food() {
        assert_eq!(dates().nth(59).unwrap().to_string(), "2028-02-29");
        let days = foods(
            "==United States==\n|-\n|rowspan=\"2\"|February 29||National [[Apple]] Day\n|-\n|Pie Day\n|}\n==Another==",
        );
        assert_eq!(days["02-29"].len(), 2);
        let card = |s: &str, d: &str| {
            format!(
                "<h2 class='mdl-card__title-text'><a>{s}</a></h2><div class='mdl-card__supporting-text'>Observed annually on {d}</div>"
            )
        };
        let html = card("National Day", "February 29th")
            + &card("Pie Day", "February 29th")
            + &card("Festival", "March 5th");
        assert_eq!(
            names(&html, dates().nth(59).unwrap(), days.get("02-29")).unwrap(),
            ["Pie Day", "National Day"]
        );
    }
    #[test]
    fn picks_history() {
        let list = history(
            &json!({"selected":[{"text":"Event (pictured)    happened","year":1904,"pages":[{"content_urls":{"desktop":{"page":"https://example.invalid"}}}]}]}),
            "selected",
        );
        assert_eq!(select(&list, &[]).unwrap()["text"], "Event happened");
    }
}
