// Only the branches explicitly covered by the original promotions use these
// rules. Other branches still need their own resolved holiday calendar.
use super::*;
use chrono::Weekday;
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;
#[derive(PartialEq, Clone, Copy)]
enum Region {
    California,
    Taiwan,
    Japan,
}
fn branch(url: &str) -> Option<Region> {
    match url {
        "https://www.telefericbarcelona.com/lajolla"
        | "https://cloakandpetal.com/"
        | "https://www.opentable.com/restaurant/profile/2811"
        | "https://www.opentable.com/restaurant/profile/3973" => Some(Region::California),
        "https://osaka.hiltonjapan.co.jp/plans/restaurants/other/myplace-happyhour"
        | "https://www.herofield.com/bbq/tokyoprince/" => Some(Region::Japan),
        "https://www.smithandwollensky.com.tw/en/menu/taipei"
        | "https://www.smithandwollensky.com.tw/en/menu/taichung" => Some(Region::Taiwan),
        _ => None,
    }
}
fn holidays(region: Region, year: i32) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for year in year - 1..=year + 1 {
        let date = |m, d| NaiveDate::from_ymd_opt(year, m, d).unwrap();
        let mut dates = BTreeSet::new();
        let monday = |month, n: u32| {
            NaiveDate::from_weekday_of_month_opt(year, month, Weekday::Mon, n).unwrap()
        };
        let observed = |dates: &mut BTreeSet<NaiveDate>, day: NaiveDate, sat: bool| {
            dates.insert(day);
            if day.weekday() == Weekday::Sun {
                dates.insert(day + Duration::days(1));
            } else if sat && day.weekday() == Weekday::Sat {
                dates.insert(day - Duration::days(1));
            }
        };
        match region {
            Region::California => {
                for (m, d) in [(1, 1), (6, 19), (7, 4), (12, 25)] {
                    observed(&mut dates, date(m, d), true)
                }
                observed(&mut dates, date(3, 31), false);
                let june = date(6, 1);
                let memorial = june
                    - Duration::days(i64::from(
                        (june.weekday().num_days_from_monday() + 6) % 7 + 1,
                    ));
                let thanksgiving =
                    NaiveDate::from_weekday_of_month_opt(year, 11, Weekday::Thu, 4).unwrap();
                dates.extend([
                    monday(1, 3),
                    monday(2, 3),
                    memorial,
                    monday(9, 1),
                    date(11, 11),
                    thanksgiving,
                    thanksgiving + Duration::days(1),
                ]);
            }
            Region::Taiwan => {
                for (m, d) in [
                    (1, 1),
                    (2, 28),
                    (4, 4),
                    (5, 1),
                    (9, 28),
                    (10, 10),
                    (10, 25),
                    (12, 25),
                ] {
                    observed(&mut dates, date(m, d), true)
                }
                if let Some(days) =
                    crate::api::calendar::HOLIDAYS["days"][year.to_string()].as_object()
                {
                    for (key, list) in days {
                        let Ok(day) = format!("{year}-{key}").parse::<NaiveDate>() else {
                            continue;
                        };
                        for pair in arr(list).iter().filter(|pair| pair[1] == 1) {
                            match pair[0].as_str() {
                                Some("lunar-new-year") => {
                                    dates.extend((-2..=4).map(|d| day + Duration::days(d)))
                                }
                                Some("qingming" | "dragon-boat" | "mid-autumn") => {
                                    observed(&mut dates, day, false)
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            Region::Japan => {
                let equinox = |base: f64| {
                    (base + 0.242194 * f64::from(year - 1980) - f64::from((year - 1980) / 4))
                        .floor() as u32
                };
                dates.extend([
                    date(1, 1),
                    monday(1, 2),
                    date(2, 11),
                    date(2, 23),
                    date(3, equinox(20.8431)),
                    date(4, 29),
                    date(5, 3),
                    date(5, 4),
                    date(5, 5),
                    monday(7, 3),
                    date(8, 11),
                    monday(9, 3),
                    date(9, equinox(23.2488)),
                    monday(10, 2),
                    date(11, 3),
                    date(11, 23),
                ]);
                if dates.contains(&date(9, 21)) && dates.contains(&date(9, 23)) {
                    dates.insert(date(9, 22));
                }
                for d in dates
                    .clone()
                    .into_iter()
                    .filter(|d| d.weekday() == Weekday::Sun)
                {
                    let mut substitute = d + Duration::days(1);
                    while dates.contains(&substitute) {
                        substitute += Duration::days(1);
                    }
                    dates.insert(substitute);
                }
            }
        }
        result.extend(dates.into_iter().map(|d| d.to_string()));
    }
    result
}
pub(super) fn resolve(s: &V, source: &str, year: i32) -> V {
    let mut special = s.clone();
    if special["availability"]["excludesHolidays"] == true
        && let Some(region) = branch(source)
    {
        let a = &mut special["availability"];
        let mut days = holidays(region, year);
        days.extend(
            arr(&a["excludedDates"])
                .iter()
                .filter_map(V::as_str)
                .map(String::from),
        );
        a["excludedDates"] = json!(days);
    }
    special
}
pub(super) fn kids(venue: &V) -> bool {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:kids?|children)(?:'s)?\b").unwrap());
    arr(&venue["menus"]).iter().any(|menu| {
        RE.is_match(text(menu, "label"))
            || RE.is_match(text(menu, "note"))
            || arr(&menu["items"])
                .iter()
                .any(|dish| RE.is_match(text(dish, "name")) || RE.is_match(text(dish, "category")))
    })
}
pub(super) fn dedup(list: Vec<V>) -> Vec<V> {
    let mut index = HashMap::<String, usize>::new();
    let mut out = vec![];
    let quality = |offer: &V| {
        let menu = &offer["menu"];
        let rank = match text(menu, "coverage") {
            "published" => 3,
            "sample" => 2,
            _ => 0,
        };
        (
            text(offer, "checkedAt").to_owned(),
            rank,
            arr(&menu["items"]).len(),
        )
    };
    for offer in list {
        let s = &offer["special"];
        let title = text(s, "title")
            .nfkc()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let key = json!([
            offer["venueKey"],
            title,
            s["kind"],
            text(s, "validFrom"),
            text(s, "validThrough")
        ])
        .to_string();
        if let Some(&slot) = index.get(&key) {
            if quality(&offer) > quality(&out[slot]) {
                out[slot] = offer
            }
        } else {
            index.insert(key, out.len());
            out.push(offer)
        }
    }
    out
}
pub(super) fn photos_for_offer(row: &V) -> Vec<V> {
    let v = &row["venue"];
    let mut seen = HashSet::new();
    let mut output = vec![];
    let dishes = arr(&v["menus"])
        .iter()
        .flat_map(|m| arr(&m["items"]))
        .flat_map(|d| std::iter::once(&d["image"]).chain(arr(&d["images"])));
    for raw in std::iter::once(&v["photo"])
        .chain(arr(&row["photos"]))
        .chain(arr(&v["photos"]))
        .chain(dishes)
    {
        if text(raw, "src").is_empty() {
            continue;
        }
        let mut item = raw.clone();
        item["src"] = image(&raw["src"]);
        let src = text(&item, "src");
        let original = text(raw, "originalUrl");
        if seen.contains(src) || seen.contains(original) {
            continue;
        }
        seen.insert(src.to_owned());
        if !original.is_empty() {
            seen.insert(original.to_owned());
        }
        if item["alt"].is_null() && item["caption"].is_string() {
            item["alt"] = item["caption"].clone()
        }
        output.push(item);
        if output.len() == 10 {
            break;
        }
    }
    output
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions() {
        let tw = holidays(Region::Taiwan, 2026);
        for key in [
            "2026-10-09",
            "2026-10-10",
            "2026-02-15",
            "2026-02-17",
            "2026-09-25",
        ] {
            assert!(tw.contains(key), "{key}")
        }
        let ca = holidays(Region::California, 2026);
        assert!(
            ca.contains("2026-11-26") && ca.contains("2026-11-27") && !ca.contains("2026-10-12")
        );
        let jp = holidays(Region::Japan, 2026);
        assert!(jp.contains("2026-10-12") && jp.contains("2026-09-22"));
        let v = json!({"availability":{"excludesHolidays":true}});
        assert_eq!(resolve(&v, "https://example.invalid/", 2026), v);
    }
    #[test]
    fn duplicate_menus() {
        let mut a = json!({"venueKey":"X","special":{"title":" Happy  HOUR "},"menu":{"coverage":"sample"}});
        let mut b = a.clone();
        b["special"]["title"] = "Happy hour".into();
        b["menu"]["coverage"] = "published".into();
        let first = a.clone();
        a["special"]["validFrom"] = "2026-12-12".into();
        assert_eq!(dedup(vec![first, b.clone(), a.clone()]), vec![b, a]);
        let row = json!({"venue":{"menus":[{"label":"Kids' menu"}],"photo":{"src":"https://example.org/image"}},"photos":[{"src":"https://example.org/image"}]});
        assert!(kids(&row["venue"]));
        assert_eq!(photos_for_offer(&row).len(), 1);
    }
}
