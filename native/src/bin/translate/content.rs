//! Select only customer-facing prose. Collection and reconstruction share
//! the same traversal, so a missing cache entry never saves a partial row.
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\[\^[^\]]+\]|``[^`]*``|`[^`]*`|!?\[[^\]]*\](?:\((?:[^()]|\([^()]*\))*\)|\[[^\]]*\])|https?://[^\s\[|<>]+|<[^>]+>|&(?:#\d+|#x[0-9a-f]+|[a-z]+);|\\[[:punct:]]|\|"
).unwrap()
});
static PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(?:>\s*)*(?:(?:#{1,6}|[-*+]|\d+[.)])\s+)?").unwrap());
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\[[^\]]+\]:").unwrap());
static BOLD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*\*\s*(.+?)\s*\*\*").unwrap());
static MANGLED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)&(?:amp|lt|gt);;|(?:^|[^&a-z])(?:amp|quot);|＆amp;").unwrap()
});
static ENGLISH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(the|this|that|from|with|was|were|has|have|which|and|for|into|their|are)\b")
        .unwrap()
});

// Keep the same attribution blacklist as the server's content audit.
static LEAK: LazyLock<Regex> = LazyLock::new(|| {
    let patterns = include_str!("../../pages/translations/audit/leak_pin.sql")
        .lines()
        .filter_map(|line| {
            line.trim()
                .trim_end_matches(',')
                .strip_prefix("'%")?
                .strip_suffix("%'")
        })
        .map(|p| {
            p.split('%')
                .map(regex::escape)
                .collect::<Vec<_>>()
                .join(".*")
        })
        .collect::<Vec<_>>();
    assert!(!patterns.is_empty());
    Regex::new(&format!("(?i){}", patterns.join("|"))).unwrap()
});

fn prose(table: &str, key: &str) -> bool {
    match table {
        "person-wiki" => matches!(
            key,
            "summary"
                | "note"
                | "title"
                | "label"
                | "basis"
                | "office"
                | "description"
                | "educationNote"
                | "politics"
                | "penalty"
                | "health"
                | "authority"
                | "destination"
                | "religion"
        ),
        "pin-critic-review" => matches!(key, "quote" | "summary"),
        "restaurant-content" | "restaurant-special-venue" => matches!(
            key,
            "description" | "note" | "caption" | "quote" | "imageNote" | "hoursNote"
        ),
        _ => false,
    }
}

fn markdown(s: &str, f: &mut impl FnMut(&str) -> Result<String, String>) -> Result<String, String> {
    let mut front = s.lines().next().is_some_and(|l| l.trim() == "---");
    let mut fence = None::<(char, usize)>;
    let mut result = String::with_capacity(s.len());
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            result.push('\n');
        }
        let trim = line.trim();
        if front {
            if i > 0 && matches!(trim, "---" | "...") {
                front = false;
            }
            result.push_str(line);
            continue;
        }
        if let Some((mark, n)) = fence {
            if trim.len() >= n && trim.chars().all(|c| c == mark) {
                fence = None;
            }
            result.push_str(line);
            continue;
        }
        if trim.starts_with("```") || trim.starts_with("~~~") {
            let mark = trim.chars().next().unwrap();
            fence = Some((mark, trim.chars().take_while(|&c| c == mark).count()));
            result.push_str(line);
            continue;
        }
        if trim.is_empty() || REFERENCE.is_match(line) {
            result.push_str(line);
            continue;
        }
        let prefix = PREFIX.find(line).unwrap().end();
        result.push_str(&line[..prefix]);
        let body = &line[prefix..];
        let mut start = 0;
        for (a, b) in TOKEN
            .find_iter(body)
            .map(|m| (m.start(), m.end()))
            .chain(std::iter::once((body.len(), body.len())))
        {
            let part = &body[start..a];
            let core = part.trim();
            if core.chars().any(char::is_alphabetic) {
                result.push_str(&part[..part.len() - part.trim_start().len()]);
                result.push_str(&f(core)?);
                result.push_str(&part[part.trim_end().len()..]);
            } else {
                result.push_str(part);
            }
            result.push_str(&body[a..b]);
            start = b;
        }
    }
    Ok(result)
}
fn visit_json(
    table: &str,
    key: &str,
    value: &mut Value,
    f: &mut impl FnMut(&str) -> Result<String, String>,
) -> Result<(), String> {
    match value {
        Value::Object(o) => {
            for (k, v) in o {
                visit_json(table, k, v, f)?;
            }
        }
        Value::Array(a) => {
            for v in a {
                visit_json(table, key, v, f)?;
            }
        }
        Value::String(s) if prose(table, key) => *s = markdown(s, f)?,
        _ => (),
    }
    Ok(())
}

fn map(
    table: &str,
    kinds: &Value,
    fields: &Value,
    mut f: impl FnMut(&str) -> Result<String, String>,
) -> Result<Value, String> {
    let mut data = fields.clone();
    for (key, v) in data.as_object_mut().ok_or("Expected a content object")? {
        if v.is_null() {
            continue;
        }
        let kind = kinds.get(key.as_str()).and_then(Value::as_str).or_else(|| {
            kinds
                .as_array()?
                .iter()
                .find(|spec| spec["name"] == key.as_str())?["kind"]
                .as_str()
        });
        match kind {
            Some("json") => visit_json(table, "", v, &mut f)?,
            Some("text") => {
                *v = Value::String(markdown(v.as_str().ok_or("Expected text field")?, &mut f)?)
            }
            _ => return Err(format!("Unknown content field {key}")),
        }
    }
    Ok(data)
}

pub(super) fn fragments(table: &str, kinds: &Value, fields: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    if map(table, kinds, fields, |s| {
        keys.insert(s.to_owned());
        Ok(s.to_owned())
    })
    .is_err()
    {
        return vec![];
    }
    keys.into_iter().collect()
}

fn review(src: &str, raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if raw.contains(['\r', '\n', '\0'])
        || s.is_empty()
        || TOKEN.is_match(s)
        || MANGLED.is_match(s)
        || LEAK.is_match(s)
        || s.contains(['<', '>', '`']) && !src.contains(['<', '>', '`'])
        || src.matches("**").count() != s.matches("**").count()
        || (src.chars().count() > 3 && !s.chars().take(200).any(char::is_alphabetic))
        || (src.ends_with(['.', '!', '?', '。', '！', '？'])
            && s.ends_with(char::is_alphanumeric)
            && s.chars().count() * 4 < src.chars().count())
    {
        return Err("Unsafe, incomplete or structurally changed content translation".into());
    }
    if s == src && src.len() >= 60 && src.is_ascii() && ENGLISH.is_match(src) {
        let names = src
            .split(|c: char| !c.is_ascii_alphabetic() && !matches!(c, '\'' | '-' | '.'))
            .filter(|w| w.starts_with(char::is_alphabetic))
            .all(|w| {
                w.starts_with(char::is_uppercase)
                    || matches!(
                        w,
                        "of" | "and"
                            | "the"
                            | "for"
                            | "in"
                            | "at"
                            | "on"
                            | "de"
                            | "la"
                            | "del"
                            | "von"
                            | "van"
                            | "magna"
                            | "summa"
                            | "cum"
                            | "laude"
                    )
            });
        if !names {
            return Err("Untranslated English prose".into());
        }
    }
    Ok(BOLD.replace_all(s, "**$1**").into_owned())
}

pub(super) fn translate(
    table: &str,
    kinds: &Value,
    fields: &Value,
    cache: &BTreeMap<String, String>,
) -> Result<Value, String> {
    map(table, kinds, fields, |src| {
        review(src, cache.get(src).ok_or("Missing content translation")?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn wiki_syntax_survives() {
        let page = "---\ntitle: Private\n---\n# Hello\n> - **Hello** world [^n] [Link](https://example.test/abc_(def))\n| Hello | `GO` |\n|:--|--:|\n```rust\nlet foo = true;\n```\n[^n]: Note\n<b>Hello</b> https://example.test\n";
        let row = json!({"page":page});
        let kinds = json!([{"name":"page","kind":"text"}]);
        assert_eq!(
            fragments("company-wiki", &kinds, &row),
            vec!["**Hello** world", "Hello"]
        );
        let cache = BTreeMap::from([
            ("Hello".into(), "Hola".into()),
            ("**Hello** world".into(), "** Hola ** mundo".into()),
        ]);
        let out = translate("company-wiki", &kinds, &row, &cache).unwrap();
        assert_eq!(
            out["page"],
            page.replace("Hello", "Hola").replace("world", "mundo")
        );
    }
    #[test]
    fn nested_reviews_only() {
        let row = json!({"reviews":[{"quote":"Good","code":"Good","nested":{"summary":["Good",null,42]},"description":"Good","url":"https://example.test"}],"basis":null});
        let kinds = json!({"reviews":"json","basis":"text"});
        assert_eq!(fragments("pin-critic-review", &kinds, &row), vec!["Good"]);
        let mut expected = row.clone();
        expected["reviews"][0]["quote"] = json!("Bueno");
        expected["reviews"][0]["nested"]["summary"][0] = json!("Bueno");
        let cache = BTreeMap::from([("Good".into(), "Bueno".into())]);
        assert_eq!(
            translate("pin-critic-review", &kinds, &row, &cache).unwrap(),
            expected
        );
        assert!(translate("pin-critic-review", &kinds, &row, &BTreeMap::new()).is_err());
        assert!(prose("restaurant-special-venue", "imageNote"));
        assert!(!prose("restaurant-content", "name"));
        assert!(prose("person-wiki", "educationNote"));
    }
    #[test]
    fn suspect_translations_block_whole_row() {
        for bad in [
            "",
            "Hallo\nText",
            "<i>Text</i>",
            "Hallo [^2]",
            "https://example.test",
            "Hallo | Text",
            "Hallo &amp;amp;",
            "**Hallo**",
            "Traductions réalisées avec Gemini",
            "使用 Gemini 完成翻译",
        ] {
            assert!(review("Hello", bad).is_err(), "{bad}");
        }
        let source = "The content in this paragraph was written to explain what happened and why it matters.";
        assert!(review(source, source).is_err());
        assert!(review("**Good**", "Bueno").is_err());
        assert!(review("Good", "Bueno").is_ok());
    }
}
