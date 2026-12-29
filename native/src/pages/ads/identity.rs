use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
pub(super) fn words(name: &str) -> String {
    let normalized = name
        .to_lowercase()
        .replace('&', " and ")
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>();
    let words = normalized
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            !matches!(
                *w,
                "" | "inc"
                    | "incorporated"
                    | "corp"
                    | "corporation"
                    | "co"
                    | "company"
                    | "ltd"
                    | "limited"
                    | "llc"
                    | "plc"
                    | "gmbh"
                    | "ag"
                    | "sa"
                    | "group"
                    | "holdings"
                    | "the"
            )
        })
        .collect::<Vec<_>>();
    words.join(" ")
}
pub(super) fn brand(name: &str) -> String {
    let text = words(name);
    if text.starts_with("bandai ") {
        "bandai".into()
    } else {
        text
    }
}
pub(super) fn same(a: &str, b: &str) -> bool {
    let prefix = |a: &str, b: &str| {
        a.strip_prefix(b)
            .is_some_and(|s| s.is_empty() || s.starts_with(' '))
    };
    !a.is_empty() && !b.is_empty() && (prefix(a, b) || prefix(b, a))
}
