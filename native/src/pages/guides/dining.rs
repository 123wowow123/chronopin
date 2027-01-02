use super::*;
use crate::extra::guide;
use std::collections::BTreeSet;

const VIEWS: [(&str, &str, &str); 7] = [
    ("upcoming", "Soon", "On the horizon"),
    ("new", "New", "Recently opened"),
    ("top", "Top", "Top restaurants"),
    ("iconic", "Iconic", "Iconic dishes"),
    ("trucks", "Trucks", "Food trucks"),
    ("courts", "Courts", "Food courts"),
    ("discounts", "Deals", "Restaurant specials"),
];
fn here(selected: bool) -> &'static str {
    if selected {
        r#" aria-current="page""#
    } else {
        ""
    }
}
fn location_link(out: &mut String, slug: &str, name: &str, active: bool) {
    let _ = write!(
        out,
        r#"<a href="/restaurants/{}"{}>{}</a>"#,
        component(slug),
        here(active),
        esc(name)
    );
}
fn country(label: &str) -> &str {
    match label {
        "US" | "USA" => "United States",
        "UK" => "United Kingdom",
        s => s,
    }
}
fn navigation(out: &mut String, region: &str, state: &str, nation: &str) {
    let nation = country(nation);
    let mut nations = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut cities = vec![];
    for (slug, (city, province, land)) in PLACES.iter() {
        let land = country(land);
        nations.entry(land).or_insert(slug);
        if land != nation {
            continue;
        }
        if !province.is_empty() {
            states.entry(province.as_str()).or_insert(slug);
        }
        if province == state {
            cities.push((slug, city))
        }
    }
    out.push_str(r#"<nav class="catalog-wordmark"><a href="/restaurants?browse=1"><span aria-hidden="true">✳</span>The opening guide</a><div class="dining-countries">"#);
    for key in [
        "United States",
        "Canada",
        "Mexico",
        "China",
        "Japan",
        "Taiwan",
        "South Korea",
    ] {
        if let Some(slug) = nations.remove(key) {
            let target = match key {
                "United States" => "san-diego",
                "China" => "kunming",
                "Japan" => "fukuoka",
                "Taiwan" => "kaohsiung",
                "South Korea" => "seoul",
                _ => slug,
            };
            location_link(
                out,
                if key == nation { region } else { target },
                key,
                key == nation,
            );
        }
    }
    for (name, slug) in nations {
        location_link(
            out,
            if name == nation { region } else { slug },
            name,
            name == nation,
        )
    }
    out.push_str("</div></nav>");
    if !states.is_empty() {
        out.push_str(r#"<nav class="dining-states" aria-label="Region">"#);
        for key in [
            "Hawaii",
            "Alaska",
            "California",
            "Oregon",
            "Washington",
            "Nevada",
            "Arizona",
            "Idaho",
            "Montana",
            "Utah",
            "Colorado",
            "New Mexico",
            "Texas",
        ] {
            if let Some(slug) = states.remove(key) {
                location_link(
                    out,
                    if key == state { region } else { slug },
                    key,
                    key == state,
                );
            }
        }
        for (name, slug) in states {
            location_link(
                out,
                if name == state { region } else { slug },
                name,
                name == state,
            )
        }
        out.push_str("</nav>");
    }
    let _ = write!(out, r#"<nav class="dining-cities" aria-label="Cities">"#);
    for (slug, name) in cities {
        location_link(out, slug, name, slug == region)
    }
    out.push_str(r#"<a href="/restaurants?browse=1">All cities</a></nav>"#);
}
fn guide_url(p: &Params, key: &str, val: &str) -> String {
    let mut p = p.clone();
    p.remove("region");
    p.remove("offset");
    if key == "view" {
        p.remove("sort");
        p.remove("reverse");
    }
    if key == "sort" {
        if p.get("sort").is_some_and(|old| old == val) && !p.contains_key("reverse") {
            p.insert("reverse".into(), "1".into());
        } else {
            p.remove("reverse");
        }
    }
    p.insert(key.into(), val.into());
    format!("?{}#openings", esc(&query(&p)))
}
fn hidden(out: &mut String, p: &Params, skip: &str) {
    for name in ["q", "neighborhood", "view", "sort", "reverse", "lat", "lon"] {
        if name != skip
            && let Some(value) = p.get(name)
        {
            let _ = write!(
                out,
                r#"<input type="hidden" name="{name}" value="{}">"#,
                esc(value)
            );
        }
    }
}
fn media(item: &Value, details: &Value) -> Value {
    let pics = items(details, "photos")
        .iter()
        .map(|p| json!({"thumbName":p["src"],"authorName":p["credit"]}))
        .collect::<Vec<_>>();
    json!({"media":pics,"thumbName":item["image"],"authorName":item["imageNote"]})
}
fn link(item: &Value) -> String {
    if let Some(id) = item["pinId"].as_i64().or_else(|| item["id"].as_i64()) {
        return esc(&pin_path(
            id as i32,
            field(
                item,
                if item["pinTitle"].is_string() {
                    "pinTitle"
                } else {
                    "title"
                },
            ),
        ));
    }
    let href = field(item, "restaurantHref");
    if href.starts_with("/pin/") {
        esc(href)
    } else {
        "/restaurants?browse=1".into()
    }
}
fn tile(out: &mut String, item: &Value, page: &Value, badge: &str, featured: bool, drinks: bool) {
    let name = esc(field(item, "name"));
    let url = link(item);
    let sub = ["neighborhood", "cuisine"]
        .into_iter()
        .map(|k| field(item, k))
        .filter(|s| !s.is_empty())
        .map(esc)
        .collect::<Vec<_>>()
        .join(" · ");
    let key = item["pinId"].as_i64().or_else(|| item["id"].as_i64());
    let data = key.map_or(item, |id| &page["details"][id.to_string()]);
    let images = media(item, data);
    if featured {
        let copy = format!(
            r#"<small>{sub}</small><h2>{name}</h2><span>Discover the opening <i aria-hidden="true">↗</i></span>"#
        );
        out.push_str(&catalog::gallery(&images, &url, &name, badge, Some(&copy)));
        return;
    }
    let _ = write!(
        out,
        r#"<article data-restaurant-pin="{}">"#,
        key.unwrap_or_default()
    );
    if let Some(id) = key {
        let _ = write!(
            out,
            r#"<button class="explore-like" type="button" aria-label="Like" data-toggle="/api/pins/{id}/like" aria-pressed="false">♡</button>"#
        );
    }
    out.push_str(&catalog::gallery(&images, &url, &name, badge, None));
    let _ = write!(
        out,
        r#"<div><small>{sub}</small><h3><a href="{url}">{name}</a></h3>"#
    );
    for label in [
        field(item, "iconicDish"),
        field(item, "description"),
        field(&item["special"], "title"),
        field(&item["special"], "description"),
        field(item, "recognition"),
    ] {
        if !label.is_empty() {
            let _ = write!(out, "<p>{}</p>", esc(label));
        }
    }
    let _ = write!(
        out,
        "<small>{}</small>",
        ["priceRange", "dateLabel", "address"]
            .into_iter()
            .map(|k| field(item, k))
            .filter(|s| !s.is_empty())
            .map(esc)
            .collect::<Vec<_>>()
            .join(" · ")
    );
    discussion::menus::card(out, data, &item["menu"], drinks);
    out.push_str("</div></article>");
}
fn total(page: &Value) -> usize {
    page["total"].as_u64().unwrap_or_default() as usize
}

// A location the reader saved can select the nearest regional guide. The
// default and the manual picker work without requesting browser location.
pub(super) async fn nearest(app: &App, viewer: i32) -> Result<String> {
    if viewer > 0 {
        let db = app.db().await?;
        let row=db.query_opt(r#"SELECT c.profile->'tile'->>'regionSlug'
               FROM "User" u JOIN "RestaurantContent" c ON c.enabled
               JOIN "Pin" p ON p."sourceUrl"=c.profile->>'pinSourceUrl'
               WHERE u.id=$1 AND u."locationLatitude" IS NOT NULL AND u."locationLongitude" IS NOT NULL
                 AND p.location IS NOT NULL AND p."utcDeletedDateTime" IS NULL
               ORDER BY ST_Distance(p.location,ST_SetSRID(ST_MakePoint(u."locationLongitude",u."locationLatitude"),4326)::geography),p.id LIMIT 1"#,&[&viewer]).await.map_err(db_error)?;
        if let Some(slug) = row
            .and_then(|r| r.get::<_, Option<String>>(0))
            .filter(|s| PLACES.contains_key(s))
        {
            return Ok(slug);
        }
    }
    Ok("san-diego".into())
}

pub(super) async fn restaurants(
    State(app): State<App>,
    headers: HeaderMap,
    Path(region): Path<String>,
    Query(mut p): Query<Params>,
) -> Result<Response> {
    let Some((name, state, nation)) = PLACES.get(&region) else {
        return Ok(Redirect::temporary("/restaurants?browse=1").into_response());
    };
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let rows = guide::region_data(&app, &region, viewer).await?;
    let mut pages = BTreeMap::new();
    let mut areas = BTreeSet::new();
    for (key, _, _) in VIEWS {
        let q = Params::from([
            ("region".into(), region.clone()),
            ("view".into(), key.to_owned()),
        ]);
        let page = guide::listing(&app, &q, Some(&rows)).await?;
        for entry in items(&page, "items") {
            let n = field(entry, "neighborhood");
            if !n.is_empty() {
                areas.insert(n.to_string());
            }
        }
        pages.insert(key, page);
    }
    for row in &rows {
        let area = field(&row["tile"], "neighborhood");
        if !area.is_empty() {
            areas.insert(area.to_string());
        }
    }
    let (view, _, heading) = VIEWS
        .iter()
        .find(|(key, _, _)| p.get("view").is_some_and(|s| s == key))
        .or_else(|| VIEWS.iter().find(|(key, _, _)| total(&pages[key]) > 0))
        .copied()
        .unwrap_or(VIEWS[0]);
    p.insert("view".into(), view.into());
    let mut params = p.clone();
    params.insert("region".into(), region.clone());
    let result = guide::listing(&app, &params, Some(&rows)).await?;
    let path = format!("/restaurants/{}", component(&region));
    let title = format!("New & Upcoming Restaurants in {name}");
    let mut out =
        String::from(r#"<div class="catalog dining" data-landing><div class="catalog-inner">"#);
    navigation(&mut out, &region, state, nation);
    let city = esc(name);
    let _ = write!(
        out,
        r#"<header class="catalog-hero"><div><strong>GOOD FOOD. NEW BEGINNINGS.</strong><h1>{city}’s<br>next great <em>table.</em></h1><p>The places about to open. The ones that just did. Your guide to what’s new on the local dining scene.</p></div>"#
    );
    for (key, label) in [
        ("new", "RECENTLY OPENED"),
        ("upcoming", "COMING SOON"),
        ("top", "TOP RESTAURANTS"),
        ("discounts", "RESTAURANT SPECIALS"),
    ] {
        let page = &pages[key];
        if let Some(first) = items(page, "items")
            .iter()
            .max_by_key(|r| items(&page["details"][r["id"].to_string()], "photos").len())
        {
            tile(&mut out, first, page, label, true, false);
            break;
        }
    }
    let get = |k: &str| p.get(k).map(String::as_str).unwrap_or_default();
    let _ = write!(
        out,
        r##"</header><section id="openings"><strong>THE LOCAL LINEUP</strong><h2>Something new on the menu.</h2><form class="dining-search" action="{path}#openings" role="search"><input type="search" name="q" aria-label="Search {city} restaurants" placeholder="Search {city} restaurants" value="{}">"##,
        esc(get("q"))
    );
    hidden(&mut out, &p, "q");
    out.push_str(r#"<button aria-label="Search"><svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></svg></button></form><nav class="dining-tabs" aria-label="Guide sections">"#);
    for (key, label, _) in VIEWS {
        let n = total(&pages[key]);
        if n > 0 || key == view || matches!(key, "upcoming" | "new" | "top") {
            let _ = write!(
                out,
                r#"<a href="{path}{}"{}>{label} · {n:02}</a>"#,
                guide_url(&p, "view", key),
                here(view == key)
            );
        }
    }
    let _ = write!(
        out,
        r#"</nav><form class="dining-area" action="{path}#openings"><select name="neighborhood" aria-label="Neighborhood"><option value="">All neighborhoods</option>"#
    );
    for area in areas {
        let _ = write!(
            out,
            "<option{}>{}</option>",
            if get("neighborhood") == area {
                " selected"
            } else {
                ""
            },
            esc(&area)
        );
    }
    out.push_str("</select>");
    hidden(&mut out, &p, "neighborhood");
    let _ = write!(
        out,
        r#"<button>Apply</button></form><p class="dining-count">{} to explore</p><h2>{heading} <small>{:02}</small></h2><nav class="dining-sort" aria-label="Sort restaurants"><span>Sort</span> "#,
        total(&result),
        total(&result)
    );
    for (key, label) in [
        ("food-price", "Food price"),
        ("drink-price", "Drink price"),
        ("distance", "Distance"),
        if matches!(view, "upcoming" | "new") {
            ("opening-date", "Opening date")
        } else {
            ("rating", "Rating")
        },
    ] {
        let active = if get("sort").is_empty() {
            matches!(key, "rating" | "opening-date")
        } else {
            get("sort") == key
        };
        let _ = write!(
            out,
            r#"<a href="{path}{}"{}>{label}{}</a>"#,
            guide_url(&p, "sort", key),
            here(active),
            if !active {
                ""
            } else if get("reverse") == "1" {
                " ↑"
            } else {
                " ↓"
            }
        );
    }
    let _ = write!(
        out,
        r#"<a href="/map?q={}">Map</a></nav><div class="catalog-grid dining-grid">"#,
        component(&format!("tag:\"{name}\" tag:\"Restaurant Opening\""))
    );
    for item in items(&result, "items") {
        let label = match view {
            "new" => "RECENTLY OPENED",
            "upcoming" if item["estimated"] == true => "ESTIMATED",
            "upcoming" => "UPCOMING",
            _ => heading,
        };
        tile(
            &mut out,
            item,
            &result,
            label,
            false,
            get("sort") == "drink-price",
        )
    }
    if total(&result) == 0 {
        out.push_str("<p>No restaurants matched these filters.</p>");
    }
    out.push_str("</div>");
    out.push_str(&dashboard::pager(
        &p,
        &path,
        result["offset"].as_i64().unwrap_or_default(),
        25,
        total(&result) as i64,
    ));
    out.push_str("</section></div></div>");
    if out.contains("data-rate-dish=") {
        discussion::menu_dialog(&mut out, 0, viewer, &format!("{path}?view={view}#openings"));
        out.push_str(r#"<script defer src="/assets/forms.js"></script>"#);
    }
    seo::listing(
        &mut out,
        "Restaurant",
        items(&result, "items")
            .iter()
            .map(|v| (field(v, "name"), link(v))),
    );
    Ok(doc(&title, "", &out).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn city_navigation_keeps_filters_safe_and_resets_pages() {
        let mut out = String::new();
        navigation(&mut out, "seattle", "Washington", "United States");
        assert!(out.contains(r#"href="/restaurants/seattle" aria-current="page">Seattle"#));
        let p = Params::from([
            ("q".into(), "Pizza & Pie".into()),
            ("offset".into(), "75".into()),
        ]);
        let href = guide_url(&p, "view", "new");
        assert!(
            !href.contains("offset")
                && href.contains("Pizza+%26+Pie")
                && href.ends_with("#openings")
        );
    }
    #[test]
    fn venue_gallery_uses_stored_thumbnails_and_keeps_credits() {
        let data = media(
            &json!({"image":"/thumb/entry.jpg"}),
            &json!({"photos":[
                {"src":"/thumb/entry.jpg","credit":"Venue"},
                {"src":"http://127.0.0.1:10000/thumb/room.jpg","credit":"Dining room"}
            ]}),
        );
        let html = catalog::gallery(&data, "/pin/42", "Example", "", None);
        assert_eq!(html.matches("<img ").count(), 2);
        assert!(html.contains("Venue") && html.contains("Dining room"));
    }

    #[test]
    fn venue_links_never_leave_the_site() {
        assert_eq!(
            link(&json!({"restaurantHref":"//x.invalid/"})),
            "/restaurants?browse=1"
        );
        assert_eq!(
            link(&json!({"pinId":44,"pinTitle":"An opening"})),
            "/pin/44/an-opening"
        );
    }
}
