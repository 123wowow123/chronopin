use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub(super) const LANGUAGES: [&str; 16] = [
    "en", "es", "fr", "de", "ja", "zh", "ko", "hi", "ar", "th", "it", "ru", "pt", "ms", "vi", "id",
];
pub(super) fn hash(v: &Value) -> String {
    hex::encode(Sha256::digest(json!([v["title"], v["body"]]).to_string()))
}
pub(crate) fn translation(text: &Value, source: &Value) -> Option<Value> {
    let title = text["title"].as_str()?;
    let body = text["body"].as_str()?;
    if title.trim().is_empty()
        || title.encode_utf16().count() > 240
        || body.encode_utf16().count() > 560
        || source["body"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .is_empty()
            != body.trim().is_empty()
    {
        return None;
    }
    Some(json!({"title":title.trim(),"body":body.trim()}))
}
pub(super) fn export(mut src: Value) -> Value {
    let mut translations = json!({});
    let mut missing = vec![];
    let mut locales = vec![];
    for lang in LANGUAGES {
        locales.push(lang);
        if let Some(t) = translation(&src["translations"][lang], &src) {
            translations[lang] = t
        } else {
            missing.push(lang)
        }
    }
    src["translations"] = translations;
    src["sourceHash"] = hash(&src).into();
    src["locales"] = json!(locales);
    src["missingLocales"] = json!(missing);
    src
}
