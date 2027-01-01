// Pin detail and the city guide share the same published menus. On guide
// cards the selected section is compact and starts with the signature dish.
use super::*;

fn drinks(category: &str) -> bool {
    static DRINK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(drinks?|beverages?|cocktails?|beers?|wines?|spirits|alcohol|coffee|tea)\b",
        )
        .unwrap()
    });
    DRINK.is_match(category) && !category.to_ascii_lowercase().starts_with("food")
}
fn source(out: &mut String, url: &str, title: &str) {
    if safe_url(url) {
        let _ = write!(
            out,
            r#"<a href="{}" target="_blank" rel="noopener noreferrer">{} ↗</a>"#,
            esc(url),
            esc(title)
        );
    }
}
fn price(item: &Value, menu: &Value) -> String {
    if !field(item, "priceLabel").is_empty() {
        return esc(field(item, "priceLabel"));
    }
    let Some(amount) = item["price"].as_f64() else {
        return "Price not published".into();
    };
    let symbol = match field(menu, "currency") {
        "" | "USD" => "$".to_string(),
        "EUR" => "€".into(),
        "GBP" => "£".into(),
        "JPY" => "¥".into(),
        "CAD" => "CA$".into(),
        "AUD" => "A$".into(),
        code => format!("{} ", esc(code)),
    };
    if amount.fract() == 0.0 {
        format!("{symbol}{amount:.0}")
    } else {
        format!("{symbol}{amount:.2}")
    }
}

fn tabs(out: &mut String, label: &str, names: &[&str], selected: usize, categories: bool) {
    if names.len() < 2 {
        return;
    }
    let (role, child, attr) = if categories {
        ("group", "button", "aria-pressed")
    } else {
        ("tablist", "tab", "aria-selected")
    };
    let _ = write!(
        out,
        r#"<div class="dish-tabs" role="{role}" aria-label="{}">"#,
        esc(label)
    );
    for (i, name) in names.iter().enumerate() {
        let _ = write!(
            out,
            r#"<button type="button" role="{child}" {attr}="{}">{}</button>"#,
            selected == i,
            esc(name)
        );
    }
    out.push_str("</div>");
}
fn menu_content(
    out: &mut String,
    menu: &Value,
    compact: bool,
    discount: bool,
    prefer_drinks: bool,
) {
    let title = if discount {
        "Specials menu"
    } else {
        field(menu, "label")
    };
    let _ = write!(
        out,
        r#"<div class="dish-heading"><b>{}{}</b>"#,
        esc(title),
        if compact && menu["coverage"] == "sample" {
            " · selected items"
        } else {
            ""
        }
    );
    let document = field(menu, "documentUrl");
    source(
        out,
        if document.is_empty() {
            field(menu, "url")
        } else {
            document
        },
        if compact {
            "Published menu"
        } else {
            "Restaurant’s original menu"
        },
    );
    out.push_str("</div>");
    if !field(menu, "note").is_empty() {
        let _ = write!(out, "<small>{}</small>", esc(field(menu, "note")));
    }
    let mut groups = Vec::<(&str, Vec<&Value>)>::new();
    for item in items(menu, "items") {
        let cat = match field(item, "category") {
            "" => "Menu",
            c => c,
        };
        if let Some(group) = groups.iter_mut().find(|g| g.0 == cat) {
            group.1.push(item)
        } else {
            groups.push((cat, vec![item]))
        }
    }
    groups.sort_by_key(|(cat, _)| (drinks(cat), !cat.to_ascii_lowercase().starts_with("food")));
    let names = groups.iter().map(|g| g.0).collect::<Vec<_>>();
    let initial = names
        .iter()
        .position(|c| prefer_drinks && drinks(c))
        .unwrap_or_default();
    out.push_str(r#"<div class="dish-groups">"#);
    tabs(out, &format!("{title} sections"), &names, initial, compact);
    for (cat, mut dishes) in groups {
        out.push_str(r#"<div class="dish-panel">"#);
        if compact {
            dishes.sort_by_key(|item| item["iconic"] != true)
        } else {
            let _ = write!(out, r#"<h4>{} · {:02}</h4>"#, esc(cat), dishes.len());
        }
        let _ = write!(out, r#"<ul aria-label="{} items">"#, esc(cat));
        for item in &dishes {
            let name = field(item, "name").trim();
            out.push_str("<li><div>");
            if name.is_empty() || name.encode_utf16().count() > 500 {
                out.push_str(&esc(name));
            } else {
                let _ = write!(
                    out,
                    r#"<button type="button" data-rate-dish="{}" aria-haspopup="dialog" aria-controls="dish-reviews">{} <span>☆</span></button>"#,
                    esc(name),
                    esc(name)
                );
                let mut seen = std::collections::HashSet::new();
                for image in std::iter::once(&item["image"]).chain(items(item, "images")) {
                    let src = field(image, "src");
                    if !(safe_url(src) || src.starts_with("/restaurant-images/"))
                        || !seen.insert(src)
                    {
                        continue;
                    }
                    let _ = write!(
                        out,
                        r#"<template data-dish-photo><figure><img src="{}" loading="lazy" referrerpolicy="no-referrer" alt="{}"><figcaption>{} "#,
                        esc(&published_image(src)),
                        esc(name),
                        esc(field(image, "caption"))
                    );
                    source(out, field(image, "sourceUrl"), field(image, "credit"));
                    out.push_str("</figcaption></figure></template>");
                }
            }
            if !field(item, "note").is_empty() {
                let _ = write!(out, "<small>{}</small>", esc(field(item, "note")));
            }
            let reviews = items(item, "reviews");
            if !reviews.is_empty() {
                let _ = write!(
                    out,
                    "<details hidden><summary>Reviews ({})</summary>",
                    reviews.len()
                );
                for review in reviews {
                    let _ = write!(
                        out,
                        r#"<small class="dish-source"><b>{}</b> <time>{}</time> "#,
                        esc(field(review, "provider")),
                        esc(field(review, "publishedDate"))
                    );
                    if let Some(score) = review["inferredRating"]
                        .as_f64()
                        .filter(|s| (0.0..=5.0).contains(s))
                    {
                        let _ = write!(
                            out,
                            r#"<span data-estimate="{score}" title="Estimated from the review text">☆ ≈ {score:.1}/5</span>"#
                        );
                    }
                    let _ = write!(out, "<q>{}</q> ", esc(field(review, "quote")));
                    let title = match field(review, "title") {
                        "" => field(review, "provider"),
                        title => title,
                    };
                    source(out, field(review, "sourceUrl"), title);
                    out.push_str("</small>");
                }
                out.push_str("</details>");
            }
            let _ = write!(
                out,
                "</div><strong>{}{}</strong></li>",
                price(item, menu),
                if item["iconic"] == true {
                    "<em>Iconic</em>"
                } else {
                    ""
                }
            );
        }
        out.push_str("</ul>");
        if compact && dishes.len() > 6 {
            let _ = write!(
                out,
                r#"<button type="button" class="dish-expand" aria-expanded="false">Show all {} items</button>"#,
                dishes.len()
            );
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
    if !compact || items(menu, "items").is_empty() {
        let pages = items(menu, "pages")
            .iter()
            .filter(|p| {
                let src = field(p, "src");
                safe_url(src) || src.starts_with("/restaurant-images/")
            })
            .collect::<Vec<_>>();
        let labels = pages
            .iter()
            .enumerate()
            .map(|(i, p)| match field(p, "label") {
                "" => format!("Page {}", i + 1),
                s => s.into(),
            })
            .collect::<Vec<String>>();
        out.push_str("<div>");
        tabs(
            out,
            &format!("{title} pages"),
            &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            0,
            false,
        );
        for (page, label) in pages.iter().zip(labels) {
            let src = esc(&published_image(field(page, "src")));
            let _ = write!(
                out,
                r#"<div class="dish-panel"><a href="{src}" target="_blank" rel="noopener noreferrer"><img loading="lazy" referrerpolicy="no-referrer" src="{src}" alt="{}"></a></div>"#,
                esc(&label)
            );
        }
        out.push_str("</div>");
    }
}
fn render(
    out: &mut String,
    menus: Vec<&Value>,
    prefer: bool,
    discount: bool,
    profile: Option<&Value>,
    extra: &[&Value],
) {
    if menus.is_empty() {
        return;
    }
    let mut labels = menus.iter().map(|m| field(m, "label")).collect::<Vec<_>>();
    let initial = menus
        .iter()
        .position(|m| {
            prefer
                && (drinks(field(m, "label"))
                    || (!items(m, "items").is_empty()
                        && items(m, "items")
                            .iter()
                            .all(|d| drinks(field(d, "category")))))
        })
        .unwrap_or_default();
    if let Some(p) = profile {
        let _ = write!(
            out,
            r#"<section id="restaurant-menu" class="dish-menu" lang="en" aria-label="Menu and specials"><small>{}</small><h2>Menu &amp; specials</h2>"#,
            esc(field(p, "name"))
        );
        if !field(p, "checkedAt").is_empty() {
            let _ = write!(out, "<small>Checked {}</small>", esc(field(p, "checkedAt")));
        }
    } else {
        out.push_str(r#"<div class="dish-menu">"#)
    }
    if !extra.is_empty() {
        labels.push("Specials")
    }
    tabs(
        out,
        "Restaurant menus and specials",
        &labels,
        initial,
        false,
    );
    for menu in menus {
        out.push_str(r#"<div class="dish-panel">"#);
        menu_content(out, menu, profile.is_none(), discount, prefer);
        out.push_str("</div>");
    }
    if !extra.is_empty() {
        out.push_str(r#"<div class="dish-panel">"#);
        for s in extra {
            let _ = write!(
                out,
                "<h4>{}</h4><small>{}</small><p>{}</p>",
                esc(field(s, "title")),
                esc(field(s, "schedule")),
                esc(field(s, "description"))
            );
            for condition in items(s, "conditions").iter().filter_map(Value::as_str) {
                let _ = write!(out, "<small>{}</small>", esc(condition));
            }
            source(out, field(s, "sourceUrl"), "Offer details");
        }
        out.push_str("</div>");
    }
    if profile.is_some() {
        out.push_str("<small>Prices use each menu’s currency. Times are local to the restaurant. Confirm availability before visiting.</small></section>")
    } else {
        out.push_str("</div>")
    }
}
pub(in crate::pages) fn card(out: &mut String, data: &Value, offer: &Value, prefer: bool) {
    let discount = offer.is_object();
    let menus = if discount {
        vec![offer]
    } else {
        items(data, "menus").iter().collect()
    };
    render(out, menus, prefer, discount, None, &[]);
}
fn selected<'a>(base: &'a Value, venue: &'a Value) -> Vec<&'a Value> {
    let mut menus: Vec<&Value> = vec![];
    for menu in items(base, "menus").iter().chain(items(venue, "menus")) {
        if items(menu, "items").is_empty()
            && items(menu, "pages").is_empty()
            && menu["coverage"] != "link"
        {
            continue;
        }
        if let Some(m) = menus.iter_mut().find(|m| m["label"] == menu["label"]) {
            *m = menu
        } else {
            menus.push(menu)
        }
    }
    menus
}
pub(super) fn dishes(base: &Value, venue: &Value) -> (Vec<String>, bool) {
    let menus = selected(base, venue);
    // Use exactly the displayed menus, including a venue's replacements.
    let mut seen = std::collections::HashSet::new();
    let names = menus
        .iter()
        .flat_map(|menu| items(menu, "items"))
        .map(|item| field(item, "name").trim())
        .filter(|name| !name.is_empty() && name.encode_utf16().count() <= 120 && seen.insert(*name))
        .map(str::to_owned)
        .collect();
    let has_items = menus
        .iter()
        .flat_map(|menu| items(menu, "items"))
        .any(|item| {
            let name = field(item, "name").trim();
            !name.is_empty() && name.encode_utf16().count() <= 500
        });
    (names, has_items)
}

pub(in crate::pages) fn article(out: &mut String, p: &Value, signals: &Value) {
    let data = &signals["restaurant"];
    let venue = &signals["venue"];
    let base = &data["menu"];
    let profile = if venue.is_object() { venue } else { base };
    let today = Utc::now().date_naive().to_string();
    let specials = items(profile, "specials")
        .iter()
        .filter(|s| {
            field(s, "validFrom") <= today.as_str()
                && (field(s, "validThrough").is_empty()
                    || field(s, "validThrough") >= today.as_str())
        })
        .collect::<Vec<_>>();
    render(
        out,
        selected(base, venue),
        false,
        false,
        Some(profile),
        &specials,
    );

    let details = if data["details"].is_object() {
        &data["details"]
    } else {
        venue
    };
    let restaurant = items(p, "categories").iter().any(|v| v == "Food")
        && items(p, "tags").iter().any(|tag| {
            matches!(
                field(tag, "name").to_ascii_lowercase().as_str(),
                "restaurants" | "restaurant" | "restaurant opening"
            )
        });
    if !restaurant && !details.is_object() {
        return;
    }
    let name = details["name"]
        .as_str()
        .or_else(|| p["company"].as_str())
        .unwrap_or(field(p, "title"));
    let _ = write!(
        out,
        r#"<section class="pin-insight dish-menu" id="restaurant-details" lang="en" aria-labelledby="restaurant-details-title"><small>{}</small><h2 id="restaurant-details-title">Plan your visit</h2><dl class="pi-visit">"#,
        esc(name)
    );
    let price = field(data, "priceRange");
    if (1..=4).contains(&price.len()) && price.bytes().all(|b| b == b'$') {
        let _ = write!(out, "<div><dt>Price range</dt><dd>{price}</dd></div>");
    }
    if details["kidsFriendly"] == true {
        out.push_str("<div><dt>Atmosphere</dt><dd>Kids friendly</dd></div>");
    }
    out.push_str("<div><dt>Website</dt><dd>");
    let url = field(details, "websiteUrl");
    if safe_url(url)
        && let Ok(page) = Url::parse(url)
    {
        source(
            out,
            url,
            page.host_str()
                .unwrap_or("Website")
                .trim_start_matches("www."),
        );
    } else {
        out.push_str("<small>Not verified yet</small>");
    }
    out.push_str("</dd></div><div><dt>Phone</dt><dd>");
    let phone = field(details, "phone");
    let digits = phone
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '+')
        .collect::<String>();
    if digits.chars().any(|c| c.is_ascii_digit()) {
        let _ = write!(out, r#"<a href="tel:{digits}">{}</a>"#, esc(phone));
    } else {
        out.push_str("<small>Phone not verified yet</small>");
    }
    out.push_str("</dd></div><div><dt>Opening days &amp; hours</dt><dd>");
    if items(details, "openingHours").is_empty() {
        out.push_str("<small>Hours not verified yet</small>");
    } else {
        out.push_str("<ul>");
        for day in items(details, "openingHours") {
            let _ = write!(
                out,
                "<li><b>{}</b><span>{}</span></li>",
                esc(field(day, "days")),
                esc(field(day, "hours"))
            );
        }
        out.push_str("</ul><small>Times are local to the restaurant.</small>");
    }
    if !field(details, "hoursNote").is_empty() {
        let _ = write!(out, "<small>{}</small>", esc(field(details, "hoursNote")));
    }
    out.push_str("</dd></div></dl>");
    source(out, field(details, "reservationUrl"), "Reservations");
    source(
        out,
        field(details, "detailsSourceUrl"),
        "Restaurant’s contact and hours",
    );
    for entry in items(details, "additionalSources") {
        source(out, field(entry, "url"), field(entry, "label"));
    }
    if !field(details, "checkedAt").is_empty() {
        let _ = write!(
            out,
            "<small>Checked {}</small>",
            esc(field(details, "checkedAt"))
        );
    }
    out.push_str("</section>");
}

#[test]
fn details_keep_menu_names_hours_and_sanitized_phone_links() {
    let signals = json!({"restaurant":{"priceRange":"$$","menu":{"menus":[{"label":"Dinner","items":[{"name":"Dish"}]}]},"details":{"phone":"+1 222-555-0123","name":"Café & Tea","websiteUrl":"javascript:bad","openingHours":[{"days":"M–F","hours":"<hours>"}]}}});
    let mut out = String::new();
    article(&mut out, &json!({}), &signals);
    for expected in [
        "Plan your visit",
        "tel:+12225550123",
        "Café &amp; Tea",
        "&lt;hours&gt;",
        "$$",
        "Dish",
    ] {
        assert!(out.contains(expected), "{expected}");
    }
    assert!(!out.contains("javascript:"));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_dishes_keep_their_photo_and_reviews_for_the_shared_dialog() {
        let menu = json!({"label":"Menu","items":[{"name":"Surf & turf","image":{"src":"https://img.chronopin.com/thumb/taco.webp"},"reviews":[{"provider":"Local","quote":"A crisp taco"}]}]});
        let mut out = String::new();
        card(&mut out, &Value::Null, &menu, false);
        assert!(out.contains(r#"data-rate-dish="Surf &amp; turf""#));
        assert!(out.contains("data-dish-photo") && out.contains("/thumb/taco.webp"));
        assert!(out.contains("<details hidden>") && out.contains("A crisp taco"));
    }

    #[test]
    fn food_and_drink_sections_are_safe_and_prioritize_signature_dishes() {
        let menu = json!({"label":"Menu","url":"javascript:alert(0)","items":[{"category":"Food","name":"Regular"},{"category":"Cocktails","name":"Drink"},{"category":"Food","name":"<Dish>","iconic":true,"price":11.50}]});
        let mut out = String::new();
        card(&mut out, &Value::Null, &menu, true);
        assert!(out.contains(r#"aria-pressed="true">Cocktails"#));
        assert!(out.find("&lt;Dish&gt;").unwrap() < out.find("Regular").unwrap());
        assert!(out.contains("$11.50") && !out.contains("javascript:"));
    }
}
