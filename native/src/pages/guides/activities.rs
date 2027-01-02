use super::*;
use chrono::Datelike;
use std::collections::HashSet;

const TYPES: &[(&str, &str)] = &[
    ("outdoor", "Outdoors"),
    ("family", "Family"),
    ("festival", "Festivals"),
    ("sports", "Sports"),
    ("arts", "Arts & culture"),
    ("food", "Food & drink"),
    ("wellness", "Wellness"),
    ("holiday", "Holidays"),
];
const TABS: &[(&str, &str)] = &[
    ("today", "Today"),
    ("1", "Day trips"),
    ("2", "2-day trips"),
    ("winter", "Winter"),
    ("spring", "Spring"),
    ("summer", "Summer"),
    ("fall", "Fall"),
];
const RADII: [i32; 5] = [50, 100, 150, 250, 400];

// The catalog shipped with the jobs image supplies trip notes, local dates and
// venues. It never supplies visible pins or bypasses a viewer's blocks.
static DETAILS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    let root = std::env::var_os("CHRONOPIN_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".."));
    let list = std::fs::read(root.join("src/server/data/activities.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        .unwrap_or_default();
    let mut rows = HashMap::new();
    for item in list {
        let key = field(&item, "sourceUrl").to_owned();
        let tagged = format!("{key}#{}", field(&item, "slug"));
        rows.insert(
            if OUTING_URLS.contains(&tagged.as_str()) {
                tagged
            } else {
                key
            },
            item,
        );
    }
    rows
});
static OUTING_URLS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| OUTINGS.iter().map(|t| t.0.as_str()).collect());
static ZONES: LazyLock<HashMap<String, (String, Tz)>> = LazyLock::new(|| {
    serde_json::from_str::<HashMap<String, (String, String)>>(include_str!(
        "../../bin/jobs/activity_cities.json"
    ))
    .expect("activity zones")
    .into_iter()
    .map(|(slug, (name, tz))| (slug, (name, tz.parse().expect("activity time zone"))))
    .collect()
});

fn day(slug: &str, now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(
        &ZONES
            .get(slug)
            .map(|t| t.1)
            .unwrap_or(chrono_tz::America::New_York),
    )
    .date_naive()
}

#[derive(Clone, Copy, Debug)]
struct Window {
    start: NaiveDate,
    end: NaiveDate,
    running: bool,
    exact: bool,
}

fn window(info: &Value, today: NaiveDate) -> Option<Window> {
    let dates = field(info, "startDate")
        .parse::<NaiveDate>()
        .ok()
        .zip(field(info, "endDate").parse::<NaiveDate>().ok());
    if let Some((start, end)) = dates.filter(|(_, end)| *end >= today) {
        return Some(Window {
            start,
            end,
            running: start <= today,
            exact: true,
        });
    }
    let first = u32::try_from(info["startMonth"].as_u64()?).ok()?;
    let last = u32::try_from(info["endMonth"].as_u64()?).ok()?;
    if !(1..=12).contains(&last) {
        return None;
    }
    let year = today.year() - i32::from(first > today.month());
    // A December opening can still be in season in January. A confirmed
    // closing date takes precedence over the rest of its usual month.
    for y in year..=year + 2 {
        let start = NaiveDate::from_ymd_opt(y, first, 1)?;
        let after = y + i32::from(last < first) + i32::from(last == 12);
        let end = NaiveDate::from_ymd_opt(after, last % 12 + 1, 1)?.pred_opt()?;
        if end >= today && dates.is_none_or(|(_, closed)| start > closed) {
            return Some(Window {
                start,
                end,
                running: start <= today,
                exact: false,
            });
        }
    }
    None
}

fn category(kind: &str) -> &'static str {
    TYPES
        .iter()
        .find(|t| t.0 == kind)
        .map(|t| t.1)
        .unwrap_or("Activity")
}
fn city_name(key: &str) -> &str {
    CITIES.get(key).map(|v| v.0.as_str()).unwrap_or(key)
}
fn miles(distance: f64) -> i32 {
    (distance * 0.621371).round() as i32
}

struct Entry<'a> {
    pin: i32,
    info: &'a Value,
    meta: &'a Outing,
    name: &'a str,
    city: &'a str,
    distance: f64,
    dates: Option<Window>,
}
fn subset<'a>(items: &'a [Entry<'a>], season: &str, trip: &str) -> Vec<&'a Entry<'a>> {
    let mut seen = HashSet::new();
    let days = trip.parse::<i32>().ok();
    items
        .iter()
        .filter(|item| {
            let date_ok = match season {
                "all" => true,
                "today" => item.dates.is_some_and(|v| v.running),
                _ => item.meta.4.iter().any(|s| s == season),
            };
            let key = field(item.info, "tripDestinationKey");
            date_ok
                && days.is_none_or(|n| {
                    item.meta.5.contains(&n) && (key.is_empty() || seen.insert(key))
                })
        })
        .collect()
}

fn link(p: &Params, season: &str, trip: &str, kind: &str) -> String {
    let mut params = p.clone();
    params.remove("offset");
    for (key, v) in [("season", season), ("days", trip), ("category", kind)] {
        params.insert(key.into(), v.into());
    }
    format!("?{}#activities", esc(&query(&params)))
}

fn header(city: &str, p: &Params, radius: i32, sort: &str) -> String {
    let mut out = String::from(
        r#"<div class="catalog activities"><div class="catalog-inner">
<div class="catalog-wordmark"><a href="/activities"><span aria-hidden="true">✳</span>The activities guide</a><nav aria-label="Activities guide"><a href="/activities" aria-current="location">United States</a></nav></div>
<nav class="activity-cities" aria-label="Activities guide cities">"#,
    );
    let mut cities = CITIES.iter().collect::<Vec<_>>();
    cities.sort_by(|a, b| a.1.2.total_cmp(&b.1.2));
    let selected = if city.is_empty() {
        r#" aria-current="page""#
    } else {
        ""
    };
    let _ = write!(out, r#"<a href="/activities"{selected}>All cities</a>"#);
    for (slug, (name, _, _)) in cities {
        let selected = if slug == city {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="/activities/{}"{selected}>{}</a>"#,
            component(slug),
            esc(name)
        );
    }
    out.push_str(
        r#"</nav><div class="catalog-hero"><div><strong>WHAT TO DO. WHEN TO DO IT.</strong>"#,
    );
    let name = esc(city_name(city));
    if city.is_empty() {
        out.push_str("<h1>The season’s best things to do, <em>city by city.</em></h1><p>Choose a city to find festivals, day trips and local outings. See what’s open today or plan ahead by season.</p>");
    } else {
        let _ = write!(
            out,
            "<h1>Seasonal things to do in and around <em>{name}.</em></h1><p>Seasonal things to do in and around {name}, including day trips within {radius} km ({} miles). Explore activities, festivals and outings by season, distance and type, with sources and dates on Chronopin.</p>",
            miles(radius.into())
        );
    }
    let _ = write!(
        out,
        r##"</div></div><section id="activities" aria-label="Browse activities">
<form action="#activities" class="activity-controls" role="search"><label>Search activities<input type="search" name="q" value="{}" placeholder="Try hiking, museums, or a nearby town"></label>"##,
        esc(p.get("q").map(String::as_str).unwrap_or(""))
    );
    if !city.is_empty() {
        let _ = write!(out, r#"<label>Distance from {name}<select name="radius">"#);
        for n in RADII {
            let selected = if n == radius { " selected" } else { "" };
            let _ = write!(
                out,
                r#"<option value="{n}"{selected}>Within {} mi / {n} km</option>"#,
                miles(n.into())
            );
        }
        out.push_str("</select></label>");
    }
    out.push_str(r#"<label>Sort by<select name="sort">"#);
    for (key, label) in [
        ("soonest", "Soonest available"),
        ("nearest", "Nearest first"),
        ("name", "Name A–Z"),
    ] {
        if city.is_empty() && key == "nearest" {
            continue;
        }
        let selected = if key == sort { " selected" } else { "" };
        let _ = write!(out, r#"<option value="{key}"{selected}>{label}</option>"#);
    }
    out.push_str("</select></label>");
    for key in ["season", "days", "category", "lang"] {
        if let Some(value) = p.get(key) {
            let _ = write!(
                out,
                r#"<input type="hidden" name="{key}" value="{}">"#,
                esc(value)
            );
        }
    }
    out.push_str("<button>Apply</button></form>");
    out
}

fn activity(out: &mut String, item: &Entry<'_>, pin: &Value, city: &str, trip: &str) {
    let translated = pin["translatedTo"].is_string() || pin["originalTitle"].is_string();
    let name = esc(if translated || item.name.is_empty() {
        field(pin, "title").split(" — ").next().unwrap_or_default()
    } else {
        item.name
    });
    let info = item.info;
    let url = href(pin);
    let badge = match item.dates {
        Some(w) if w.running => "IN SEASON NOW".to_owned(),
        Some(w) => format!("STARTS {}", w.start.format("%b %-d")).to_uppercase(),
        None => String::new(),
    };
    let _ = write!(
        out,
        r#"<article id="activity-{}"><button type="button" class="explore-like" data-toggle="/api/pins/{}/like" aria-pressed="{}" aria-label="Like">♥<span class="sr" data-count="{}"></span></button>{}<div><small>"#,
        item.pin,
        item.pin,
        pin["hasLike"] == true,
        pin["likeCount"].as_i64().unwrap_or_default(),
        catalog::gallery(pin, &url, &name, &badge, None)
    );
    let mut details = [
        city_name(item.city),
        field(info, "neighborhood"),
        category(&item.meta.3),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    if !city.is_empty() {
        let _ = write!(
            details,
            " · {} mi / {:.0} km from {}",
            miles(item.distance),
            item.distance,
            city_name(city)
        );
    }
    let _ = write!(
        out,
        r#"{}</small><h3 dir="auto"><a href="{url}">{name}</a></h3>"#,
        esc(&details)
    );
    let desc = if translated || field(info, "description").is_empty() {
        field(pin, "description")
    } else {
        field(info, "description")
    };
    let plan = match trip {
        "1" => field(&info["tripPlan"], "day"),
        "2" => field(&info["tripPlan"], "overnight"),
        _ => "",
    };
    if desc != plan {
        let _ = write!(out, r#"<p dir="auto">{}</p>"#, esc(desc));
    }
    let durations = match trip {
        "1" => &[1][..],
        "2" => &[2][..],
        _ => item.meta.5.as_slice(),
    };
    if !durations.is_empty() {
        let hint = durations
            .iter()
            .map(|d| {
                if *d == 1 {
                    "1 day"
                } else {
                    "2 days · 1 night"
                }
            })
            .collect::<Vec<_>>()
            .join(" or ");
        let _ = write!(out, "<strong>Suggested trip · {hint}</strong>");
    }
    if !plan.is_empty() {
        let _ = write!(out, "<aside>{}</aside>", esc(plan));
    }
    let mut venue = field(info, "venue").to_owned();
    if let Some(w) = item.dates {
        let fmt = if w.exact { "%b %-d" } else { "%b" };
        let from = w.start.format(fmt).to_string();
        let to = w.end.format(fmt).to_string();
        let _ = write!(venue, " · {from}");
        if from != to {
            let _ = write!(venue, " – {to}");
        }
        if w.running {
            let _ = write!(venue, " · until {}", w.end.format("%b %-d"));
        }
        if !w.exact {
            venue.push_str(" · typical season")
        }
    }
    let _ = write!(
        out,
        r#"<aside>{}</aside><div class="activity-cost"><span>{}</span><a href="{url}" aria-label="Details for {name}">→</a></div></div></article>"#,
        esc(&venue),
        esc(info["costNote"].as_str().unwrap_or("See details"))
    );
}

pub(super) const LIVE: &str = r#"SELECT DISTINCT ON (p."sourceUrl") p.id,p."sourceUrl",p.title
    FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id
    WHERE p."sourceUrl"=ANY($1::text[]) AND p."utcDeletedDateTime" IS NULL
    AND NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($2,p."userId"),(p."userId",$2)))
    AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$2 AND "companyId"=p."companyId")
    AND coalesce(c.score,100)>=coalesce((SELECT CASE WHEN value->>'enabled'='false' THEN 0 ELSE (value->>'threshold')::int END FROM "AppSetting" WHERE key='timelineConfidence'),70)
    ORDER BY p."sourceUrl",p."utcStartDateTime" DESC,p.id DESC"#;

pub(super) async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(p): Query<Params>,
) -> Result<Response> {
    let path = uri.path();
    let city = path.strip_prefix("/activities/").unwrap_or_default();
    let origin = if city.is_empty() {
        None
    } else {
        let Some(city) = CITIES.get(city) else {
            return Ok(Redirect::temporary("/activities").into_response());
        };
        Some(city)
    };
    let value = |key: &str| p.get(key).map(String::as_str).unwrap_or("");
    let radius = value("radius")
        .parse::<i32>()
        .ok()
        .filter(|v| RADII.contains(v))
        .unwrap_or(250);
    let sort = value("sort");
    let now = Utc::now();
    let words = value("q").to_lowercase();
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let urls = OUTINGS.iter().map(|o| o.0.as_str()).collect::<Vec<_>>();
    let live = app
        .db()
        .await?
        .query(LIVE, &[&urls, &viewer])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| {
            (
                r.get::<_, String>(1),
                (r.get::<_, i32>(0), r.get::<_, String>(2)),
            )
        })
        .collect::<HashMap<_, _>>();
    let mut entries = Vec::new();
    for meta in OUTINGS.iter() {
        let Some((pin, title)) = live.get(&meta.0) else {
            continue;
        };
        let distance = origin.map(|o| km(o.1, o.2, meta.1, meta.2)).unwrap_or(0.);
        if distance > f64::from(radius) {
            continue;
        }
        let info = DETAILS.get(&meta.0).unwrap_or(&Value::Null);
        let name = info["name"].as_str().unwrap_or(title);
        let place = field(info, "citySlug");
        if !words.is_empty() {
            let text = [
                name,
                field(info, "venue"),
                field(info, "neighborhood"),
                field(info, "description"),
                city_name(place),
                category(&meta.3),
            ]
            .join(" ")
            .to_lowercase();
            if !words.split_whitespace().all(|word| text.contains(word)) {
                continue;
            }
        }
        entries.push(Entry {
            pin: *pin,
            info,
            meta,
            name,
            city: place,
            distance,
            dates: window(info, day(place, now)),
        });
    }
    let mut out = header(city, &p, radius, sort);
    let key = |id: &'static str| {
        if matches!(id, "1" | "2") {
            ("all", id)
        } else {
            (id, "all")
        }
    };
    let mut tabs = Vec::new();
    for &(id, label) in TABS {
        let (s, t) = key(id);
        let count = subset(&entries, s, t).len();
        if count > 0 {
            tabs.push((s, t, label, count));
        }
    }
    let mut season = match value("season") {
        "today" | "winter" | "spring" | "summer" | "fall" => value("season"),
        _ => "all",
    };
    let mut trip = match value("days") {
        "1" | "2" => value("days"),
        _ => "all",
    };
    if !["season", "days", "category", "offset"]
        .iter()
        .any(|key| p.contains_key(*key))
        && let Some(tab) = tabs.first()
    {
        (season, trip) = (tab.0, tab.1);
    }
    out.push_str(r#"<nav class="activity-tabs" aria-label="Activity sections">"#);
    for (s, t, label, count) in tabs.into_iter().chain(std::iter::once((
        "all",
        "all",
        "All activities",
        entries.len(),
    ))) {
        let selected = if s == season && t == trip {
            r#" aria-current="location""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="{}"{selected}>{label} · {count:02}</a>"#,
            link(&p, s, t, "all")
        );
    }
    out.push_str("</nav>");
    let mut shown = subset(&entries, season, trip);
    let kinds = TYPES
        .iter()
        .copied()
        .filter(|(id, _)| shown.iter().any(|v| v.meta.3 == *id))
        .collect::<Vec<_>>();
    let kind = if TYPES.iter().any(|t| t.0 == value("category")) {
        value("category")
    } else {
        "all"
    };
    shown.retain(|v| kind == "all" || v.meta.3 == kind);
    shown.sort_by(|a, b| {
        let distance = a.distance.total_cmp(&b.distance);
        let by_name = a.name.cmp(b.name);
        match sort {
            "nearest" if origin.is_some() => distance.then(by_name),
            "name" => by_name,
            _ => {
                let start = |item: &Entry<'_>| {
                    item.dates
                        .map(|w| if w.running { NaiveDate::MIN } else { w.start })
                        .unwrap_or(NaiveDate::MAX)
                };
                start(a).cmp(&start(b)).then(distance).then(by_name)
            }
        }
    });
    let today = day(city, now);
    let place = if city.is_empty() {
        "major US cities".into()
    } else {
        format!("and around {}", esc(city_name(city)))
    };
    let tab = if trip != "all" { trip } else { season };
    let heading = match tab {
        "today" => "In season today",
        _ => TABS
            .iter()
            .find(|t| t.0 == tab)
            .map(|t| t.1)
            .unwrap_or("Activities"),
    };
    let note=match tab{
        "today"=>format!("{} · {}. Check the organizer for opening hours and exact dates.",today.format("%b %-d"),["Winter","Spring","Summer","Fall"][(today.month()%12/3) as usize]),
        "1"=>"Ideas for a full day out across all seasons. Check seasonal dates, opening hours and transport before setting off.".into(),
        "2"=>"Destinations for a two-day getaway with one overnight stay. Arrange accommodation and transport separately and check seasonal availability.".into(),
        "all"=>"Browse activities for every season.".into(),
        _=>format!("Everything that runs in {tab}, with the season window from each organizer.")
    };
    let area = if city.is_empty() {
        "across all cities".into()
    } else {
        format!(
            "within {} mi ({radius} km) of the city center · straight-line distances",
            miles(radius.into())
        )
    };
    let total = shown.len();
    let noun = if total == 1 { "activity" } else { "activities" };
    let _ = write!(
        out,
        r#"<div class="activity-heading"><h2>{heading} in {place}</h2><p>{note}</p><p role="status">{total} {noun} {area}</p></div>"#
    );
    if kinds.len() > 1 || kind != "all" {
        out.push_str(r#"<nav class="activity-types" aria-label="Activity type">"#);
        for (key, label) in std::iter::once(("all", "All types")).chain(kinds) {
            let current = if kind == key {
                r#" aria-current="page""#
            } else {
                ""
            };
            let _ = write!(
                out,
                r#"<a href="{}"{current}>{}</a>"#,
                link(&p, season, trip, key),
                esc(label)
            );
        }
        out.push_str("</nav>");
    }
    if shown.is_empty() {
        let _ = write!(
            out,
            r#"<p>No activities match these filters. Try another search or a wider radius.</p><a href="{}">Reset filters</a>"#,
            esc(path)
        );
    } else {
        let offset = value("offset")
            .parse::<usize>()
            .ok()
            .filter(|n| *n < total)
            .unwrap_or(0);
        let page = &shown[offset..(offset + 24).min(total)];
        let ids = page.iter().map(|v| v.pin).collect::<Vec<_>>();
        let pins = search::cards(&app, &ids, viewer, p.get("lang").map(String::as_str)).await?;
        out.push_str(r#"<div class="catalog-grid">"#);
        for pin in pins {
            if let Some(item) = page.iter().find(|s| i64::from(s.pin) == id(&pin)) {
                activity(&mut out, item, &pin, city, trip);
            }
        }
        let mut filters = p.clone();
        filters.insert("season".into(), season.into());
        filters.insert("days".into(), trip.into());
        out.push_str("</div>");
        out.push_str(&dashboard::pager(
            &filters,
            path,
            offset as i64,
            24,
            total as i64,
        ));
    }
    out.push_str("</section></div></div>");
    let title = origin
        .map(|o| format!("Seasonal things to do in {}", o.0))
        .unwrap_or_else(|| "Seasonal activities in major US cities".into());
    Ok(doc(&title, "", &out).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seasonal_dates_respect_exact_close_and_new_year() {
        let winter =
            json!({"startMonth":10,"endMonth":3,"startDate":"2026-10-20","endDate":"2027-03-05"});
        let at = |s: &str| window(&winter, s.parse().unwrap()).unwrap();
        assert!(!at("2026-10-19").running);
        assert!(at("2027-01-04").running);
        assert_eq!(at("2027-03-06").start.to_string(), "2027-10-01");
        assert!(at("2028-01-01").running);
        assert_eq!(at("2028-01-01").end.to_string(), "2028-03-31");
        assert_eq!(
            day("new-york", "2027-01-01T01:00:00Z".parse().unwrap()).to_string(),
            "2026-12-31"
        );
    }
    #[test]
    fn trip_filter_keeps_only_one_stop_per_destination() {
        let info = json!({"tripDestinationKey":"park"});
        let item = |pin| Entry {
            pin,
            info: &info,
            meta: &OUTINGS[0],
            name: "Park",
            city: "new-york",
            distance: 0.,
            dates: None,
        };
        let rows = [item(1), item(2)];
        assert_eq!(subset(&rows, "winter", "all").len(), 2);
        assert_eq!(subset(&rows, "winter", "1").len(), 1);
        assert!(subset(&rows, "summer", "1").is_empty());
        let params = Params::from([("q".into(), "<user>".into())]);
        let html = header("new-york", &params, 250, "soonest");
        assert!(html.contains("Within 155 mi / 250 km") && html.contains("&lt;user&gt;"));
    }
}
