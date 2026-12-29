use super::*;
use std::collections::HashSet;

fn text(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| s.encode_utf16().count() <= 10000)
}
fn named(v: &Value) -> bool {
    text(v) && !v.as_str().unwrap_or("").trim().is_empty()
}
fn url(v: &Value) -> bool {
    text(v)
        && Url::parse(v.as_str().unwrap_or("")).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
pub(super) fn blob(v: &Value) -> bool {
    url(v)
        && Url::parse(v.as_str().unwrap_or("")).is_ok_and(|u| {
            u.scheme() == "https"
                && u.port().is_none()
                && matches!(
                    u.host_str(),
                    Some("img.chronopin.com" | "chronopin.blob.core.windows.net")
                )
        })
}
fn asset(v: &Value) -> bool {
    url(v)
        || v.as_str()
            .and_then(|s| s.strip_prefix("/restaurant-images/"))
            .and_then(|s| s.rsplit_once('.'))
            .is_some_and(|(n, x)| {
                matches!(x, "webp" | "jpg" | "png" | "jpeg")
                    && !n.is_empty()
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
            })
}
fn date(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|d| d.len() == 10 && d.parse::<NaiveDate>().is_ok_and(|n| n.to_string() == d))
}
fn clock(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() == 5 && chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok())
}
fn list(v: &Value, n: usize) -> Result<&[Value]> {
    v.as_array()
        .filter(|a| a.len() <= n)
        .map(Vec::as_slice)
        .ok_or(BAD)
}
fn optional<'a>(v: &'a Value, k: &str, n: usize) -> Result<&'a [Value]> {
    match v.get(k) {
        Some(a) => list(a, n),
        None => Ok(&[]),
    }
}
fn keys(v: &Value, fields: &str, f: fn(&Value) -> bool) -> bool {
    fields.split_whitespace().all(|k| v.get(k).is_none_or(f))
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}
fn menus(p: &Value, regional: bool) -> Result<()> {
    check(
        url(&p["pinSourceUrl"])
            && named(&p["name"])
            && date(&p["checkedAt"])
            && keys(p, "address neighborhood", text)
            && keys(p, "websiteUrl", url),
    )?;
    if regional {
        check(named(&p["address"]) && named(&p["neighborhood"]) && url(&p["websiteUrl"]))?
    }
    let menus = list(&p["menus"], 100)?;
    for m in menus {
        check(
            text(&m["label"])
                && url(&m["url"])
                && keys(m, "documentUrl", url)
                && keys(m, "note", text)
                && keys(m, "coverage", |v| {
                    matches!(v.as_str(), Some("published" | "sample" | "link"))
                })
                && keys(m, "currency", |v| {
                    v.as_str()
                        .is_some_and(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
                }),
        )?;
        for page in optional(m, "pages", 100)? {
            check(
                asset(&page["src"])
                    && keys(page, "label", text)
                    && ["width", "height"]
                        .iter()
                        .all(|&k| page[k].as_f64().is_some_and(|d| d > 0.)),
            )?
        }
        for i in list(&m["items"], 1000)? {
            check(
                named(&i["name"])
                    && keys(i, "category note priceLabel", text)
                    && keys(i, "price", |v| v.as_f64().is_some_and(|x| x >= 0.))
                    && keys(i, "iconic", Value::is_boolean),
            )?;
            for r in optional(i, "reviews", 6)? {
                check(
                    named(&r["provider"])
                        && named(&r["title"])
                        && url(&r["sourceUrl"])
                        && field(r, "sourceUrl").starts_with("https://")
                        && named(&r["quote"])
                        && field(r, "quote").encode_utf16().count() <= 300
                        && r.get("publishedDate")
                            .is_some_and(|v| v.is_null() || date(v))
                        && date(&r["checkedAt"]),
                )?
            }
            for img in i.get("image").into_iter().chain(optional(i, "images", 10)?) {
                check(
                    asset(&img["src"])
                        && named(&img["caption"])
                        && named(&img["credit"])
                        && url(&img["sourceUrl"]),
                )?
            }
        }
    }
    for s in list(&p["specials"], 50)? {
        check(
            matches!(field(s, "kind"), "lunch" | "other")
                && named(&s["title"])
                && text(&s["description"])
                && url(&s["sourceUrl"])
                && keys(s, "schedule menuLabel", text)
                && keys(s, "discounted limitedTime", Value::is_boolean)
                && keys(s, "validFrom validThrough", date),
        )?;
        for k in ["conditions", "excludedMenuItems"] {
            check(optional(s, k, 100)?.iter().all(text))?
        }
        if s["limitedTime"] == true {
            check(date(&s["validFrom"]) && date(&s["validThrough"]))?
        }
        check(
            s.get("validThrough").is_none() || field(s, "validFrom") <= field(s, "validThrough"),
        )?;
        check(
            field(s, "menuLabel").is_empty() || menus.iter().any(|m| m["label"] == s["menuLabel"]),
        )?;
        if let Some(a) = s.get("availability") {
            let windows = list(&a["windows"], 50)?;
            check(
                !windows.is_empty()
                    && keys(a, "excludesHolidays", Value::is_boolean)
                    && optional(a, "excludedDates", 1000)?.iter().all(date),
            )?;
            if let Some(d) = a.get("holidayCalendarThrough") {
                check(a["excludesHolidays"] == true && date(d))?
            }
            for w in windows {
                let days = list(&w["days"], 7)?;
                let mut seen = HashSet::new();
                check(
                    !days.is_empty()
                        && days
                            .iter()
                            .all(|d| d.as_u64().is_some_and(|n| n < 7 && seen.insert(n)))
                        && clock(&w["start"])
                        && (clock(&w["end"]) || w["end"] == "24:00")
                        && w["start"] != w["end"],
                )?
            }
        }
    }
    if let Some(r) = p.get("review") {
        check(
            r["score"]
                .as_f64()
                .is_some_and(|n| (0.0..=5.0).contains(&n))
                && r["count"].as_u64().is_some()
                && text(&r["provider"])
                && url(&r["sourceUrl"])
                && date(&r["checkedAt"]),
        )?
    }
    for photo in optional(p, "photos", 20)? {
        check(blob(&photo["src"]) && named(&photo["credit"]))?
    }
    for photo in p.get("photo").into_iter().chain(items(p, "photos")) {
        check(
            url(&photo["src"])
                && named(&photo["alt"])
                && text(&photo["credit"])
                && url(&photo["sourceUrl"])
                && url(&photo["originalUrl"])
                && date(&photo["checkedAt"]),
        )?
    }
    if let Some(l) = p.get("location") {
        check(
            l["latitude"].as_f64().is_some_and(|n| n.abs() <= 90.)
                && l["longitude"].as_f64().is_some_and(|n| n.abs() <= 180.)
                && url(&l["sourceUrl"])
                && date(&l["checkedAt"]),
        )?
    }
    if let Some(l) = p.get("lunchNote") {
        check(text(&l["text"]) && url(&l["sourceUrl"]))?
    }
    Ok(())
}
fn photo(v: &Value) -> bool {
    text(&v["imageCredit"])
        && keys(v, "imageSourceUrl", url)
        && v.get("image").is_some_and(|i| {
            i.is_null() || (blob(i) && named(&v["imageCredit"]) && url(&v["imageSourceUrl"]))
        })
}
pub(super) fn profile(p: &Value, special: bool, region: Option<&str>) -> Result<()> {
    check(
        url(&p["pinSourceUrl"])
            && keys(p, "kidsFriendly", Value::is_boolean)
            && p.to_string().len() <= 1000000,
    )?;
    if special {
        check(region.is_none_or(|s| guides::PLACES.contains_key(s)))?;
        return menus(p, region.is_some());
    }
    check(
        ["menu", "details", "tile"]
            .iter()
            .any(|&k| p.get(k).is_some()),
    )?;
    for k in ["menu", "details"] {
        if let Some(v) = p.get(k) {
            check(
                url(&v["pinSourceUrl"])
                    && source_key(field(v, "pinSourceUrl")) == source_key(field(p, "pinSourceUrl")),
            )?
        }
    }
    if let Some(m) = p.get("menu") {
        menus(m, false)?
    }
    if let Some(d) = p.get("details") {
        check(
            named(&d["name"])
                && date(&d["checkedAt"])
                && d.get("websiteUrl").is_some_and(|v| v.is_null() || url(v))
                && d.get("phone").is_some_and(|v| v.is_null() || text(v))
                && keys(d, "hoursNote", |v| v.is_null() || text(v))
                && keys(d, "detailsSourceUrl reservationUrl", url)
                && keys(d, "kidsFriendly", Value::is_boolean),
        )?;
        for h in list(&d["openingHours"], 100)? {
            check(text(&h["days"]) && text(&h["hours"]))?
        }
        for s in optional(d, "additionalSources", 100)? {
            check(text(&s["label"]) && url(&s["url"]))?
        }
    }
    if let Some(t) = p.get("tile") {
        check(
            guides::PLACES.contains_key(field(t, "regionSlug"))
                && matches!(field(t, "kind"), "top" | "opening")
                && named(&t["slug"])
                && named(&t["name"])
                && url(&t["websiteUrl"])
                && date(&t["checkedAt"])
                && photo(t),
        )?;
        check(
            [
                "neighborhood",
                "cuisine",
                "description",
                "address",
                "recognition",
                "priceRange",
            ]
            .iter()
            .all(|&k| text(&t[k])),
        )?;
        let price = field(t, "priceRange");
        check(
            price.len() <= 4
                && price.bytes().all(|b| b == b'$')
                && keys(t, "imageNote", |v| v.is_null() || text(v))
                && keys(t, "day", date)
                && keys(
                    t,
                    "openingConfirmed kidsFriendly foodTruck foodCourt",
                    Value::is_boolean,
                )
                && keys(t, "iconicDish", named),
        )?;
        check(t["openingConfirmed"] != true || date(&t["day"]))?;
        check(
            t["kind"] == "top"
                || (t.get("iconicDish").is_none()
                    && t["foodTruck"] != true
                    && t["foodCourt"] != true),
        )?;
        check(t["foodTruck"] != true || t["foodCourt"] != true)?;
        check(t.get("stalls").is_none() || t["foodCourt"] == true)?;
        let mut slugs = HashSet::new();
        for s in optional(t, "stalls", 100)? {
            check(
                named(&s["name"])
                    && named(&s["slug"])
                    && slugs.insert(field(s, "slug"))
                    && text(&s["description"])
                    && text(&s["cuisine"])
                    && photo(s)
                    && keys(s, "websiteUrl", url)
                    && s.get("menuLabel").is_none_or(|label| {
                        items(&p["menu"], "menus")
                            .iter()
                            .any(|m| m["label"] == *label)
                    }),
            )?
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_branch_and_service_windows() {
        let mut p = json!({"pinSourceUrl":"https://example.org/cafe","name":"A","checkedAt":"2026-01-02","menus":[],"specials":[{"kind":"lunch","title":"Meal","description":"","sourceUrl":"https://example.org","availability":{"windows":[{"days":[0,1],"start":"23:00","end":"24:00"}]}}]});
        assert!(profile(&p, true, None).is_ok());
        assert!(profile(&p, true, Some("san-diego")).is_err());
        let mut content = json!({"pinSourceUrl":"https://www.example.org/cafe/","menu":p});
        assert!(profile(&content, false, None).is_ok());
        content["pinSourceUrl"] = "https://example.org/b".into();
        assert!(profile(&content, false, None).is_err());
        p["specials"][0]["availability"]["windows"][0]["days"] = json!([2, 2]);
        assert!(profile(&p, true, None).is_err());
    }
    #[test]
    fn limits_photo_origins() {
        assert!(blob(&json!("https://img.chronopin.com/thumb/x")));
        for s in [
            "http://img.chronopin.com/x",
            "https://img.chronopin.com.evil.invalid/",
            "https://img.chronopin.com:8989/x",
            "https://guest@img.chronopin.com/x",
        ] {
            assert!(!blob(&json!(s)))
        }
    }
}
