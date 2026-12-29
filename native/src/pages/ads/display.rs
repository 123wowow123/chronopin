// Placement copy is never accepted from request parameters. Program names
// and all 16 translations are a snapshot of the existing message catalogs.
use super::*;
use std::sync::LazyLock;
static MESSAGES: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("messages.json")).unwrap());
pub(super) fn unit(raw: &Value, slot: &str) -> Option<Value> {
    if !matches!(slot, "timeline-side" | "pin-side" | "pin-bottom") {
        return None;
    }
    let id = raw[slot].as_str()?.trim();
    ((6..=20).contains(&id.len()) && id.bytes().all(|n| n.is_ascii_digit()))
        .then(|| json!({"client":"ca-pub-4845333369058390","slot":id}))
}
fn urgency(raw: &str, m: &Value) -> String {
    let Some((kind, n)) = raw.split_once(':') else {
        return String::new();
    };
    if n.len() > 3 || !n.bytes().all(|n| n.is_ascii_digit()) || n.parse::<u16>().unwrap_or(0) == 0 {
        return String::new();
    }
    match kind {
        "left" => field(m, "urgencyLeft").replace("{count}", n),
        "low" => field(m, "urgencyLow").replace("{days}", n),
        _ => String::new(),
    }
}
pub(super) fn decorate(ads: &mut [Value], lang: &str) -> Value {
    let m = &MESSAGES[lang];
    let mut disclosures = vec![];
    let mut disclose = |key: &str| {
        let value = field(m, key).to_owned();
        if !disclosures.contains(&value) {
            disclosures.push(value)
        }
    };
    for ad in ads {
        let kind = field(ad, "kind");
        let program = &m[field(ad, "program")];
        let title = ad["title"]
            .as_str()
            .or_else(|| program["title"].as_str())
            .unwrap_or_else(|| field(ad, "program"));
        let mut body = field(ad, "body").to_owned();
        let cta = match kind {
            "sponsored" => field(&m["sponsoredProgram"], "cta"),
            "lego" => {
                body = field(m, "legoBody").into();
                disclose("awinDisclosure");
                field(m, "seeOnBrkox")
            }
            "hunting" => {
                body = field(m, "huntingBody").into();
                field(m, "seeOnTidewe")
            }
            "business" => {
                body = field(m, "businessBody").into();
                field(m, "seeOnWbfs")
            }
            "watch" | "sneaker" => {
                body = if kind == "watch" {
                    field(m, "watchBody").replace("{brand}", title)
                } else {
                    field(ad, "brand").into()
                };
                disclose("ebayDisclosure");
                field(m, "seeOnEbay")
            }
            "product" => {
                disclose("amazonDisclosure");
                body = urgency(field(ad, "urgency"), m);
                if body.is_empty() {
                    let mut info = vec![];
                    if let Some(label) = ad["holiday"].as_str().or_else(|| ad["brand"].as_str()) {
                        info.push(label.to_owned())
                    }
                    if let Some(rating) = ad["rating"].as_f64() {
                        info.push(format!("★ {rating:.1}"))
                    }
                    body = info.join(" · ");
                }
                field(m, "seeOnAmazon")
            }
            _ => {
                body = field(program, "body").into();
                if Url::parse(field(ad, "url")).ok().is_some_and(|url| {
                    url.domain()
                        .is_some_and(|d| d.starts_with("www.amazon.") || d.starts_with("amazon."))
                }) {
                    disclose("amazonDisclosure")
                }
                field(program, "cta")
            }
        };
        let image = ad["imageUrl"]
            .as_str()
            .map(String::from)
            .or_else(|| image_url(ad));
        let copy = json!({"title":title,"description":body,"cta":cta,"image":image});
        ad["display"] = copy;
    }
    json!({"label":m["sponsored"],"disclosures":disclosures})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_localized_copy() {
        for &(lang, _) in locale::LANGUAGES {
            let mut ads = vec![
                json!({"kind":"product","urgency":"left:7"}),
                json!({"kind":"sponsored","title":"X","body":"Y","program":"sponsored"}),
                json!({"kind":"bonus","program":"prime"}),
            ];
            let labels = decorate(&mut ads, lang);
            assert!(labels["label"].is_string(), "{lang}");
            assert_eq!(labels["disclosures"].as_array().unwrap().len(), 1);
            assert!(
                field(&ads[0]["display"], "description").contains('7'),
                "{lang}"
            );
            assert_eq!(ads[1]["display"]["title"], "X");
            assert!(ads[2]["display"]["title"].is_string());
        }
        assert!(unit(&json!({"pin-side":"123456"}), "pin-side").is_some());
        assert!(unit(&json!({"pin-side":"123456?bad"}), "pin-side").is_none());
        assert!(unit(&json!({"drawer":"123456"}), "drawer").is_none());
    }
}
