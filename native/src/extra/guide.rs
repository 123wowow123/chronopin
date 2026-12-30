use super::*;
#[path = "promotion.rs"]
mod promotion;
use chrono::{Datelike, Duration, TimeZone, Timelike};
use chrono_tz::Tz;
use regex::Regex;
use std::{cmp::Ordering, sync::LazyLock};
static REGIONS: LazyLock<HashMap<String, (String, String)>> =
    LazyLock::new(|| serde_json::from_str(include_str!("region-zones.json")).unwrap());
fn arr(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn image(raw: &V) -> V {
    let Some(s) = raw.as_str().filter(|s| !s.is_empty()) else {
        return V::Null;
    };
    let prefix = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
    if let Some(blob) = s.strip_prefix("https://chronopin.blob.core.windows.net/thumb/") {
        return (prefix + blob).into();
    }
    if s.starts_with("https://") || s.starts_with("http://") || s.starts_with('/') {
        return raw.clone();
    }
    (prefix + s).into()
}
fn photos(row: &V) -> Vec<V> {
    arr(&row["photos"])
        .iter()
        .take(20)
        .map(|p| {
            let mut v = p.clone();
            v["src"] = image(&p["src"]);
            v
        })
        .collect()
}
fn details(row: &V) -> V {
    let venue = &row["venue"];
    let mut info = json!({"photos":photos(row)});
    if let Some(value) = row["tile"]["kidsFriendly"]
        .as_bool()
        .or_else(|| row["kids"].as_bool())
    {
        info["kidsFriendly"] = value.into()
    } else if arr(&row["tags"]).iter().any(|t| {
        t.as_str().is_some_and(|s| {
            matches!(
                s.to_lowercase().as_str(),
                "kid" | "kids" | "family" | "children" | "kids friendly" | "family friendly"
            )
        })
    }) {
        info["kidsFriendly"] = true.into()
    }
    if !venue["location"].is_null() {
        info["location"] = venue["location"].clone()
    } else if row["lat"].is_number() && row["lon"].is_number() {
        info["location"] = json!({"latitude":row["lat"],"longitude":row["lon"]})
    }
    let review = &venue["review"];
    if !review.is_null() {
        info["rating"] = json!({"score":review["score"],"scoreMax":5,"source":review["provider"],"url":review["sourceUrl"]})
    } else if !row["rating"].is_null() {
        info["rating"] = row["rating"].clone()
    }
    let mut menus: Vec<V> = vec![];
    for menu in arr(&row["menus"]).iter().chain(arr(&venue["menus"])) {
        if arr(&menu["items"]).is_empty()
            && arr(&menu["pages"]).is_empty()
            && menu["coverage"] != "link"
        {
            continue;
        }
        if let Some(old) = menus.iter_mut().find(|m| m["label"] == menu["label"]) {
            *old = menu.clone()
        } else {
            menus.push(menu.clone())
        }
    }
    info["menus"] = menus.into();
    info
}
fn menu_price(menus: &[V], drink: bool) -> Option<f64> {
    static DRINK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(drinks?|beverages?|cocktails?|beers?|wines?|spirits|alcohol|coffee|tea)\b",
        )
        .unwrap()
    });
    let mut currency = None;
    let mut values = vec![];
    for menu in menus {
        for item in arr(&menu["items"]) {
            let Some(price) = item["price"].as_f64().filter(|n| *n > 0.) else {
                continue;
            };
            let cat = text(item, "category");
            if drink != (DRINK.is_match(cat) && !cat.to_lowercase().starts_with("food")) {
                continue;
            }
            let code = menu["currency"].as_str().unwrap_or("USD");
            if currency.get_or_insert(code) == &code {
                values.push(price)
            }
        }
    }
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some((values[values.len() / 2] + values[(values.len() - 1) / 2]) / 2.)
}
fn coordinate(v: &V) -> Option<(f64, f64)> {
    let (a, b) = (v["latitude"].as_f64()?, v["longitude"].as_f64()?);
    (a.abs() <= 90. && b.abs() <= 180.).then_some((a, b))
}
fn distance(origin: Option<(f64, f64)>, location: &V) -> Option<f64> {
    let (a, b) = origin?;
    let (x, y) = coordinate(location)?;
    Some(
        ((a - x).to_radians() / 2.).sin().powi(2)
            + a.to_radians().cos()
                * x.to_radians().cos()
                * ((b - y).to_radians() / 2.).sin().powi(2),
    )
}
fn compare(a: Option<f64>, b: Option<f64>, reverse: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => {
            if reverse {
                b.total_cmp(&a)
            } else {
                a.total_cmp(&b)
            }
        }
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        _ => Ordering::Equal,
    }
}
fn rating(details: &V) -> Option<f64> {
    let r = &details["rating"];
    Some(-r["score"].as_f64()? / r["scoreMax"].as_f64().filter(|n| *n > 0.)?)
}
fn open_label(day: NaiveDate, estimated: bool, reason: &str) -> String {
    if !estimated {
        return day.format("%b %-d, %Y").to_string();
    }
    let text = reason.to_lowercase();
    let year = day.year();
    if text.contains("early winter") {
        format!("Early winter {year}")
    } else if text.contains(&format!("early {year}")) {
        format!("Early {year}")
    } else if text.contains("fall") && !text.contains("october") {
        format!("Fall {year}")
    } else if text.contains("late 2026") {
        String::from("Late 2026")
    } else {
        day.format("%b %Y").to_string()
    }
}
fn restaurant(row: &V, view: &str, city: &str, today: NaiveDate) -> Option<V> {
    let tile = &row["tile"];
    if !matches!(view, "upcoming" | "new") {
        let eligible = match view {
            "iconic" => tile["iconicDish"].as_str().is_some_and(|s| !s.is_empty()),
            "trucks" => tile["foodTruck"] == true,
            "courts" => tile["foodCourt"] == true,
            _ => tile["foodTruck"] != true && tile["foodCourt"] != true,
        };
        if !eligible || !tile.is_object() {
            return None;
        }
        let mut item = tile.clone();
        item["pinId"] = row["id"].clone();
        item["pinTitle"] = row["title"].clone();
        item["sourceUrl"] = row["sourceUrl"].clone();
        if row["kids"] == true && item["kidsFriendly"].is_null() {
            item["kidsFriendly"] = true.into()
        }
        return Some(item);
    }
    let day = text(row, "day").parse::<NaiveDate>().ok()?;
    let confirmed = row["dateConfidence"] == "confirmed"
        || (tile["openingConfirmed"] == true && tile["day"] == row["day"]);
    if day < today - Duration::days(90) || (confirmed && day <= today) != (view == "new") {
        return None;
    }
    let estimated = matches!(text(row, "dateConfidence"), "" | "estimated" | "unknown");
    let tags = arr(&row["tags"])
        .iter()
        .filter_map(V::as_str)
        .collect::<Vec<_>>();
    let cuisines = [
        "Mexican",
        "Mediterranean",
        "Cafe",
        "Sandwiches",
        "Japanese",
        "Chinese",
        "Italian",
        "Greek",
        "Spanish",
        "Hawaiian",
        "American",
        "European",
        "Brazilian",
        "French",
        "Californian",
        "Afro-Asian",
        "Asian",
        "Vegetarian",
        "Seafood",
        "Oaxacan",
    ];
    let cuisine = tags
        .iter()
        .copied()
        .find(|s| cuisines.contains(s))
        .unwrap_or("Restaurant");
    let area = tags
        .iter()
        .copied()
        .find(|s| {
            !cuisines.contains(s)
                && ![
                    city,
                    "Restaurant Opening",
                    "Restaurant",
                    "Restaurants",
                    "Top Restaurants",
                    "Food",
                    "Thread",
                ]
                .contains(s)
        })
        .unwrap_or(city);
    let value = |k: &str| {
        tile[k]
            .as_str()
            .or_else(|| row[k].as_str())
            .unwrap_or_default()
    };
    let mut item = json!({"id":row["id"],"title":row["title"],"day":day,"confirmed":confirmed,"estimated":estimated,"dateLabel":open_label(day,estimated,text(row,"dateConfidenceReasoning")),"name":tile["name"].as_str().or_else(||row["company"].as_str()).unwrap_or(text(row,"title")),"description":value("description"),"address":value("address"),"neighborhood":tile["neighborhood"].as_str().unwrap_or(area),"cuisine":tile["cuisine"].as_str().unwrap_or(if cuisine=="Cafe"{"Café & wine bar"}else{cuisine}),"image":image(if tile.is_object(){&tile["image"]}else{&row["photos"][0]["src"]}),"imageNote":tile["imageNote"],"sourceUrl":row["sourceUrl"]});
    for field in ["kidsFriendly", "priceRange"] {
        if !tile[field].is_null() {
            item[field] = tile[field].clone()
        }
    }
    Some(item)
}
fn minutes(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
    (h <= 24 && m < 60 && (h < 24 || m == 0)).then_some(h * 60 + m)
}
fn schedule(special: &V, now: DateTime<Tz>) -> Option<(Option<String>, String)> {
    let availability = &special["availability"];
    let windows = arr(&availability["windows"]);
    if windows.is_empty()
        || availability["excludesHolidays"] == true && !availability["excludedDates"].is_array()
    {
        return None;
    }
    let date = |key: &str| text(special, key).parse::<NaiveDate>().ok();
    let from = date("validFrom");
    let through = date("validThrough");
    let today = now.date_naive();
    if through.is_some_and(|d| d < today) {
        return None;
    }
    let through_calendar = text(availability, "holidayCalendarThrough")
        .parse::<NaiveDate>()
        .ok();
    let start_day = from.unwrap_or(today).max(today);
    let start_minute = now.hour() * 60 + now.minute();
    for offset in -1..366 {
        let day = start_day.checked_add_signed(Duration::days(offset))?;
        if through.is_some_and(|d| day > d) || through_calendar.is_some_and(|d| day > d) {
            break;
        }
        if from.is_some_and(|d| day < d)
            || arr(&availability["excludedDates"])
                .iter()
                .any(|s| s == &day.to_string())
        {
            continue;
        }
        let weekday = day.weekday().num_days_from_sunday();
        let mut candidates = vec![];
        for w in windows {
            if !arr(&w["days"])
                .iter()
                .any(|d| d.as_u64() == Some(weekday.into()))
            {
                continue;
            }
            let (Some(start), Some(end)) = (minutes(text(w, "start")), minutes(text(w, "end")))
            else {
                continue;
            };
            if start == end || start >= 1440 {
                continue;
            }
            let active = if day == today {
                start_minute >= start && (end < start || start_minute < end)
            } else {
                day < today && end < start && start_minute < end
            };
            if active {
                return Some((None, text(w, "end").into()));
            }
            if day < today || day == today && start <= start_minute {
                continue;
            }
            if let Some(at) = day
                .and_hms_opt(start / 60, start % 60, 0)
                .and_then(|t| now.timezone().from_local_datetime(&t).earliest())
            {
                candidates.push((
                    at.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true),
                    text(w, "end").to_owned(),
                ))
            }
        }
        if let Some((start, end)) = candidates.into_iter().min() {
            return Some((Some(start), end));
        }
    }
    None
}
fn offers(row: &V, now: DateTime<Tz>) -> Vec<V> {
    let v = &row["venue"];
    let mut list = vec![];
    for (i, s) in arr(&v["specials"]).iter().enumerate() {
        if !(s["discounted"] == true
            || (s["limitedTime"] == true
                && s["validFrom"].is_string()
                && s["validThrough"].is_string()))
        {
            continue;
        }
        let resolved = promotion::resolve(s, text(v, "pinSourceUrl"), now.year());
        let s = &resolved;
        let Some((starts, end)) = schedule(s, now) else {
            continue;
        };
        let Some(id) = row["id"].as_i64().and_then(|n| i32::try_from(n).ok()) else {
            continue;
        };
        let mut offer = json!({"id":format!("{}#{i}",text(v,"pinSourceUrl")),"name":v["name"],"neighborhood":v["neighborhood"],"address":v["address"],"restaurantHref":crate::pages::pin_path(id,text(row,"title")),"venueKey":row["sourceKey"],"checkedAt":v["checkedAt"],"special":s,"end":end,"photos":promotion::photos_for_offer(row)});
        if let Some(start) = starts {
            offer["startsAt"] = start.into()
        }
        for field in ["review", "photo", "location", "kidsFriendly"] {
            if !v[field].is_null() {
                offer[field] = v[field].clone()
            }
        }
        if offer["kidsFriendly"].is_null() && promotion::kids(v) {
            offer["kidsFriendly"] = true.into()
        }
        if let Some(menu) = arr(&v["menus"])
            .iter()
            .find(|m| m["label"] == s["menuLabel"])
        {
            let mut menu = menu.clone();
            if let Some(items) = menu["items"].as_array_mut() {
                items.retain(|dish| !arr(&s["excludedMenuItems"]).contains(&dish["name"]))
            }
            offer["menu"] = menu;
        }
        list.push(offer)
    }
    promotion::dedup(list)
}
fn matches(item: &V, area: &str, query: &str) -> bool {
    (area == "all" || area.is_empty() || item["neighborhood"] == area)
        && query.split_whitespace().all(|word| {
            [
                "name",
                "cuisine",
                "neighborhood",
                "address",
                "iconicDish",
                "recognition",
            ]
            .iter()
            .any(|k| text(item, k).to_lowercase().contains(word))
                || ["title", "description"]
                    .iter()
                    .any(|k| text(&item["special"], k).to_lowercase().contains(word))
        })
}
pub(super) async fn handler(State(app): State<App>, Query(q): Query<Params>) -> Result<Response> {
    Ok(private(listing(&app, &q, None).await?))
}

// A rendered guide builds its tabs and hero from one regional read. API
// callers keep their per-view query and original paged response.
pub(crate) async fn region_data(app: &App, region: &str, viewer: i32) -> Result<Vec<V>> {
    let (city, _) = REGIONS.get(region).ok_or(MISSING)?;
    rows(
        app,
        include_str!("guide.sql"),
        &[&region, city, &true, &false, &true, &viewer],
    )
    .await
}
pub(crate) async fn listing(app: &App, q: &Params, region_rows: Option<&[V]>) -> Result<V> {
    let get = |k: &str| q.get(k).map(String::as_str).unwrap_or_default();
    let view = get("view");
    let opening = matches!(view, "new" | "upcoming");
    let discount = view == "discounts";
    if !opening && !discount && !matches!(view, "top" | "iconic" | "trucks" | "courts") {
        return Err(BAD);
    }
    let offset = match get("offset") {
        "" => 0,
        s => s.parse::<usize>().map_err(|_| BAD)?,
    };
    let region = get("region");
    let (city, zone) = REGIONS.get(region).ok_or(MISSING)?;
    let now = Utc::now().with_timezone(&zone.parse::<Tz>().map_err(db_error)?);
    let sort = get("sort");
    let reverse = get("reverse") == "1";
    let query = get("q").chars().take(80).collect::<String>().to_lowercase();
    let area = get("neighborhood");
    let origin = get("lat")
        .parse::<f64>()
        .ok()
        .zip(get("lon").parse::<f64>().ok())
        .filter(|(a, b)| a.abs() <= 90. && b.abs() <= 180.);
    let api_rows;
    let entries = if let Some(records) = region_rows {
        records
    } else {
        api_rows = rows(
            app,
            include_str!("guide.sql"),
            &[&region, city, &opening, &discount, &false, &0i32],
        )
        .await?;
        &api_rows
    };
    let mut items = vec![];
    for row in entries {
        if region_rows.is_some() {
            let matches_view = if discount {
                row["venue"].is_object()
            } else if opening {
                row["tile"]["kind"] == "opening" || row["sourceKey"].is_null()
            } else {
                row["tile"]["kind"] == "top"
            };
            if !matches_view {
                continue;
            }
        }
        if discount {
            let mut offers = offers(row, now);
            offers.retain(|v| matches(v, area, &query));
            offers.sort_by(|a, b| {
                let time = text(a, "startsAt").cmp(text(b, "startsAt"));
                if time != Ordering::Equal || a["startsAt"].is_string() {
                    return time;
                }
                match sort {
                    "lunch" => {
                        (b["special"]["kind"] == "lunch").cmp(&(a["special"]["kind"] == "lunch"))
                    }
                    "food-price" | "drink-price" => compare(
                        menu_price(std::slice::from_ref(&a["menu"]), sort == "drink-price"),
                        menu_price(std::slice::from_ref(&b["menu"]), sort == "drink-price"),
                        reverse,
                    ),
                    _ => Ordering::Equal,
                }
            });
            let Some(mut card) = offers.first().cloned() else {
                continue;
            };
            if card["startsAt"].is_string() != (get("section") == "next") {
                continue;
            }
            card["offers"] = offers.into();
            let review = card["review"]["score"].as_f64().unwrap_or_default();
            let value = match sort {
                "lunch" => Some(if card["special"]["kind"] == "lunch" {
                    -1.
                } else {
                    0.
                }),
                "distance" => distance(origin, &card["location"]),
                "starts" => card["startsAt"]
                    .as_str()
                    .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| t.timestamp() as f64),
                "food-price" | "drink-price" => {
                    menu_price(std::slice::from_ref(&card["menu"]), sort == "drink-price")
                }
                _ => Some(-review),
            };
            items.push((card, V::Null, value));
        } else if let Some(item) =
            restaurant(row, view, city, now.date_naive()).filter(|item| matches(item, area, &query))
        {
            let d = details(row);
            let value = match sort {
                "opening-date" if view == "upcoming" => text(&item, "day")
                    .parse::<NaiveDate>()
                    .ok()
                    .map(|v| f64::from(v.num_days_from_ce())),
                "opening-date" => None,
                "distance" => distance(origin, &d["location"]),
                "food-price" | "drink-price" => menu_price(arr(&d["menus"]), sort == "drink-price"),
                _ => rating(&d),
            };
            items.push((item, d, value))
        }
    }
    items.sort_by(|(a, _, va), (b, _, vb)| {
        let primary = compare(*va, *vb, reverse && (!discount || sort != "lunch"));
        if discount {
            let tie = b["review"]["score"]
                .as_f64()
                .partial_cmp(&a["review"]["score"].as_f64())
                .unwrap_or(Ordering::Equal)
                .then_with(|| {
                    b["review"]["count"]
                        .as_i64()
                        .cmp(&a["review"]["count"].as_i64())
                })
                .then_with(|| text(a, "name").cmp(text(b, "name")));
            primary.then(if reverse && matches!(sort, "" | "rating" | "starts") {
                tie.reverse()
            } else {
                tie
            })
        } else if opening {
            let order = text(a, "day").cmp(text(b, "day"));
            primary.then(if view == "new" {
                order.reverse()
            } else {
                order
            })
        } else {
            primary
        }
    });
    let id = if opening { "id" } else { "pinId" };
    let mut page = json!({"offset":offset,"total":items.len(),"details":{}});
    if discount {
        let mut bounds = [90_f64, 180., -90., -180.];
        let mut ids = vec![];
        for (item, _, _) in &items {
            ids.extend(arr(&item["offers"]).iter().map(|v| v["id"].clone()));
            if let Some((a, b)) = coordinate(&item["location"]) {
                bounds = [
                    bounds[0].min(a),
                    bounds[1].min(b),
                    bounds[2].max(a),
                    bounds[3].max(b),
                ]
            }
        }
        if bounds[0] <= bounds[2] {
            page["bounds"] = bounds.map(|n| n.to_string()).join(",").into()
        }
        page["ids"] = ids.into();
    } else {
        page["ids"] = V::Array(items.iter().map(|(item, _, _)| item[id].clone()).collect())
    }
    let mut cards = vec![];
    for (item, d, _) in items.into_iter().skip(offset).take(25) {
        if !discount {
            page["details"][item[id].to_string()] = d;
        }
        cards.push(item)
    }
    page["items"] = cards.into();
    Ok(page)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_locations_and_menu_median() {
        assert_eq!(REGIONS.len(), 1286);
        assert!(REGIONS.values().all(|(_, z)| z.parse::<Tz>().is_ok()));
        let menus = json!([{"items":[{"price":4},{"price":7},{"price":15,"category":"Tea"}]}]);
        assert_eq!(menu_price(arr(&menus), false), Some(5.5));
        assert_eq!(menu_price(arr(&menus), true), Some(15.));
        assert_eq!(compare(None, Some(12.), true), Ordering::Greater)
    }
    #[test]
    fn overnight_before_next_service() {
        let now = chrono_tz::UTC
            .with_ymd_and_hms(2026, 12, 27, 1, 0, 0)
            .unwrap();
        let mut special =
            json!({"availability":{"windows":[{"days":[6],"start":"22:00","end":"02:00"}]}});
        assert_eq!(schedule(&special, now), Some((None, "02:00".into())));
        special["availability"]["excludedDates"] = json!(["2026-12-26"]);
        assert_eq!(
            schedule(&special, now).unwrap().0.as_deref(),
            Some("2027-01-02T22:00:00.000Z")
        );
        special["validThrough"] = "2026-12-30".into();
        assert!(schedule(&special, now).is_none())
    }
}
