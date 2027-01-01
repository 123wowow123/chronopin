//! Recover work titles from existing pin translations, aliases and product names.
//! These are search links, not new tags or edits to a pin.
use super::*;
use regex::Regex;
use std::sync::LazyLock;

static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:^|[^\p{L}])['‘]([^'’]{3,})['’](?:[^\p{L}]|$)|[『「]([^』」]+)[』」]|《([^》]+)》|«([^»]+)»|„([^“]+)“|["“]([^"”]+)["”]"#).unwrap()
});
static COMPANY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(press|publishing|studios?|animation|entertainment|pictures|corp|inc|llc|ltd)\b")
        .unwrap()
});

fn work(title: &str) -> Option<&str> {
    QUOTED
        .captures(title)
        .and_then(|m| m.iter().skip(1).flatten().next().map(|v| v.as_str()))
        .or_else(|| title.split_once(" — ").map(|(name, _)| name))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn script(name: &str) -> (u8, &'static str) {
    const SCRIPTS: &[(u8, &str, &str)] = &[
        (1, "日本語", r"[\p{Hiragana}\p{Katakana}]"),
        (3, "한국어", r"\p{Hangul}"),
        (7, "ไทย", r"\p{Thai}"),
        (7, "العربية", r"\p{Arabic}"),
        (7, "עברית", r"\p{Hebrew}"),
        (7, "Ελληνικά", r"\p{Greek}"),
        (7, "Русский", r"\p{Cyrillic}"),
        (4, "中文", r"\p{Han}"),
        (2, "Romaji", "[ōūāīēŌŪĀĪĒ]"),
    ];
    static SET: LazyLock<regex::RegexSet> =
        LazyLock::new(|| regex::RegexSet::new(SCRIPTS.iter().map(|s| s.2)).unwrap());
    SET.matches(name)
        .iter()
        .next()
        .map_or((6, "Alias"), |i| (SCRIPTS[i].0, SCRIPTS[i].1))
}

fn alternate(name: &str, title: &str, product: &str, company: &str) -> bool {
    const COMMON: &str = "horror|comedy|action|romance|sci-fi|fantasy|drama|adventure|mystery|supernatural|thriller|animation|anime|manga|movie|tv|gaming|comics|food|ai|billions|box-office|record|comeback|aviation|engineer|goldfish|hand-drawn|ocean|classic|debut|heist|campaign|collaboration|limited edition|free entry|festival|convention|restaurant|restaurant opening|restaurants|ramen|vegan ramen|vegan|sushi|pizza|bakery|cafe|bar|diner|bistro|pub|grill|bbq|steakhouse|coffee|dessert|ice cream|snack|cone|manga adaptation|light novel adaptation|novel adaptation|anime adaptation|game adaptation|final chapter|series finale|first chapter|season premiere|season finale";
    let key = name.to_lowercase();
    if key.is_empty()
        || key == company
        || COMMON.split('|').any(|word| word == key)
        || COMPANY.is_match(&key)
    {
        return false;
    }
    if key == product
        || script(name).0 != 6
        || (2..=6).contains(&name.len()) && name.bytes().all(|v| v.is_ascii_uppercase())
        || name.contains(':')
        || name.contains(" – ")
        || name.contains(" - ")
    {
        return true;
    }
    // One shared word can be a location or a status ("Under construction").
    // Keep it in the topic list unless the complete phrase is in the title.
    key.split_whitespace().nth(1).is_some() && title.contains(&key)
}

pub(super) fn render(p: &Value, titles: &Value) -> String {
    let product = field(p, "productName").trim();
    let title = p["originalTitle"]
        .as_str()
        .unwrap_or_else(|| field(p, "title"))
        .trim()
        .to_lowercase();
    let company = field(p, "company").trim().to_lowercase();
    let lower = product.to_lowercase();
    let full = format!("{title} {lower}");
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |name: &str, lang: &str| {
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            return;
        }
        let (order, kind) = script(name);
        let language = locale::LANGUAGES
            .iter()
            .find(|v| v.0 == lang)
            .map(|v| v.1)
            .unwrap_or(if lang == "product" && kind == "Alias" {
                "English"
            } else {
                kind
            });
        names.push((order, name.to_owned(), language));
    };
    for tag in items(p, "tags") {
        let name = field(tag, "name").trim();
        if !matches!(
            field(tag, "kind"),
            "category" | "award" | "nomination" | "reserved"
        ) && alternate(name, &full, &lower, &company)
        {
            add(name, "");
        }
    }
    if let Some(entries) = titles.as_object() {
        for (lang, headline) in entries {
            if let Some(name) = headline.as_str().and_then(work)
                && name.to_lowercase() != title
                && name.to_lowercase() != lower
            {
                add(name, lang);
            }
        }
    }
    let clean = product
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('('))
        .map_or(product, |(name, _)| name.trim_end());
    if clean.to_lowercase() != title {
        add(clean, "product")
    }
    let mut html = pin_card::tags(p, &seen);
    if names.is_empty() {
        return html;
    }
    names.sort_unstable();
    let lang = locale::current().unwrap_or("en");
    let text = |key: &'static str| esc(locale::label(lang, key));
    let _ = write!(
        html,
        r#"<section class="pin-names" aria-labelledby="alternate-names-heading"><h2 id="alternate-names-heading"><svg aria-hidden="true" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/><ellipse cx="12" cy="12" rx="4" ry="10"/><path d="M2 12h20"/></svg>{}<small>{}</small></h2><div><ul>"#,
        text("Alternate names"),
        names.len()
    );
    for (i, (_, name, language)) in names.iter().enumerate() {
        if i == 6 {
            let _ = write!(
                html,
                r#"</ul><details><summary><span>{}</span><span>{}</span></summary><ul>"#,
                text("Show {count} more").replace("{count}", &(names.len() - 6).to_string()),
                text("Show fewer")
            );
        }
        let _ = write!(
            html,
            r#"<li><a dir="auto" href="{0}" title="{1}">{1}</a><small>{language}</small></li>"#,
            pin_card::search_url("tag", name),
            esc(name)
        );
    }
    html.push_str("</ul>");
    if names.len() > 6 {
        html.push_str("</details>")
    }
    html.push_str("</div></section>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_location_or_status_is_not_a_title() {
        assert!(!alternate(
            "Under Construction",
            "construction begins on 47 homes",
            "",
            ""
        ));
        assert!(!alternate(
            "Uptown Sedona",
            "elote cafe — sedona restaurant guide",
            "",
            ""
        ));
        assert_eq!(work("Apple's latest iPhone beats last year's model"), None);
        assert_eq!(work("‘The Last Star’ opens"), Some("The Last Star"));
    }

    #[test]
    fn site_tags_lead_and_keep_their_own_style() {
        let pin = json!({"tags":[{"name":"Anime"},{"name":"Predicted"},{"name":"Completed"},{"name":"Thread"}]});
        let html = render(&pin, &Value::Null);
        assert!(html.contains(r#"class="site-tag""#));
        assert!(html.find(">Completed<").unwrap() < html.find(">Thread<").unwrap());
        assert!(html.find(">Thread<").unwrap() < html.find(">Predicted<").unwrap());
        assert_eq!(html.matches(">Completed<").count(), 1);
    }

    #[test]
    fn aliases_are_unique_searchable_and_distinct_from_topics() {
        let pin = json!({"title":"The Series premieres","company":"XYZ","productName":"Series (2026)","tags":[{"name":"XYZ"},{"name":"Anime"},{"name":"ABC"},{"name":"Long Show","kind":"reserved"},{"name":"あの本"}]});
        let html = render(
            &pin,
            &json!({"ja":"「あの本」発売","zh":"《<新书>》首映","fr":"« La série » sort","de":"„Neue Serie“ startet","it":"Spettacolo — uscita","es":"«Programa» abre"}),
        );
        assert_eq!(html.matches(">あの本<").count(), 1);
        assert!(
            html.contains("&lt;新书&gt;")
                && html.contains(">Series<")
                && html.contains("Show 2 more")
        );
        let (chips, names) = html.split_once("alternate-names-heading").unwrap();
        assert!(
            chips.contains(">XYZ<") && chips.contains(">Anime<") && chips.contains(">Long Show<")
        );
        assert!(!chips.contains(">ABC<") && names.contains("tag%3AABC"));
        assert_eq!(render(&json!({}), &Value::Null), "");
    }
}
