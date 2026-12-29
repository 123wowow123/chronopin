// Offline transformation of administrator exports. The collector and writer
// deliberately use the same scanner so markup never becomes a cache key.
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
#[allow(dead_code)]
#[path = "../../pages/translations/pin.rs"]
mod contract;

// Keep complete preformatted blocks opaque even when they contain other tags.
static RAW: LazyLock<Regex> = LazyLock::new(|| {
    let mut patterns = vec![r"<!--.*?(?:-->|\z)".to_string()];
    for tag in [
        "code", "pre", "script", "style", "kbd", "samp", "textarea", "svg", "math",
    ] {
        patterns.push(format!(r"<{tag}\b[^>]*>.*?(?:</{tag}\s*>|\z)"));
    }
    patterns.extend([
        r#"<[!/?a-z](?:[^<>"']|"[^"]*"|'[^']*')*>"#,
        r"\x60\x60\x60.*?(?:\x60\x60\x60|\z)|~~~.*?(?:~~~|\z)|\x60\x60.*?(?:\x60\x60|\z)|\x60[^\x60]*(?:\x60|\z)",
        r"!?\[[^\]]*\](?:\((?:[^()]|\([^()]*\))*\)|\[[^\]]*\])|\[\^[^\]]+\]|^\s*\[[^\]]+\]:[^\r\n]*",
        r"(?:https?://|mailto:|www\.)[^\s<>]+|\{\{.*?\}\}|\$\{[^}]*\}|\[\[[^\]]*\]\]",
        r"&(?:#[0-9]+|#x[0-9a-f]+|[a-z][a-z0-9]+);",
        r"^[ \t]*(?:>[ \t]*)*(?:(?:#{1,6}|[-*+]|\d+[.)])[ \t]+)|\*\*|__|~~|\||[\r\n]+",
    ].into_iter().map(str::to_owned));
    Regex::new(&format!("(?ims){}", patterns.join("|"))).unwrap()
});

static ENGLISH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(the|and|of|to|is|in|for|on|with|by|that|was|are|from|has|have|not|this|be|it)\b",
    )
    .unwrap()
});
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").unwrap());
pub(super) fn checked(locale: &str, key: &str, tr: &str) -> Res<String> {
    let mut value = tr.trim().to_string();
    if ENGLISH.is_match(key)
        && key.chars().count() > 40
        && key.is_ascii()
        && (key == value
            || (matches!(locale, "ja" | "zh" | "ko" | "ru" | "ar" | "hi" | "th")
                && value.is_ascii()))
    {
        return Err("untranslated English prose".into());
    }
    if locale == "th" {
        let source = key.replace(',', "");
        if !source.contains("พ.ศ") {
            value = value.replace("พ.ศ", "ค.ศ");
        }
        // Only repair year shifts supported by the source. Ambiguous years need review.
        let mut ambiguous = false;
        value = YEAR
            .replace_all(&value, |caps: &regex::Captures<'_>| {
                let raw = &caps[0];
                if raw.len() == 4 && !source.contains(raw) {
                    if let Ok(yr @ 2043..=2642) = raw.parse::<u32>() {
                        let western = (yr - 543).to_string();
                        if source.contains(&western) {
                            return western;
                        }
                        if (2550..=2589).contains(&yr) {
                            ambiguous = true
                        }
                    }
                }
                raw.to_owned()
            })
            .into_owned();
        if ambiguous {
            return Err("unexpected Thai calendar year".into());
        }
    }
    Ok(value)
}

type Res<T> = Result<T, String>;
fn text(s: &str, limit: usize, lookup: &mut impl FnMut(&str) -> Res<String>) -> Res<String> {
    let mut out = String::new();
    let mut pos = 0;
    for (start, end) in RAW
        .find_iter(s)
        .map(|m| (m.start(), m.end()))
        .chain(std::iter::once((s.len(), s.len())))
    {
        let part = &s[pos..start];
        let key = part.trim();
        if key.chars().any(char::is_alphabetic) {
            let tr = lookup(key)?;
            let tr = tr.trim();
            if tr != key
                && (!tr.chars().any(char::is_alphabetic)
                    || tr.contains(['<', '>'])
                    || RAW.is_match(tr)
                    || tr.contains('\0'))
            {
                return Err("unsafe or empty translated fragment".into());
            }
            let left = part.len() - part.trim_start().len();
            out.push_str(&part[..left]);
            if key != tr && s.contains('<') && tr.contains('&') {
                out.push_str(&tr.replace('&', "&amp;"));
            } else {
                out.push_str(tr);
            }
            out.push_str(&part[left + key.len()..]);
        } else {
            out.push_str(part)
        }
        out.push_str(&s[start..end]);
        pos = end;
    }
    if out.encode_utf16().count() > limit {
        return Err(format!("translation exceeds {limit} UTF-16 units"));
    }
    Ok(out)
}

fn id(v: &Value) -> Res<i32> {
    v.as_i64()
        .and_then(|x| i32::try_from(x).ok())
        .filter(|x| *x > 0)
        .ok_or_else(|| "missing or invalid id".to_string())
}
fn source(r: &Value, hash: String) -> Res<String> {
    if let Some(h) = r.get("sourceHash") {
        if h.as_str().map(str::trim) != Some(hash.as_str()) {
            return Err("stale translation sourceHash".into());
        }
    }
    Ok(hash)
}
fn panel_field(
    v: &Value,
    depth: u8,
    max: usize,
    lookup: &mut impl FnMut(&str) -> Res<String>,
) -> Res<Value> {
    if depth == 0 {
        if v.is_number() {
            return Ok(v.clone());
        }
        return text(v.as_str().ok_or("invalid panel text")?, max, lookup).map(Value::String);
    }
    v.as_array()
        .ok_or("invalid panel list")?
        .iter()
        .map(|c| panel_field(c, depth - 1, max, lookup))
        .collect::<Res<Vec<_>>>()
        .map(Value::Array)
}
fn map(
    kind: &str,
    r: &Value,
    lang: &str,
    lookup: &mut impl FnMut(&str) -> Res<String>,
) -> Res<Value> {
    match kind {
        "pin" => {
            let pin = id(r.get("id").unwrap_or(&r["pinId"]))?;
            let hash = source(r, contract::hashes(r).0)?;
            let mut out = json!({"pinId":pin,"sourceHash":hash,"locale":lang});
            let changed = r["targetFieldsByLocale"][lang]
                .as_array()
                .or_else(|| {
                    (r["states"][lang] == "outdated")
                        .then(|| r["changed"][lang].as_array())
                        .flatten()
                })
                .filter(|fields| !fields.is_empty());
            if r["title"].as_str().is_none_or(|s| s.trim().is_empty()) {
                return Err("missing pin title".into());
            }
            for k in contract::FIELDS {
                if changed.is_some_and(|fields| !fields.iter().any(|f| f == k)) {
                    continue;
                }
                if r[k].is_null() {
                    continue;
                }
                let s = r[k].as_str().ok_or("invalid pin text")?;
                if !s.is_empty() {
                    out[k] = Value::String(text(
                        s,
                        if k == "title" { 500 } else { usize::MAX },
                        lookup,
                    )?);
                    if !contract::whole(&r[k], &out[k]) {
                        return Err(format!("incomplete {k}"));
                    }
                }
            }
            Ok(out)
        }
        "tip" => {
            let pin = id(&r["pinId"])?;
            let tip = id(r.get("proTipId").unwrap_or(&r["id"]))?;
            let s = r["tip"].as_str().ok_or("missing tip")?;
            let hash = source(r, contract::hash(s))?;
            let translated = text(s, 1500, lookup)?;
            if !translated.chars().any(char::is_alphanumeric) {
                return Err("empty tip".into());
            }
            Ok(json!({"pinId":pin,"proTipId":tip,"locale":lang,"sourceHash":hash,"tip":translated}))
        }
        "panel" => {
            id(&r["pinId"])?;
            let mut out = r.clone();
            let mut count = 0;
            for k in ["charts", "tables"] {
                if out[k].is_null() {
                    out[k] = json!([])
                }
                let list = out[k].as_array_mut().ok_or("invalid panel collection")?;
                if list.len() > 6 {
                    return Err("too many panels".into());
                }
                for item in list {
                    if !item["title"].is_string() {
                        return Err("missing panel title".into());
                    }
                    count += 1;
                    if item["i18n"].is_null() {
                        item["i18n"] = json!({})
                    }
                    if !item["i18n"].is_object() {
                        return Err("invalid panel i18n".into());
                    }
                    let mut entry = json!({});
                    for (field, depth, max) in [
                        ("title", 0, 120),
                        ("note", 0, 500),
                        ("unit", 0, 40),
                        ("columns", 1, 80),
                        ("rows", 2, 200),
                        ("stages", 1, 40),
                    ] {
                        if item[field].is_null()
                            || (k == "charts" && depth > 0)
                            || (k == "tables" && field == "unit")
                        {
                            continue;
                        }
                        entry[field] = panel_field(&item[field], depth, max, lookup)?;
                    }
                    item["i18n"][lang] = entry;
                }
            }
            if count == 0 {
                return Err("empty panel".into());
            }
            Ok(out)
        }
        _ => Err("unknown translation kind".into()),
    }
}

pub(super) fn fragments(kind: &str, record: &Value) -> Vec<String> {
    let mut keys = BTreeSet::new();
    let _ = map(kind, record, "", &mut |s| {
        keys.insert(s.to_owned());
        Ok(s.to_owned())
    });
    keys.into_iter().collect()
}

pub(super) fn translate(
    kind: &str,
    record: &Value,
    locale: &str,
    cache: &BTreeMap<String, String>,
) -> Res<Value> {
    if ![
        "es", "fr", "de", "ja", "zh", "ko", "hi", "ar", "th", "it", "ru", "pt", "ms", "vi", "id",
    ]
    .contains(&locale)
    {
        return Err("unknown target locale".into());
    }
    map(kind, record, locale, &mut |s| {
        let value = cache.get(s).ok_or("missing translated fragment")?;
        checked(locale, s, value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cache() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("Hello".into(), "Hola".into()),
            ("Sales".into(), "Ventas".into()),
        ])
    }
    #[test]
    fn anchors_entities_fences_and_calendar_are_guarded() {
        let r = json!({"pinId":1,"id":5,"tip":"**Hello** &amp; [Doc][2]\n<pre><code>ABC</code>xyz</pre>\n\u{60}\u{60}\u{60}rust\nlet a=1;\n\u{60}\u{60}\u{60}"});
        assert_eq!(fragments("tip", &r), vec!["Hello"]);
        let o = translate("tip", &r, "es", &cache()).unwrap();
        assert_eq!(
            o["tip"],
            r["tip"].as_str().unwrap().replace("Hello", "Hola")
        );
        assert_eq!(checked("th", "In 2026", "พ.ศ. 2569").unwrap(), "ค.ศ. 2026");
        assert!(checked("th", "This year", "พ.ศ. 2569").is_err());
        let s = "A very long English sentence with the original prose still here.";
        assert!(checked("fr", s, s).is_err());
    }
    #[test]
    fn pin_keeps_markup_and_skips_unchanged_fields() {
        let mut r = json!({"id":1,"title":"Sales","description":"<p data-x='a>b'> Hello <cite id='r1'></cite></p> <code>fn main()</code> https://example.org/a","states":{"es":"outdated"},"changed":{"es":["description"]}});
        r["sourceHash"] = json!(contract::hashes(&r).0);
        assert_eq!(fragments("pin", &r), vec!["Hello", "Sales"]);
        let o = translate("pin", &r, "es", &cache()).unwrap();
        assert_eq!(o["pinId"], 1);
        assert_eq!(o["sourceHash"], r["sourceHash"]);
        assert_eq!(
            o["description"],
            r["description"].as_str().unwrap().replace("Hello", "Hola")
        );
        assert!(o.get("title").is_none());
        r["title"] = json!("Changed");
        assert!(translate("pin", &r, "es", &cache()).is_err());
    }
    #[test]
    fn tip_rejects_missing_unsafe_and_long_translations() {
        let r = json!({"pinId":1,"proTipId":3,"tip":"Hello [Read](https://example.org) \u{60}code\u{60}"});
        let mut c = cache();
        let ok = translate("tip", &r, "es", &c).unwrap();
        assert_eq!(ok["proTipId"], 3);
        assert_eq!(
            ok["tip"],
            "Hola [Read](https://example.org) \u{60}code\u{60}"
        );
        for v in [
            "<img>".into(),
            " ".into(),
            "a".repeat(1501),
            "https://bad.com".into(),
        ] {
            c.insert("Hello".into(), v);
            assert!(translate("tip", &r, "es", &c).is_err());
        }
        assert!(translate("tip", &r, "es", &BTreeMap::new()).is_err());
    }
    #[test]
    fn panel_preserves_bars_links_and_other_locales() {
        let r = json!({"pinId":42,"charts":[{"title":"Sales","unit":"%","sourceUrl":"https://example.org","bars":[{"label":"ABC","value":1},{"label":"XYZ","value":2}],"i18n":{"fr":{"title":"Ventes"}}}],"tables":[{"title":"Sales","columns":["Hello","Sales"],"rows":[["Hello","123"]],"stages":["Hello"]}]});
        assert_eq!(fragments("panel", &r), vec!["Hello", "Sales"]);
        let o = translate("panel", &r, "es", &cache()).unwrap();
        let ch = &o["charts"][0];
        assert_eq!(ch["i18n"]["fr"]["title"], "Ventes");
        assert_eq!(ch["bars"], r["charts"][0]["bars"]);
        assert_eq!(ch["i18n"]["es"]["title"], "Ventas");
        assert_eq!(
            o["tables"][0]["i18n"]["es"]["rows"][0],
            json!(["Hola", "123"])
        );
        assert_eq!(o["tables"][0]["i18n"]["es"]["stages"], json!(["Hola"]));
    }
}
