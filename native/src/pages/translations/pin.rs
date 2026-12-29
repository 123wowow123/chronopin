// Shared by the HTTP administrator endpoints and the standalone translation job.
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
pub(super) fn hash(s: &str) -> String {
    hex::encode(Sha1::digest(s.as_bytes()))
}
pub(super) const FIELDS: [&str; 5] = [
    "title",
    "description",
    "longFormSummary",
    "dateConfidenceReasoning",
    "delayReasoning",
];
pub(super) const COLUMNS: &str =
    r#"id,title,description,"longFormSummary","dateConfidenceReasoning","delayReasoning""#;
pub(super) fn hashes(pin: &Value) -> (String, Value) {
    let mut values = json!({});
    let mut text = vec![];
    for key in FIELDS {
        let s = pin[key].as_str().unwrap_or_default();
        values[key] = json!(hash(s));
        text.push(s);
    }
    (hash(&text.join("\n--\n")), values)
}
pub(super) fn whole(a: &Value, b: &Value) -> bool {
    let a = a.as_str().unwrap_or_default();
    if !a.chars().take(200).any(char::is_alphanumeric) {
        return true;
    }
    let b = b.as_str().unwrap_or_default();
    if !b.chars().take(200).any(char::is_alphanumeric) {
        return false;
    }
    if ["<li>", "<cite"]
        .iter()
        .any(|tag| a.matches(tag).count() != b.matches(tag).count())
    {
        return false;
    }
    !(a.trim_end().ends_with(['.', '!', '?', '。', '！', '？'])
        && b.trim_end().ends_with(char::is_alphanumeric)
        && b.encode_utf16().count() * 4 < a.encode_utf16().count())
}
pub(super) fn queued(
    mut pin: Value,
    stored: &Value,
    locales: &[&str],
    force: bool,
) -> Option<Value> {
    let (source, fields) = hashes(&pin);
    let mut due = vec![];
    let mut states = json!({});
    let mut changed = json!({});
    for &locale in locales {
        let prev = &stored[locale];
        let state = if prev.is_null() {
            "missing"
        } else if prev["sourceHash"].as_str().map(str::trim) != Some(&source) {
            if prev["fieldHashes"].is_object() {
                changed[locale] = json!(
                    FIELDS
                        .into_iter()
                        .filter(|key| prev["fieldHashes"][*key] != fields[*key])
                        .collect::<Vec<_>>()
                );
            }
            "outdated"
        } else if FIELDS.iter().any(|&key| !whole(&pin[key], &prev[key])) {
            "incomplete"
        } else if force {
            "current"
        } else {
            continue;
        };
        states[locale] = json!(state);
        due.push(locale);
    }
    if due.is_empty() {
        return None;
    }
    pin.as_object_mut()?.retain(|_, v| !v.is_null() && v != "");
    pin["sourceHash"] = json!(source);
    pin["locales"] = json!(due);
    pin["states"] = states;
    pin["changed"] = changed;
    Some(pin)
}
pub(super) fn merged(
    pin: &Value,
    old: &Value,
    submitted: &Value,
) -> std::result::Result<Value, &'static str> {
    let (source, fields) = hashes(pin);
    if submitted["sourceHash"] != source {
        return Err("Pin changed since export or hash not supplied");
    }
    let mut result = json!({});
    for key in FIELDS {
        let field = if submitted.get(key).is_none()
            && old["fieldHashes"][key] == fields[key]
            && whole(&pin[key], &old[key])
        {
            &old[key]
        } else {
            &submitted[key]
        };
        if key == "title" {
            let title = field
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or("Missing title")?;
            result[key] = json!(title.chars().take(500).collect::<String>());
        } else if pin[key].as_str().is_some_and(|s| !s.is_empty())
            && field
                .as_str()
                .is_some_and(|s| s.chars().any(char::is_alphanumeric))
        {
            result[key] = field.clone();
        }
    }
    result["sourceHash"] = json!(source);
    result["fieldHashes"] = fields;
    Ok(result)
}
