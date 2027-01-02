// The published guides rank only pins available to this viewer. Preserve
// the unranked listing for older filter links and the full archive.
use super::*;
use crate::db_error;
use std::sync::LazyLock;

const CARS: &str = r#"SELECT "pinId",'electric-vehicles' AS shelf,basis,
    ARRAY["range",charging,acceleration,assistance,space,value,"kidsFriendly"] axes,
    NULL::numeric acclaim FROM "PinCarPerf" WHERE "rubricYear"=2026
    UNION ALL SELECT "pinId",'gasoline',basis,
    ARRAY[power,acceleration,economy,handling,space,value,"kidsFriendly"],NULL::numeric
    FROM "PinGasCarPerf" WHERE "rubricYear"=2026"#;
const HOTELS: &str = r#"SELECT "pinId",'all' AS shelf,basis,
    ARRAY[rooms,service,location,cleanliness,value] axes,acclaim FROM "PinHotel""#;
const GUIDE: &str = r#"WITH rubric AS ({rubric}), eligible AS (
  SELECT p.id,p.title,p."productName",p."utcStartDateTime",r.shelf,r.basis,r.axes,r.acclaim,
    CASE WHEN r.shelf='all' THEN round(CASE WHEN r.acclaim>0
      THEN a.mean*.8+r.acclaim*.2 ELSE a.mean END,1) ELSE round(a.mean,2) END score,
    row_number() OVER(PARTITION BY r.shelf,lower(coalesce(nullif(p."productName",''),p.title))
      ORDER BY p."utcStartDateTime" DESC,p.id DESC) model
  FROM rubric r JOIN "Pin" p ON p.id=r."pinId"
  CROSS JOIN LATERAL (SELECT avg(axis) AS mean,count(axis) AS n FROM unnest(r.axes) AS axis) a
  LEFT JOIN "PinConfidence" pc ON pc."pinId"=p.id
  WHERE p."utcDeletedDateTime" IS NULL AND (r.shelf='all' OR a.n>=4)
    AND ($2::integer IS NULL OR pc.score IS NULL OR pc.score >= $2)
    AND NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,p."userId"),(p."userId",$1)))
    AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=p."companyId")
), ranked AS (
  SELECT e.*,row_number() OVER(PARTITION BY shelf ORDER BY score DESC NULLS LAST,"utcStartDateTime" DESC,id DESC) rank
  FROM eligible e WHERE model=1 OR shelf='all'
), cards AS (
  SELECT r.id,r.title,r."productName",r.shelf,r.basis,r.axes,r.acclaim,r.score,r.rank,
    p."sourceUrl",p.address,c.name company,m.media,
    left(p.description,500) description,coalesce(p."priceLowerBound",p.price) price,p."priceCurrency",
    CASE WHEN r.shelf='all' AND u."locationLatitude" IS NOT NULL AND u."locationLongitude" IS NOT NULL
      THEN round(ST_Distance(p.location,ST_SetSRID(ST_MakePoint(u."locationLongitude",u."locationLatitude"),4326)::geography)/1000) END distance,
    EXISTS(SELECT FROM "Like" l WHERE l."pinId"=p.id AND l."userId"=$1 AND l."utcDeletedDateTime" IS NULL) liked
  FROM ranked r JOIN "Pin" p ON p.id=r.id LEFT JOIN "Company" c ON c.id=p."companyId"
  LEFT JOIN "User" u ON u.id=$1 AND $1>0 AND r.shelf='all'
  LEFT JOIN LATERAL (
    SELECT json_agg(media) AS media FROM (
      SELECT m."thumbName",m."originalUrl",m.type,m."authorName"
      FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
      WHERE pm."pinId"=r.id AND pm."utcDeletedDateTime" IS NULL AND coalesce(pm.weight,1)>=1
        AND (m."thumbName" IS NOT NULL OR m.type IN ('1','3'))
      ORDER BY m.type='3' DESC,pm.weight DESC,pm.id LIMIT 10
    ) media
  ) m ON true
  WHERE r.shelf='all' OR r.rank<=24
) SELECT row_to_json(cards) FROM cards ORDER BY shelf,rank"#;

pub(super) async fn cars(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Html<String>> {
    guide(&app, &headers, &q, false).await
}
pub(super) async fn travel(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Html<String>> {
    guide(&app, &headers, &q, true).await
}
async fn guide(app: &App, headers: &HeaderMap, q: &Params, travel: bool) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(app, headers).await?;
    let (title, path, condition, rubric) = if travel {
        (
            "Travel",
            "/travel",
            r#"EXISTS(SELECT FROM "PinTag" x WHERE x."pinId"=p.id AND x.name IN ('Travel','Tourism')) OR EXISTS(SELECT FROM "PinHotel" x WHERE x."pinId"=p.id)"#,
            HOTELS,
        )
    } else {
        (
            "Cars",
            "/cars",
            r#"EXISTS(SELECT FROM "PinCarPerf" x WHERE x."pinId"=p.id) OR EXISTS(SELECT FROM "PinGasCarPerf" x WHERE x."pinId"=p.id)"#,
            CARS,
        )
    };
    if q.get("view").is_some_and(|s| s == "all")
        || [
            "q",
            "offset",
            "f",
            "created_within",
            "created_since",
            "near",
        ]
        .iter()
        .any(|k| q.contains_key(*k))
    {
        return search::listing(app, q, zone(headers), viewer, title, path, condition).await;
    }
    let db = app.db().await?;
    let setting = db
        .query_opt(
            r#"SELECT value FROM "AppSetting" WHERE key='timelineConfidence'"#,
            &[],
        )
        .await
        .map_err(db_error)?
        .map(|r| r.get::<_, Value>(0))
        .unwrap_or(Value::Null);
    let threshold = (setting["enabled"] != false).then(|| {
        setting["threshold"]
            .as_i64()
            .filter(|x| (0..=100).contains(x))
            .unwrap_or(70) as i32
    });
    let mut pins = db
        .query(&GUIDE.replace("{rubric}", rubric), &[&viewer, &threshold])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| row.get::<_, Value>(0))
        .collect::<Vec<_>>();
    let ids = pins.iter().map(|p| id(p) as i32).collect::<Vec<_>>();
    timeline::translate(&db, &mut pins, &ids, locale::current()).await?;
    drop(db);
    if travel {
        for pin in &mut pins {
            enrich(pin);
        }
    }
    Ok(doc(title, "", &render(&pins, q, travel)))
}

const CAR_TABS: &[(&str, &str)] = &[
    ("electric-vehicles", "Best electric cars"),
    ("gasoline", "Best gasoline cars"),
];
const COLLECTIONS: &[(&str, &str)] = &[
    ("all", "All Curated Resorts"),
    ("top-resorts", "Top Ranked"),
    ("coastal-escapes", "Island & Coast"),
    ("cultural-sanctuaries", "Historic"),
    ("wonder-retreats", "Alpine"),
    ("kids-family", "Family"),
    ("budget-friendly", "Budget"),
];
const SEASONS: &[(&str, &str)] = &[
    ("all", "All Year"),
    ("spring", "Spring (Mar – May)"),
    ("summer", "Summer (Jun – Aug)"),
    ("autumn", "Autumn (Sep – Nov)"),
    ("winter", "Winter (Dec – Feb)"),
];
const ACTIVITIES: &[(&str, &str)] = &[
    ("all", "All activities"),
    ("Kids", "Kids & Family"),
    ("Culture", "Culture & Heritage"),
    ("Wellness", "Thermal & Wellness"),
    ("Water", "Coral & Ocean"),
    ("Snow", "Arctic & Snow"),
    ("Adventure", "Expeditions"),
    ("Dining", "Gastronomy"),
    ("Nature", "Wildlife & Nature"),
];

static RESORTS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    let root = std::env::var_os("CHRONOPIN_ROOT").unwrap_or_else(|| ".".into());
    let path = std::path::PathBuf::from(root).join("src/server/data/travelResorts.json");
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|v| (field(&v, "sourceUrl").to_owned(), v))
        .collect()
});

pub(super) fn nightly_rate(pin: &Value) -> String {
    let mut hotel = json!({"id":id(pin), "sourceUrl":field(pin,"sourceUrl"), "price":pin["price"], "priceCurrency":pin["priceCurrency"]});
    enrich(&mut hotel);
    field(&hotel, "rate").to_owned()
}

fn enrich(pin: &mut Value) {
    let addition = RESORTS
        .get(field(pin, "sourceUrl"))
        .unwrap_or(&CURATED[id(pin).to_string()]);
    pin["destination"] = addition["destination"].clone();
    pin["shelves"] = addition["shelves"].clone();
    pin["activities"] = addition["topActivities"].clone();
    pin["months"] = addition["bestTimeToGo"]["recommendedMonths"].clone();
    if pin["months"].is_null() && field(pin, "destination").contains("Orlando") {
        pin["months"] = json!([1, 2, 3, 4, 11, 12]);
    }
    pin["climate"] = addition["bestTimeToGo"]["weatherSummary"].clone();
    if let Some(n) = addition["pricePerNight"]["amount"].as_f64() {
        pin["night"] = json!(n);
        pin["rate"] = addition["pricePerNight"]["formatted"].clone();
    } else if let Some(n) = pin["price"].as_f64().filter(|n| *n > 0. && *n <= 10000.) {
        let currency = field(pin, "priceCurrency").to_owned();
        let usd = currency.is_empty() || currency == "USD";
        pin["rate"] = json!(if usd {
            format!("${n:.0}")
        } else {
            format!("{currency} {n:.0}")
        });
        if usd {
            pin["night"] = json!(n);
        }
    }
}

fn member(p: &Value, shelf: &str) -> bool {
    shelf == "all" || field(p, "shelf") == shelf || items(p, "shelves").iter().any(|s| s == shelf)
}
fn prime(p: &Value, season: &str) -> bool {
    items(p, "months")
        .iter()
        .filter_map(Value::as_u64)
        .any(|m| match m {
            3..=5 => season == "spring",
            6..=8 => season == "summer",
            9..=11 => season == "autumn",
            1 | 2 | 12 => season == "winter",
            _ => false,
        })
}
fn activity(p: &Value, selected: &str) -> bool {
    selected == "all"
        || items(p, "activities")
            .iter()
            .any(|a| a["category"] == selected || selected == "Kids" && a["kidsFriendly"] == true)
}
fn name(p: &Value) -> String {
    esc(p["productName"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| field(p, "title")))
}
fn tab_url(q: &Params, key: &str, value: &str, target: &str) -> String {
    let mut link = form_urlencoded::Serializer::new(String::new());
    for k in ["season", "activity", "shelf", "sort", "page"] {
        if k == key {
            link.append_pair(k, value);
        } else if k != "page"
            && let Some(v) = q.get(k).filter(|v| v.len() <= 30)
        {
            link.append_pair(k, v);
        }
    }
    format!("?{}#{target}", esc(&link.finish()))
}
fn filter(
    out: &mut String,
    q: &Params,
    key: &str,
    title: &str,
    heading: &str,
    choices: &[(&str, &str)],
) {
    let _ = write!(
        out,
        r#"<section id="{key}" class="explore-filter"><strong>{title}</strong><h2>{heading}</h2><nav aria-label="{title}">"#
    );
    for (value, label) in choices {
        let picked = if q.get(key).map(String::as_str).unwrap_or("all") == *value {
            r#" aria-current="location""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="{}"{picked}>{}</a>"#,
            tab_url(q, key, value, key),
            esc(label)
        );
    }
    out.push_str("</nav></section>");
}

fn render(pins: &[Value], q: &Params, travel: bool) -> String {
    let (path, wordmark, eyebrow, heading, description, tabs) = if travel {
        (
            "/travel",
            "The travel guide",
            "WHERE TO STAY. WHEN TO GO.",
            "The resorts worth <em>the journey.</em> And when to go.",
            "The best luxury resorts and destinations on Chronopin, ranked on the published hotel rubric of rooms, service, location, cleanliness, value and critic acclaim.",
            COLLECTIONS,
        )
    } else {
        (
            "/cars",
            "The car guide",
            "RANKED ON THE SPECS.",
            "The cars worth <em>the drive.</em>",
            "The best new cars on Chronopin, ranked on one published rubric of range, charging, acceleration, driver assistance, space and value, each with the figures behind its score.",
            CAR_TABS,
        )
    };
    let mut out = format!(
        r#"<div class="catalog explore" data-landing><div class="catalog-inner"><nav class="catalog-wordmark"><a href="{path}"><span aria-hidden="true">✳</span>{wordmark}</a></nav><header class="catalog-hero"><div><strong>{eyebrow}</strong><h1>{heading}</h1><p>{description}</p></div>"#
    );
    let featured = pins
        .iter()
        .filter(|p| catalog::has_picture(p))
        .min_by_key(|p| !travel || id(p) != 15302);
    if let Some(p) = featured {
        let title = name(p);
        let copy = format!(
            r#"<small>{}</small><h2 dir="auto">{title}</h2><span>See the full rating <i aria-hidden="true">↗</i></span>"#,
            esc(field(p, if travel { "destination" } else { "company" }))
        );
        out.push_str(&catalog::gallery(
            p,
            &href(p),
            &title,
            "CHRONOPIN SELECTION",
            Some(&copy),
        ));
    } else {
        out.push_str(r#"<div class="catalog-feature"><span class="catalog-mark" aria-hidden="true">✳</span></div>"#);
    }
    out.push_str("</header>");
    if travel {
        filter(
            &mut out,
            q,
            "season",
            "WHEN ARE YOU TRAVELLING?",
            "Match resorts to their optimal climate and season",
            SEASONS,
        );
        filter(
            &mut out,
            q,
            "activity",
            "SIGNATURE EXPERIENCES &amp; TOP ACTIVITIES",
            "Explore retreats by their standout activities",
            ACTIVITIES,
        );
        out.push_str(r#"<div class="explore-heading"><strong>CURATED COLLECTIONS</strong><h2>Something extraordinary for every journey.</h2></div>"#);
    } else {
        out.push_str(r#"<div class="explore-heading"><strong>THE SHELVES</strong><h2>Something good on every shelf.</h2></div>"#);
    }
    let shelves = tabs
        .iter()
        .copied()
        .filter(|(k, _)| pins.iter().any(|p| member(p, k)))
        .collect::<Vec<_>>();
    let (shelf, label) = shelves
        .iter()
        .copied()
        .find(|(k, _)| q.get("shelf").is_some_and(|v| v.as_str() == *k))
        .or_else(|| shelves.first().copied())
        .unwrap_or(("all", "Selections"));
    out.push_str(r#"<nav id="shelves" class="catalog-shelves" aria-label="Collections">"#);
    for (key, title) in shelves {
        let count = pins.iter().filter(|p| member(p, key)).count();
        let picked = if key == shelf {
            r#" aria-current="location""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="{}"{picked}>{} · {count:02}</a>"#,
            tab_url(q, "shelf", key, "shelves"),
            esc(title)
        );
    }
    out.push_str("</nav>");
    let selected = |k: &str| q.get(k).map(String::as_str).unwrap_or("all");
    let season = selected("season");
    let sort = selected("sort");
    let mut cards = pins
        .iter()
        .filter(|p| member(p, shelf) && (!travel || activity(p, selected("activity"))))
        .collect::<Vec<_>>();
    if travel {
        let key = match sort {
            "price-asc" | "price-desc" => "night",
            "distance-asc" | "distance-desc" => "distance",
            _ => "score",
        };
        cards.sort_by(|a, b| {
            prime(b, season).cmp(&prime(a, season)).then_with(|| {
                match (a[key].as_f64(), b[key].as_f64()) {
                    (Some(x), Some(y)) if sort.ends_with("-asc") => x.total_cmp(&y),
                    (Some(x), Some(y)) => y.total_cmp(&x),
                    (x, y) => y.is_some().cmp(&x.is_some()),
                }
            })
        });
        out.push_str(r#"<nav class="explore-sort" aria-label="Sort resorts">"#);
        for (k, caption) in [
            ("rating", "Rating"),
            ("price", "Price"),
            ("distance", "Distance"),
        ] {
            if k == "distance" && !pins.iter().any(|p| p["distance"].is_number()) {
                continue;
            }
            let picked = sort.starts_with(k) || (k == "rating" && sort == "all");
            let asc = if picked {
                !sort.ends_with("-asc")
            } else {
                k != "rating"
            };
            let next = format!("{k}-{}", if asc { "asc" } else { "desc" });
            let arrow = if !picked {
                ""
            } else if asc {
                " ↓"
            } else {
                " ↑"
            };
            let _ = write!(
                out,
                r#"<a href="{}">{caption}{arrow}</a>"#,
                tab_url(q, "sort", &next, "shelves")
            );
        }
        out.push_str(r#"<a href="/map">Map ↗</a></nav>"#);
    }
    let _ = write!(
        out,
        r#"<section id="selections"><h2>{}<small>{:02}</small></h2><div class="catalog-grid">"#,
        esc(label),
        cards.len()
    );
    let size = if travel { 18 } else { 24 };
    let pages = cards.len().div_ceil(size).max(1);
    let page = q
        .get("page")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, pages);
    for p in cards.iter().skip((page - 1) * size).take(size) {
        card_html(&mut out, p, label, travel, prime(p, season));
    }
    if cards.is_empty() {
        let _ = write!(
            out,
            r#"<p>No matching ratings. <a href="{path}?view=all">Browse all pins</a></p>"#
        );
    }
    out.push_str("</div></section>");
    for (n, text) in [(page - 1, "← Previous"), (page + 1, "Next →")] {
        if n > 0 && n <= pages {
            let _ = write!(
                out,
                r#"<a class="pager" href="{}">{text}</a>"#,
                tab_url(q, "page", &n.to_string(), "selections")
            );
        }
    }
    out.push_str("</div></div>");
    out
}

// The curated activity records have categories but no activity photography.
fn activity_icon(category: &str) -> &'static str {
    match category {
        "Water" => "M3 15q3-3 6 0t6 0t6 0M3 20q3-3 6 0t6 0t6 0M12 2v9H5zM15 6l4 5h-4z",
        "Culture" => "M2 9l10-6 10 6zM6 12v6m6-6v6m6-6v6M3 21h18",
        "Nature" => "M3 21l13-13M6 18C0 4 14 7 21 3c0 12-3 19-15 15Z",
        "Kids" => "M12 2l3 7 7 1-5 5 1 7-6-4-6 4 1-7-5-5 7-1z",
        "Dining" => "M6 3v18M3 3v6q3 4 6 0V3M19 21V3q-5 3-5 10h5",
        "Snow" => "M12 2v20M3 7l18 10M3 17L21 7M9 4l3 3 3-3M9 20l3-3 3 3",
        "Wellness" => "M12 21C6 21 3 16 2 10q9 1 10 11q1-10 10-11q-2 11-10 11ZM8 11l4-8 4 8",
        _ => "M2 20L10 4l5 10 3-5 5 11zM7 10l3 2 3-2",
    }
}

fn card_html(out: &mut String, p: &Value, label: &str, travel: bool, peak: bool) {
    let url = href(p);
    let name = name(p);
    let info = if travel && !field(p, "destination").is_empty() {
        field(p, "destination")
    } else if travel {
        field(p, "address")
    } else {
        field(p, "company")
    };
    let _ = write!(
        out,
        r#"<article><button class="explore-like" type="button" data-toggle="/api/pins/{}/like" aria-label="Like" aria-pressed="{}">♥</button>{}<div><small>{}"#,
        id(p),
        p["liked"] == true,
        catalog::gallery(p, &url, &name, &esc(label), None),
        esc(info)
    );
    if let Some(score) = p["score"].as_f64() {
        let _ = write!(out, "<span>★ {score}/5</span>");
    }
    let _ = write!(
        out,
        r#"</small><h3 dir="auto"><a href="{url}">{name}</a></h3>"#
    );
    if let Some(km) = p["distance"].as_f64() {
        let _ = write!(out, "<p>{km} km from your saved location</p>");
    }
    let axes: &[&str] = if travel {
        &["Rooms", "Service", "Location", "Cleanliness", "Value"]
    } else if p["shelf"] == "gasoline" {
        &[
            "Power",
            "Acceleration",
            "Economy",
            "Handling",
            "Space",
            "Value",
            "Kids friendly",
        ]
    } else {
        &[
            "Range",
            "Charging",
            "Acceleration",
            "Assistance",
            "Space",
            "Value",
            "Kids friendly",
        ]
    };
    out.push_str(r#"<div class="explore-scores">"#);
    for (axis, n) in axes.iter().zip(items(p, "axes")) {
        if let Some(score) = n.as_f64() {
            let _ = write!(out, "<span>{axis} {score}</span>");
        }
    }
    if let Some(acclaim) = p["acclaim"].as_f64().filter(|n| *n > 0.) {
        let _ = write!(out, "<span>Acclaim {acclaim}</span>");
    }
    out.push_str("</div>");
    let raw = p["basis"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| field(p, "description"));
    let plain = scraper::Html::parse_fragment(raw)
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ");
    if !plain.is_empty() {
        let _ = write!(out, r#"<p dir="auto">{}</p>"#, esc(&plain));
    }
    if travel {
        let months = items(p, "months")
            .iter()
            .filter_map(|n| n.as_u64().filter(|v| (1..=12).contains(v)))
            .map(|n| {
                [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ][n as usize - 1]
            })
            .collect::<Vec<_>>();
        if !months.is_empty() {
            let _ = write!(
                out,
                r#"<div class="explore-timing"><strong>{}</strong> {}</div>"#,
                if peak {
                    "Prime season"
                } else {
                    "Best time to go"
                },
                months.join(" · ")
            );
        }
        if !field(p, "climate").is_empty() {
            let _ = write!(
                out,
                r#"<div class="explore-timing"><strong>Climate guide</strong><p>{}</p></div>"#,
                esc(field(p, "climate"))
            );
        }
        if !items(p, "activities").is_empty() {
            out.push_str(r#"<div class="resort-activities"><strong>Top activities</strong><ul>"#);
            for activity in items(p, "activities") {
                let category = field(activity, "category");
                let _ = write!(
                    out,
                    r#"<li><svg aria-hidden="true" viewBox="0 0 24 24"><path d="{}"/></svg><div><small>{}</small>{}</div></li>"#,
                    activity_icon(category),
                    esc(category),
                    esc(field(activity, "title"))
                );
            }
            out.push_str("</ul></div>");
        }
        out.push_str(r#"<div class="explore-rate">"#);
        if !field(p, "rate").is_empty() {
            let _ = write!(out, "<span>{} / night</span>", esc(field(p, "rate")));
        }
        let src = field(p, "sourceUrl");
        if safe_url(src) {
            let _ = write!(
                out,
                r#"<a target="_blank" rel="noopener noreferrer" href="{}">Source ↗</a>"#,
                esc(src)
            );
        }
        out.push_str("</div>");
    } else {
        out.push_str(r#"<div class="explore-rate">Chronopin · 2026 car rubric</div>"#);
    }
    out.push_str("</div></article>");
}

// Compact edition of the original travel guide, keyed by its published pin IDs.
// Newer additions are keyed by source URL in travelResorts.json.
static CURATED: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(r##"{
"15302": {"destination":"Higashiyama, Kyoto, Japan","shelves":["top-resorts","cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Private Kennin-ji Zen Temple Morning Meditation","category":"Culture"},{"title":"Auriga Spa Geisha Beauty & Botanical Onsen Ritual","category":"Wellness"},{"title":"Higashiyama Kaiseki & Rare Sake Pairing Masterclass","category":"Dining"},{"title":"Traditional Wagashi Sweet-Making & Origami Family Workshop","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1250,"formatted":"$1,250 – $2,400"}},
"15289": {"destination":"Pefkos, Rhodes, Greece","shelves":["top-resorts","coastal-escapes"],"bestTimeToGo":{"recommendedMonths":[5,6,9,10]},"topActivities":[{"title":"Private Aegean Catamaran & Hidden Coves Charter","category":"Water"},{"title":"Lindos Acropolis Sunrise Temple Ascent","category":"Culture"},{"title":"Rhodesian Vineyard & Olive Grove Wine Tasting","category":"Dining"},{"title":"Valley of the Butterflies Nature Safari & Medieval Castle Hunt","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":600,"formatted":"$600 – $1,200"}},
"15293": {"destination":"Bay of Saint-Tropez, French Riviera, France","shelves":["coastal-escapes"],"bestTimeToGo":{"recommendedMonths":[5,6,9,10]},"topActivities":[{"title":"Bay of Saint-Tropez Private Riva Yacht Navigation","category":"Water"},{"title":"COMO Shambhala Urban Escape Holistic Wellness","category":"Wellness"},{"title":"Côtes de Provence Vineyard Tour & Private Cellar Tasting","category":"Dining"},{"title":"Little Sailors Wooden Model Boat Regatta & Gelato Tasting","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1250,"formatted":"$1,250 – $2,500"}},
"15275": {"destination":"Costa Mujeres, Quintana Roo, Mexico","shelves":["coastal-escapes","kids-family"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,4]},"topActivities":[{"title":"Isla Mujeres Private Catamaran Snorkel & Sandbar Sail","category":"Water"},{"title":"Chichén Itzá & Cenote Private Helicopter Expedition","category":"Culture"},{"title":"Iridium Spa Mayan Honey & Sacred Melipona Ritual","category":"Wellness"},{"title":"Little Treasures Mayan Chocolate & Sacred Melipona Bee Farm","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":650,"formatted":"$650 – $1,350"}},
"15274": {"destination":"Getsemaní, Cartagena de Indias, Colombia","shelves":["top-resorts"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,4]},"topActivities":[{"title":"Historic Walled City & Getsemaní Street Art Walking Tour","category":"Culture"},{"title":"Rosario Islands Private Catamaran Coral Snorkel","category":"Water"},{"title":"Rooftop Caribbean Sunset & Colombian Rum Degustation","category":"Dining"},{"title":"Castillo San Felipe Secret Tunnels & Pirate Lore Family Walk","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":750,"formatted":"$750 – $1,400"}},
"15295": {"destination":"Kalo Livadi, Mykonos, Greece","shelves":["coastal-escapes"],"bestTimeToGo":{"recommendedMonths":[5,6,9]},"topActivities":[{"title":"Delos Island Sacred UNESCO Sanctuary Private Charter","category":"Culture"},{"title":"Aegean Cliffside Sunset Yoga & Mediterranean Spa","category":"Wellness"},{"title":"Cycladic Catch-of-the-Day Alfresco Seafood Feast","category":"Dining"},{"title":"Little Explorers Aegean Tidepool Safari & Sandcastle Camp","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1300,"formatted":"$1,300 – $2,600"}},
"15278": {"destination":"East Cape, Baja California Sur, Mexico","shelves":["top-resorts","coastal-escapes"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3,4]},"topActivities":[{"title":"Sea of Cortez Private Catamaran & Jacques Cousteau Snorkel","category":"Water"},{"title":"Aman Spa Temazcal Sweat Lodge & Baja Herb Healing","category":"Wellness"},{"title":"East Cape Desert Dune Sunset UTV Expedition","category":"Adventure"},{"title":"Cabo Pulmo Marine Reserve Junior Coral Reef Explorer","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1950,"formatted":"$1,950 – $3,500"}},
"4129": {"destination":"Anse Intendance, Mahé, Seychelles","shelves":["top-resorts","coastal-escapes","kids-family"],"bestTimeToGo":{"recommendedMonths":[4,5,10,11]},"topActivities":[{"title":"Anse Intendance Whale Shark & Coral Reef Snorkeling","category":"Water"},{"title":"Cheval Blanc Spa Guerlain Island Wellness Pavilions","category":"Wellness"},{"title":"Morne Seychellois National Park Forest Canopy Trek","category":"Nature"},{"title":"Le Carrousel Kids Club Giant Aldabra Tortoise Feeding","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":2600,"formatted":"$2,600 – $5,200"}},
"15279": {"destination":"Palm Beach, Aruba","shelves":["coastal-escapes","kids-family"],"bestTimeToGo":{"recommendedMonths":[1,2,3,4,5,6,7,8]},"topActivities":[{"title":"Antilla Shipwreck & Boca Catalina Coral Snorkel","category":"Water"},{"title":"Arikok National Park Rugged 4x4 Desert Safari","category":"Adventure"},{"title":"Aloe Vera & Caribbean Sea Salt Oceanfront Spa","category":"Wellness"},{"title":"Aruba Butterfly Farm & Baby Sea Turtle Coastal Watch","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":420,"formatted":"$420 – $850"}},
"15280": {"destination":"South Beach, Miami Beach, Florida, USA","shelves":["coastal-escapes"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3,4]},"topActivities":[{"title":"South Beach Art Deco Historic Architectural Walking Tour","category":"Culture"},{"title":"Biscayne Bay Private Sunset Catamaran Charter","category":"Water"},{"title":"Subterranean Club & Iconic Oceanfront Pool Cabana Service","category":"Dining"},{"title":"Miami Children’s Museum & Biscayne Bay Manatee Boat Tour","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":550,"formatted":"$550 – $1,250"}},
"15294": {"destination":"Riva degli Schiavoni, Venice, Italy","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[4,5,9,10]},"topActivities":[{"title":"Private Twilight Venetian Gondola Serenade & Canal Tour","category":"Culture"},{"title":"Murano Private Glassblowing Foundry & Master Artisan Tour","category":"Culture"},{"title":"Terrazza Danieli Lagoon-View Gastronomic Degustation","category":"Dining"},{"title":"Carnival Masquerade Mask Painting & Murano Glass Junior Camp","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1450,"formatted":"$1,450 – $2,900"}},
"15292": {"destination":"Piazza del Parlamento, Rome, Italy","shelves":["top-resorts","cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[4,5,9,10,11]},"topActivities":[{"title":"Private After-Hours Pantheon & Piazza Navona Walk","category":"Culture"},{"title":"Subterranean Terme Roman Thermal Bath Sanctuary","category":"Wellness"},{"title":"Chef-Led Campo de' Fiori Market & Rooftop Masterclass","category":"Dining"},{"title":"Junior Gladiator School & Ancient Roman Mosaic Workshop","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1200,"formatted":"$1,200 – $2,200"}},
"15290": {"destination":"Salé / Rabat, Morocco","shelves":["top-resorts","cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,9,10,11]},"topActivities":[{"title":"Kasbah of the Udayas & Andalusian Gardens Private Walk","category":"Culture"},{"title":"Bouregreg Marina Royal Yacht Cruise","category":"Water"},{"title":"Traditional Moroccan Argan & Orange Blossom Hammam","category":"Wellness"},{"title":"Rabat National Zoological Garden Atlas Lion Safari","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":550,"formatted":"$550 – $1,100"}},
"15303": {"destination":"Bayswater, London, United Kingdom","shelves":["top-resorts"],"bestTimeToGo":{"recommendedMonths":[5,6,7,8,9]},"topActivities":[{"title":"Six Senses Integrated Biohacking & Hydrotherapy Spa","category":"Wellness"},{"title":"Hyde Park Sunrise Jogging & Serpentine Boating","category":"Nature"},{"title":"Bespoke Bayswater Antique & Portobello Road Discovery","category":"Culture"},{"title":"Diana Memorial Pirate Ship Playground & Serpentine Boating","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1100,"formatted":"$1,100 – $2,100"}},
"15287": {"destination":"Mount Emei, Sichuan, China","shelves":["wonder-retreats"],"bestTimeToGo":{"recommendedMonths":[9,10,11,4,5]},"topActivities":[{"title":"Golden Summit Sunrise & Sea of Clouds Pilgrimage","category":"Culture"},{"title":"Natural Geothermal Hot Spring & Sichuan Tea Bathing","category":"Wellness"},{"title":"Mount Emei Wild Bamboo & Sichuan Gourmet Degustation","category":"Dining"},{"title":"Mount Emei Wild Forest Monkey Watching & Tea Bush Planting","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":280,"formatted":"$280 – $620"}},
"763": {"destination":"Jukkasjärvi, Swedish Lapland","shelves":["wonder-retreats","kids-family"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,6,7]},"topActivities":[{"title":"Torne River Pure Ice Sculpting Masterclass","category":"Snow"},{"title":"Aurora Borealis Siberian Husky Sledding Safari","category":"Snow"},{"title":"Indigenous Sámi Reindeer Sled & Lavvu Hearth Dinner","category":"Culture"},{"title":"Indigenous Sámi Reindeer Sledding & Family Hearth Storytelling","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":350,"formatted":"$350 – $1,150"}},
"520": {"destination":"Dubai Marina, Dubai, United Arab Emirates","shelves":["wonder-retreats"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3]},"topActivities":[{"title":"World's Highest Infinity Pool Skyline Swim","category":"Water"},{"title":"Dubai Marina Private Luxury Sunset Yacht Charter","category":"Water"},{"title":"Sky-High 82nd-Floor Observation Lounge & Mixology","category":"Dining"},{"title":"Aquaventure Waterpark VIP Family Day & Lost Chambers Aquarium","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":190,"formatted":"$190 – $490"}},
"15288": {"destination":"Klotild Palace, Budapest, Hungary","shelves":["top-resorts","cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[4,5,6,9,10]},"topActivities":[{"title":"Danube River Private Vintage Wooden Speedboat Cruise","category":"Water"},{"title":"Historic Thermal Bath & Mineral Hydrotherapy Circuit","category":"Wellness"},{"title":"Tokaj Aszú Masterclass & Hungarian Caviar Tasting","category":"Dining"},{"title":"Budapest Children’s Railway & Forest Hills Cogwheel Tram","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":700,"formatted":"$700 – $1,300"}},
"15285": {"destination":"Nara, Kansai, Japan","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Meiji-Era Red Brick Architectural Heritage Walk","category":"Culture"},{"title":"Nara Park Sacred Sika Deer & Kasuga Taisha Shrine Dawn Walk","category":"Nature"},{"title":"Nara Fermented Herbal Bath & Healing Japanese Spa","category":"Wellness"},{"title":"Nara Park Sacred Sika Deer Feeding & Family Biscuit Trail","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":540,"formatted":"$540 – $1,080"}},
"15282": {"destination":"Gion Yasaka Kaikan, Kyoto, Japan","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Gion Geiko & Maiko Private Ochaya Tea Ceremony","category":"Culture"},{"title":"Higashiyama Heritage Zen Temple & Dry Garden Stroll","category":"Nature"},{"title":"Kyo-Kaiseki Seasonal Culinary Masterclass","category":"Dining"},{"title":"Kyoto Railway Museum & Traditional Hand-Dyeing Family Craft","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":750,"formatted":"$750 – $1,500"}},
"4058": {"destination":"Crown Building, Fifth Avenue, New York City, USA","shelves":["top-resorts"],"bestTimeToGo":{"recommendedMonths":[4,5,6,9,10,11]},"topActivities":[{"title":"Three-Story Flagship Aman Spa & Private Banya Suites","category":"Wellness"},{"title":"Central Park South Private Sunrise Architectural Tour","category":"Culture"},{"title":"Nama Japanese Washoku & Terrace Teppanyaki Experience","category":"Dining"},{"title":"Central Park Zoo & Belvedere Castle Discovery Safari","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":2200,"formatted":"$2,200 – $3,800"}},
"15283": {"destination":"Akasaka, Minato, Tokyo, Japan","shelves":["top-resorts"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Biophilic Urban Nature Meditation & Plant Styling Workshop","category":"Wellness"},{"title":"Hie Shrine Ceremonial Torii Walk & Akasaka Heritage Tour","category":"Culture"},{"title":"Farm-to-Table Sustainable Japanese Degustation","category":"Dining"},{"title":"teamLab Planets Interactive Water & Sensory Digital Art","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":750,"formatted":"$750 – $1,350"}},
"15284": {"destination":"Marunouchi, Chiyoda, Tokyo, Japan","shelves":["top-resorts"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Imperial Palace Outer Garden Jogging & Biking","category":"Nature"},{"title":"Maison Marunouchi French Bistro Masterclass","category":"Dining"},{"title":"Traditional Japanese Onsen-Style Hot Spring Bathing","category":"Wellness"},{"title":"Tokyo Station Bullet Train Conductor & Shinkansen Experience","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":1100,"formatted":"$1,100 – $1,950"}},
"15276": {"destination":"French Quarter, Charleston, South Carolina, USA","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Charleston Harbor Historic Schooner Sunset Sail","category":"Water"},{"title":"Historic French Quarter Wrought Iron & Garden Walk","category":"Culture"},{"title":"Lowcountry She-Crab Soup & Fresh Carolina Oyster Roast","category":"Dining"},{"title":"South Carolina Aquarium Sea Turtle Hospital & Harbor Dolphin Tour","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":450,"formatted":"$450 – $850"}},
"15277": {"destination":"Las Vegas Strip, Nevada, USA","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Vanderpump Garden Cocktail Masterclass & Tea Degustation","category":"Dining"},{"title":"Opulent French-Gothic Spa & Hydrotherapy Plunge Pools","category":"Wellness"},{"title":"Private Bellagio Fountains & Strip Helicopter Twilight Flight","category":"Adventure"},{"title":"Shark Reef Aquarium Mandalay Bay & Bellagio Floral Garden Walk","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":180,"formatted":"$180 – $420"}},
"3404": {"destination":"Southwest Las Vegas, Nevada, USA","shelves":["wonder-retreats","kids-family"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Bel-Aire Backyard Pool Club Cabana Relaxation","category":"Wellness"},{"title":"Red Rock Canyon Scenic Loop & Sunrise Hiking","category":"Adventure"},{"title":"Nicco's Prime Cuts & Craft Culinary Degustation","category":"Dining"},{"title":"Red Rock Canyon Junior Ranger Dinosaur Track & Fossil Trail","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":150,"formatted":"$150 – $380"}},
"3234": {"destination":"Chula Vista Bayfront, San Diego, California, USA","shelves":["wonder-retreats","kids-family"],"bestTimeToGo":{"recommendedMonths":[6,7,8,9,10]},"topActivities":[{"title":"Expansive Bayside Waterpark & FlowRider Surfing","category":"Water"},{"title":"San Diego Bayfront Promenade Sunset Biking & Sailing","category":"Nature"},{"title":"Relâche Spa Coastal Botanical Treatments & Vitality Pools","category":"Wellness"},{"title":"Camp Gaylord Junior Marine Explorer & Scavenger Quest","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":280,"formatted":"$280 – $550"}},
"15286": {"destination":"Sakae, Nagoya, Japan","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Nagoya Castle Golden Shachihoko & Honmaru Palace Tour","category":"Culture"},{"title":"Atsuta Jingu Sacred Cedar Forest Shinto Shrine Walk","category":"Nature"},{"title":"Hitsumabushi Charred Eel & Local Sake Tasting Masterclass","category":"Dining"},{"title":"SCMAGLEV Railway Park & High-Speed Bullet Train Simulator","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":280,"formatted":"$280 – $570"}},
"15291": {"destination":"Corniche, Jeddah, Saudi Arabia","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3]},"topActivities":[{"title":"Al-Balad UNESCO Historic District Coral Architecture Walk","category":"Culture"},{"title":"Red Sea Coastline Private Yacht & Coral Reef Diving","category":"Water"},{"title":"Raffles Spa Traditional Arabian Oud Hammam Ritual","category":"Wellness"},{"title":"Red Sea Floating Mosque Walk & Fakieh Aquarium Dolphin Show","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":800,"formatted":"$800 – $1,600"}},
"15281": {"destination":"Rainey Street Historic District, Austin, Texas, USA","shelves":["cultural-sanctuaries"],"bestTimeToGo":{"recommendedMonths":[3,4,5,10,11]},"topActivities":[{"title":"Lady Bird Lake Sunrise Paddleboarding & Kayak Tour","category":"Water"},{"title":"Ann and Roy Butler Hike-and-Bike Trail Guided Run","category":"Nature"},{"title":"Hill Country Heritage Smokehouse & Craft Cider Tasting","category":"Dining"},{"title":"Barton Springs Splash & Thinkery Children’s Museum Day","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":350,"formatted":"$350 – $750"}},
"836": {"destination":"Krausnick-Halbe, Brandenburg, Germany","shelves":["wonder-retreats","kids-family"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3,4]},"topActivities":[{"title":"Indoor Tropical Sea & Whitewater River Rapids","category":"Water"},{"title":"World’s Largest Indoor Rainforest Ecosystem Walk","category":"Nature"},{"title":"Island Airship 60-Metre Hot Air Balloon Flight","category":"Adventure"},{"title":"Tropino Kids Club Giant Climbing Jungle, Bumper Boats & Kart Track","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":130,"formatted":"$130 – $380"}},
"5156": {"destination":"Frisco, Texas, USA","shelves":["wonder-retreats","kids-family"],"bestTimeToGo":{"recommendedMonths":[3,4,5,9,10,11]},"topActivities":[{"title":"Universal Kids Theme Park VIP Early Park Access","category":"Adventure"},{"title":"Zero-Entry Family Lagoon Pool & Splash Water Playground","category":"Water"},{"title":"Themed Character Dining & Interactive Storybook Breakfast","category":"Dining"},{"title":"Camp Universal Interactive Animated Character Quest","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":220,"formatted":"$220 – $480"}},
"15801": {"destination":"Khao Sok National Park, Surat Thani, Thailand","shelves":["kids-family","budget-friendly"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,4]},"topActivities":[{"title":"Khao Sok Cheow Lan Lake & Emerald Cave Longtail Boat Safari","category":"Water"},{"title":"Dawn Gibbon Trek & Canopy Bamboo Birdwatching Walk","category":"Nature"},{"title":"Midnight Rainforest Flashlight Safari & Night River Tubing","category":"Adventure"},{"title":"Sok River Gentle Bamboo Rafting & Cliffside Monkey Spotting","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":75,"formatted":"$75 – $145"}},
"15802": {"destination":"El Nido, Bacuit Bay, Palawan, Philippines","shelves":["budget-friendly"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,4,5]},"topActivities":[{"title":"Bacuit Archipelago Secret Lagoon & Big Lagoon Private Outrigger Safari","category":"Water"},{"title":"Sunset Yoga on the Open-Air Marimegmeg Cliff Pavilion","category":"Wellness"},{"title":"Guided Jungle Ridge Hike to Nacpan Twin Beach","category":"Adventure"},{"title":"Bacuit Bay Coral Reef Snorkel & Baby Sea Turtle Safari","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":115,"formatted":"$115 – $190"}},
"15803": {"destination":"Medina, Marrakech, Morocco","shelves":["budget-friendly"],"bestTimeToGo":{"recommendedMonths":[3,4,5,9,10,11]},"topActivities":[{"title":"Private Medina Spice Market & Artisanal Leather Souk Discovery","category":"Culture"},{"title":"Rooftop Sunset Moroccan Mint Tea & Traditional Pastilla Tasting","category":"Dining"},{"title":"Atlas Mountain Ourika Valley Berber Village Day Trek","category":"Adventure"},{"title":"Palmerai Camel Caravan Ride & Berber Family Pottery Workshop","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":120,"formatted":"$120 – $185"}},
"15804": {"destination":"Karuizawa, Nagano, Japan","shelves":["kids-family","budget-friendly"],"bestTimeToGo":{"recommendedMonths":[5,6,7,8,9,10]},"topActivities":[{"title":"Tonbo-no-yu Natural Geothermal Spring Bathing Under Forest Pines","category":"Wellness"},{"title":"Karuizawa Wild Bird Sanctuary Dawn Guided Forest Walk","category":"Nature"},{"title":"Tamariba 24-Hour Courtyard Firepit Stargazing & Nagano Craft Cider","category":"Dining"},{"title":"Giant Flying Squirrel Night Safari & Bonfire S’mores Roasting","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":130,"formatted":"$130 – $210"}},
"15805": {"destination":"Ubud, Bali, Indonesia","shelves":["budget-friendly"],"bestTimeToGo":{"recommendedMonths":[4,5,6,7,8,9,10]},"topActivities":[{"title":"Natural River Canyon Swimming & Rope Swing Plunge","category":"Water"},{"title":"Regenerative Permaculture Farm Tour & Balinese Herbal Medicine Workshop","category":"Wellness"},{"title":"Minang House Bamboo Dining Overlooking the Ayung River Rapids","category":"Dining"},{"title":"Ayung River Natural Rock Slide & Balinese Kite Flying Workshop","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":145,"formatted":"$145 – $260"}},
"15806": {"destination":"Ella, Badulla District, Sri Lanka","shelves":["budget-friendly"],"bestTimeToGo":{"recommendedMonths":[12,1,2,3,4,5]},"topActivities":[{"title":"Sunrise Hike to Little Adam’s Peak & Nine Arch Railway Bridge","category":"Adventure"},{"title":"Ceylon Tea Plucking & Historic Factory Cupping Masterclass","category":"Culture"},{"title":"Balcony Infinity Pool Soak Facing the 1,000-Meter Ella Gap","category":"Wellness"},{"title":"Demodara Nine Arch Bridge Steam Train Spotting & Tea Picking","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":155,"formatted":"$155 – $245"}},
"15807": {"destination":"Valle de Guadalupe / Ensenada, Baja California, Mexico","shelves":["budget-friendly"],"bestTimeToGo":{"recommendedMonths":[4,5,6,7,8,9,10,11]},"topActivities":[{"title":"Bar Bura Clifftop Sunset Wine Tasting Overlooking the Pacific Ocean","category":"Dining"},{"title":"Valle de Guadalupe Boutique Organic Vineyard & Olive Oil Tour","category":"Culture"},{"title":"Desert Coastal Ridge Horseback Ride to Salsipuedes Bay","category":"Adventure"},{"title":"Pacific Clifftop Coastal Zip-Line & Farm Animal Petting Tour","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":175,"formatted":"$175 – $260"}},
"15808": {"destination":"Juluchuca, Zihuatanejo Coast, Mexico","shelves":["kids-family","budget-friendly"],"bestTimeToGo":{"recommendedMonths":[11,12,1,2,3,4,5]},"topActivities":[{"title":"Dawn Leatherback & Olive Ridley Baby Sea Turtle Beach Release","category":"Nature"},{"title":"Oceanfront Open-Air Pavilion Daily Vinyasa Yoga & Sound Meditation","category":"Wellness"},{"title":"Estuary Kayak Safari Through Coastal Mangrove Lagoons","category":"Water"},{"title":"La Tortuga Viva Baby Turtle Hatchling Dawn Release & Farm Walk","category":"Kids","kidsFriendly":true}],"pricePerNight":{"amount":215,"formatted":"$215 – $320"}}
}"##).expect("travel guide data")
});

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_links_and_filters() {
        let pin = json!({"id":123,"shelf":"gasoline","title":"A < B","score":4.5,"basis":"<img onerror=boom>Useful"});
        let html = render(&[pin], &Params::new(), false);
        assert!(
            html.contains("Best gasoline cars")
                && html.contains("/pin/123/")
                && html.contains("Useful")
        );
        assert!(!html.contains("onerror="));
        let mut pin = json!({"id":15302,"title":"Kyoto"});
        enrich(&mut pin);
        assert!(prime(&pin, "spring") && !prime(&pin, "winter"));
        assert!(member(&pin, "top-resorts") && activity(&pin, "Culture"));
        let html = render(&[pin], &Params::new(), true);
        assert!(
            html.contains("Kyoto")
                && html.contains("Top activities")
                && !html.contains("<summary>Top activities")
                && !html.contains("Browse all pins ↗")
                && html.contains("Best time to go")
        );
        assert!(
            tab_url(
                &Params::from([("activity".into(), "A&\"B".into())]),
                "season",
                "summer",
                "season"
            )
            .contains("A%26%22B")
        );
    }
}
