use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
fn words(raw: &str) -> Vec<String> {
    static FRACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\s*/\s*(\d+)").unwrap());
    let s = raw
        .replace(['™', '®', '©', '℠'], " ")
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    FRACTION
        .replace_all(&s, "${1}fraction$2")
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .map(|s| s.trim_matches('.'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub(super) fn exact(product: &str, title: &str) -> bool {
    static EXCLUSIONS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(for|fits|compatible|replacement|case|cover|band|strap|charger|cable|protector|skin|sticker|decal|stand|mount|holder|adapter|box only|empty box|no box|parts|broken|repair|lot|bundle|toys?|diecast|die cast|miniatures?|replica|figures?|figurines?|rc|remote control|kids|children|hot wheels|matchbox|lego|plush)\b|\b1(?: |fraction)(12|18|24|32|36|43|64)\b").unwrap()
    });
    let product = words(product);
    let title = words(title);
    let wanted = product
        .iter()
        .filter(|s| {
            !matches!(
                s.as_str(),
                "a" | "an" | "and" | "the" | "of" | "x" | "with" | "edition"
            )
        })
        .collect::<Vec<_>>();
    if wanted.is_empty() || !wanted.into_iter().all(|s| title.contains(s)) {
        return false;
    }
    let full = format!(" {} ", product.join(" "));
    EXCLUSIONS
        .find_iter(&title.join(" "))
        .all(|m| full.contains(&format!(" {} ", m.as_str())))
}
