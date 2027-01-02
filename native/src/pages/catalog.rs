// The two editorial guides have their own shelves and charts. Both resolve
// through live pins for the current viewer; the bundled music metadata never
// grants access to a pin.
use super::*;
use crate::db_error;
use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

const PUBLIC: &str = r#"NOT EXISTS(SELECT FROM "UserBlock" WHERE ("blockerId","blockedId") IN (($1,p."userId"),(p."userId",$1)))
 AND NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=p."companyId")"#;

const PRODUCTS: &str = include_str!("catalog/products.sql");
// The original share URLs use the tag key, independent of the visible label.
const SHELVES: [(&str, &str); 11] = [
    ("electronics", "Electronics"),
    ("audio", "Audio"),
    ("fashion", "Fashion"),
    ("watches", "Watches"),
    ("gaming", "Video Games"),
    ("tabletop", "Board & Card Games"),
    ("collectibles", "Collectibles"),
    ("ice-cream", "Ice Cream"),
    ("snack", "Snacks"),
    ("alcoholic-drinks", "Alcoholic Drinks"),
    ("comics", "Comics"),
];

struct Slide {
    src: String,
    fallback: Option<String>,
    video: Option<String>,
    author: String,
}
fn youtube_id(raw: &str) -> Option<&str> {
    (raw.len() == 11
        && raw
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then_some(raw)
}
fn clip(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    match url.host_str()? {
        "youtu.be" => youtube_id(url.path().trim_start_matches('/')).map(str::to_owned),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "www.youtube-nocookie.com" => {
            if let Some(id) = url
                .path()
                .strip_prefix("/embed/")
                .or_else(|| url.path().strip_prefix("/shorts/"))
            {
                youtube_id(id).map(str::to_owned)
            } else {
                url.query_pairs()
                    .find(|(k, _)| k == "v")
                    .and_then(|(_, v)| youtube_id(&v).map(str::to_owned))
            }
        }
        _ => None,
    }
}
fn slides(data: &Value) -> Vec<Slide> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for row in items(data, "media").iter().chain(std::iter::once(data)) {
        if row["weight"].as_f64().is_some_and(|n| n < 1.) {
            continue;
        }
        let original = field(row, "originalUrl");
        let video = clip(original);
        let photo = ["originalUrl", "artworkUrl"]
            .into_iter()
            .map(|k| field(row, k))
            .find(|url| {
                video.is_none()
                    && (row["type"].is_null()
                        || row["type"] == "1"
                        || row["type"] == 1
                        || row["type"] == "image")
                    && url.starts_with("https://")
                    && safe_url(url)
            });
        let Some(src) = image_url(row)
            .or_else(|| photo.map(str::to_owned))
            .or_else(|| {
                video
                    .as_ref()
                    .map(|id| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
            })
        else {
            continue;
        };
        if !seen.insert(src.clone())
            || (!original.is_empty() && original != src && !seen.insert(original.to_owned()))
        {
            continue;
        }
        let fallback = photo.filter(|url| *url != src).map(str::to_owned);
        out.push(Slide {
            src,
            fallback,
            video,
            author: field(row, "authorName").to_owned(),
        });
        if out.len() == 10 {
            return out;
        }
    }
    if let Some(id) = youtube_id(field(data, "youtubeId")) {
        let src = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
        if seen.insert(src.clone()) {
            out.push(Slide {
                src,
                fallback: None,
                video: Some(id.to_owned()),
                author: String::new(),
            });
        }
    }
    out
}
pub(super) fn has_picture(data: &Value) -> bool {
    !slides(data).is_empty()
}

fn music_actions(song: &Value) -> String {
    let title = esc(field(song, "title"));
    let preview = field(song, "audioUrl");
    let mut tools = String::new();
    if preview.starts_with("https://") && safe_url(preview) {
        let _ = write!(
            tools,
            r#"<button type="button" hidden data-preview aria-label="Play {title} preview">▶ Preview</button><audio aria-label="Play {title} preview" controls preload="none" src="{}"></audio>"#,
            esc(preview)
        );
    }
    if let Some(id) = youtube_id(field(song, "youtubeId")) {
        let _ = write!(
            tools,
            r#"<a class="song-full" data-clip="{id}" href="https://www.youtube.com/watch?v={id}" target="_blank" rel="noopener noreferrer" aria-label="Play {title} full song">▶ Full song</a>"#
        );
    }
    if !tools.is_empty() {
        tools = format!(
            r#"<div class="song-actions" data-song="{title}" data-artist="{}">{tools}</div>"#,
            esc(field(song, "artist"))
        )
    }
    tools
}

// The scroll track contains real links even without script. Never query
// arbitrary additional pin IDs to populate the gallery.
pub(super) fn gallery(
    item: &Value,
    url: &str,
    label: &str,
    badge: &str,
    copy: Option<&str>,
) -> String {
    let slides = slides(item);
    let feature = copy.is_some();
    let class = if feature {
        "catalog-feature"
    } else {
        "catalog-cover"
    };
    let hero = if feature { " data-hero" } else { "" };
    let count = slides.len();
    let mut html = format!(
        r#"<figure class="catalog-gallery"{hero} aria-label="{label}"><div class="catalog-track" dir="ltr">"#
    );
    for (i, slide) in slides.iter().enumerate() {
        let load = if feature && i == 0 {
            r#"fetchpriority="high""#
        } else {
            r#"loading="lazy""#
        };
        let fallback = slide
            .fallback
            .as_ref()
            .map(|src| format!(r#" data-original="{}""#, esc(src)))
            .unwrap_or_default();
        let pos = i + 1;
        let (path, control, verb) = if let Some(id) = &slide.video {
            (
                format!("https://www.youtube.com/watch?v={id}"),
                format!(r#" data-clip="{id}" target="_blank" rel="noopener noreferrer""#),
                "Play",
            )
        } else {
            (url.to_owned(), String::new(), "View")
        };
        let _ = write!(
            html,
            r#"<a class="{class}" href="{path}"{control} aria-label="{verb} {label} ({pos} of {count})" draggable="false"><img src="{}"{fallback} {load} alt="{label}" referrerpolicy="no-referrer" draggable="false">"#,
            esc(&slide.src)
        );
        if !slide.author.is_empty() {
            let _ = write!(
                html,
                r#"<span class="catalog-credit">{}</span>"#,
                esc(&slide.author)
            );
        }
        html.push_str("</a>");
    }
    if count == 0 {
        let _ = write!(
            html,
            r#"<a class="{class}" href="{url}" aria-label="View {label}"><span class="catalog-mark" aria-hidden="true">✳</span></a>"#
        );
    }
    html.push_str("</div>");
    if !badge.is_empty() {
        let _ = write!(html, "<b>{badge}</b>");
    }
    if let Some(copy) = copy {
        let _ = write!(
            html,
            r#"<figcaption><a href="{url}">{copy}</a></figcaption>"#
        );
        html.push_str(&music_actions(item));
    }
    if count > 1 {
        html.push_str(r#"<div class="catalog-controls" dir="ltr" hidden><button type="button" data-step="-1" aria-label="Previous photo">‹</button><div>"#);
        for i in 1..=count {
            let active = if i == 1 {
                r#" aria-current="true""#
            } else {
                ""
            };
            let _ = write!(
                html,
                r#"<button type="button" data-photo="{i}" aria-label="Show photo {i} of {count}"{active}></button>"#
            );
        }
        html.push_str(
            r#"</div><button type="button" data-step="1" aria-label="Next photo">›</button></div>"#,
        );
    }
    html.push_str("</figure>");
    html
}
fn hero(music: bool, description: &str, feature: Option<(&Value, String)>) -> String {
    let (path, wordmark, note, eyebrow, heading) = if music {
        (
            "/music",
            "The music guide",
            "♫ Official Global Year-End Charts",
            "ANNUAL MUSIC CHARTS · RANKED WEST TO EAST",
            "The songs that <em>defined the world.</em>",
        )
    } else {
        (
            "/products",
            "The product guide",
            "",
            "GOOD GEAR. GREAT TIMING.",
            "The products worth <em>the wait.</em>",
        )
    };
    let mut html = format!(
        r#"<div class="catalog" data-landing><div class="catalog-inner"><nav class="catalog-wordmark"><a href="{path}"><span aria-hidden="true">✳</span>{wordmark}</a><small>{note}</small></nav><header class="catalog-hero"><div><strong>{eyebrow}</strong><h1>{heading}</h1><p>{description}</p></div>"#
    );
    if let Some((entry, url)) = feature {
        let (badge, caption, name, action) = if music {
            (
                if entry["rank"] == 1 {
                    "GLOBAL #1 SELECTION"
                } else {
                    "CHART SELECTION"
                },
                chart_caption(entry),
                field(entry, "title"),
                field(entry, "artist"),
            )
        } else {
            (
                "CHRONOPIN SELECTION",
                esc(field(entry, "company")),
                field(entry, "name"),
                "See the product",
            )
        };
        let caption = if !music && entry["kidsFriendly"] == true {
            if caption.is_empty() {
                "Kids friendly".into()
            } else {
                format!("{caption} · Kids friendly")
            }
        } else {
            caption
        };
        let title = esc(name);
        let copy = format!(
            r#"<small>{caption}</small><h2 dir="auto">{title}</h2><span>{} <i aria-hidden="true">↗</i></span>"#,
            esc(action)
        );
        html.push_str(&gallery(entry, &url, &title, badge, Some(&copy)));
    } else {
        html.push_str(r#"<div class="catalog-feature"><span class="catalog-mark" aria-hidden="true">✳</span></div>"#);
    }
    html.push_str("</header>");
    html
}

pub(super) async fn products(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let year = q.get("year").and_then(|s| s.parse::<i32>().ok());
    let db = app.db().await?;
    let data: Value = db
        .query_one(
            &PRODUCTS.replace("{public}", PUBLIC),
            &[&viewer, &year, &locale::current().unwrap_or("en")],
        )
        .await
        .map_err(db_error)?
        .get(0);
    let year = data["year"]
        .as_i64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| Utc::now().format("%Y").to_string());
    let mut body = product_page(&data, &year, q.get("shelf").map(String::as_str));
    seo::listing(
        &mut body,
        "Product",
        items(&data, "cards")
            .iter()
            .map(|v| (field(v, "name"), href(v))),
    );
    Ok(doc(&format!("Products of {year}"), "", &body))
}

fn product_page(data: &Value, year: &str, requested: Option<&str>) -> String {
    let cards = items(data, "cards");
    let featured = cards.iter().find(|p| has_picture(p)).or(cards.first());
    let mut html = hero(
        false,
        &format!(
            "Products released or coming in {year} on Chronopin, by shelf, each with a short note on why it is worth a look."
        ),
        featured.map(|p| (p, href(p))),
    );
    html.push_str(r#"<nav class="catalog-years product-years" aria-label="Year">"#);
    for (i, n) in items(data, "years")
        .iter()
        .filter_map(Value::as_i64)
        .enumerate()
    {
        let current = if n.to_string() == year {
            r#" aria-current="location""#
        } else {
            ""
        };
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("?year={n}")
        };
        let _ = write!(html, r#"<a href="/products{suffix}"{current}>{n}</a>"#);
    }
    html.push_str("</nav>");
    if cards.is_empty() {
        html.push_str(r#"<p>There are no products on the shelves yet. <a href="/search?q=tag%3AElectronics">Browse electronics</a></p></div></div>"#);
        return html;
    }
    html.push_str(r#"<section id="products" class="product-browser" aria-label="Browse products"><div class="shelf-heading"><div><small>THE SHELVES</small><h2>Something good on every shelf.</h2></div></div><nav class="catalog-shelves" aria-label="Product shelf">"#);
    let mut groups: [_; SHELVES.len()] = std::array::from_fn(|_| Vec::new());
    for card in cards {
        if let Some(index) = card["shelf"].as_u64().and_then(|s| s.checked_sub(1))
            && let Some(group) = groups.get_mut(index as usize)
        {
            group.push(card);
        }
    }
    let selected = SHELVES
        .iter()
        .enumerate()
        .find(|(i, (key, _))| Some(*key) == requested && !groups[*i].is_empty())
        .map(|(i, _)| i)
        .or_else(|| groups.iter().position(|shelf| !shelf.is_empty()));
    let year_query = if items(data, "years").first().and_then(Value::as_i64) == year.parse().ok() {
        String::new()
    } else {
        format!("year={}&amp;", component(year))
    };
    let mut body = String::new();
    for (index, ((key, name), shelf)) in SHELVES.into_iter().zip(groups).enumerate() {
        if shelf.is_empty() {
            continue;
        }
        let label = esc(name);
        let (current, hidden) = if selected == Some(index) {
            (r#" aria-current="location""#, "")
        } else {
            ("", " hidden")
        };
        let _ = write!(
            html,
            r#"<a href="/products?{year_query}shelf={key}" data-shelf-link="{key}"{current}>{label} <small>{:02}</small></a>"#,
            shelf.len()
        );
        let _ = write!(
            body,
            r#"<section id="{key}" data-shelf="{key}" aria-labelledby="{key}-title"{hidden}><h2 id="{key}-title">{label} <small>{:02}</small></h2><p>Why each one is worth a look.</p><div class="catalog-grid">"#,
            shelf.len()
        );
        for item in shelf {
            let url = href(item);
            let _ = write!(
                body,
                r#"<article><button class="explore-like" type="button" data-toggle="/api/pins/{}/like" aria-label="Like" aria-pressed="{}">♥</button>{}<div><small>{}"#,
                id(item),
                item["liked"] == true,
                gallery(item, &url, &esc(field(item, "name")), &label, None),
                esc(field(item, "company"))
            );
            if item["kidsFriendly"] == true {
                body.push_str(r#"<span class="kids-badge">Kids friendly</span>"#);
            }
            if let (Some(score), Some(max)) =
                (item["ratingScore"].as_f64(), item["ratingMax"].as_f64())
            {
                let source = field(item, "ratingUrl");
                let rating = format!("★ {score}/{max} {}", esc(field(item, "ratingSource")));
                if source.starts_with("https://") && safe_url(source) {
                    let _ = write!(
                        body,
                        r#" <a href="{}" target="_blank" rel="noopener noreferrer nofollow">{rating}</a>"#,
                        esc(source)
                    );
                } else {
                    let _ = write!(body, " <span>{rating}</span>");
                }
            }
            let _ = write!(
                body,
                r#"</small><h3><a href="{url}" dir="auto">{}</a></h3>"#,
                esc(field(item, "name")),
            );
            if key == "alcoholic-drinks"
                && let Ok(date) = field(item, "releaseDate").parse::<chrono::NaiveDate>()
            {
                let status = if item["upcoming"] == true {
                    "Coming"
                } else {
                    "Released"
                };
                let _ = write!(
                    body,
                    r#"<small>{status} <time datetime="{date}">{}</time></small>"#,
                    date.format("%b %-d, %Y")
                );
            }
            let _ = write!(
                body,
                r#"<p dir="auto">{}</p></div></article>"#,
                esc(field(item, "blurb"))
            );
        }
        body.push_str("</div></section>");
    }
    html.push_str("</nav>");
    html.push_str(&body);
    html.push_str("</section></div></div>");
    html
}

const MUSIC: &str = r#"
SELECT p.id, CASE WHEN p."utcDeletedDateTime" IS NULL THEN p.title END,
   CASE WHEN p."utcDeletedDateTime" IS NULL THEN array(SELECT t.name::text FROM "PinTag" t WHERE t."pinId"=p.id) END AS tags
FROM "Pin" p WHERE {public}
 AND EXISTS(SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND t.name IN ('Music Ranking','Music Chart'))
ORDER BY p.id DESC"#;

static SONGS: LazyLock<serde_json::Result<Vec<Value>>> = LazyLock::new(read_songs);

// Article links and the chart must address the same ranking even after
// viewer-specific blocks change how many songs precede it.
pub(super) fn story_song(pin: &Value) -> Option<&'static Value> {
    let songs = SONGS.as_ref().ok()?;
    if let Some(song) = songs.iter().find(|s| s["pinId"].as_i64() == Some(id(pin))) {
        return Some(song);
    }
    for key in ["productName", "originalTitle", "title"] {
        let text = field(pin, key).trim();
        if text.is_empty() {
            continue;
        }
        if let Some(song) = songs
            .iter()
            .find(|song| field(song, "title").trim().eq_ignore_ascii_case(text))
        {
            return Some(song);
        }
    }
    songs
        .iter()
        .find(|song| ranking_title(song) == field(pin, "title"))
}

pub(super) fn ranking_url(song: &Value) -> String {
    let track = component(field(song, "id"));
    format!(
        "/music?year={}&continent={}&track={track}#track-{track}",
        song["year"].as_u64().unwrap_or_default(),
        component(continent(song))
    )
}

fn ranking_title(song: &Value) -> String {
    format!(
        "{} — \"{}\" ({} #{} {})",
        field(song, "artist"),
        field(song, "title"),
        field(song, "chartName"),
        song["rank"],
        song["year"]
    )
}
const CONTINENTS: [&str; 6] = [
    "North America",
    "Latin America",
    "Europe",
    "Africa",
    "Asia",
    "Oceania",
];
fn continent(song: &Value) -> &str {
    song["originContinent"]
        .as_str()
        .unwrap_or_else(|| field(song, "continent"))
}
fn country(song: &Value) -> &str {
    song["originCountry"]
        .as_str()
        .unwrap_or_else(|| field(song, "country"))
}
fn chart_caption(song: &Value) -> String {
    format!(
        "{} {} · {} · #{} ({})",
        esc(field(song, "countryFlag")),
        esc(field(song, "country")),
        esc(field(song, "chartName")),
        song["rank"].as_u64().unwrap_or_default(),
        song["year"].as_u64().unwrap_or_default()
    )
}

// Read the same bundled rankings as /api/music/playlist once. Keep only
// fields needed here, without the complete album and statistics per song.
fn read_songs() -> std::result::Result<Vec<Value>, serde_json::Error> {
    let mut data: Value = serde_json::from_reader(flate2::read::GzDecoder::new(
        &include_bytes!("../extra/music.json.gz")[..],
    ))?;
    let mut songs = data["rankings"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    for song in &mut songs {
        if let Some(obj) = song.as_object_mut() {
            if let Some(album) = obj.get_mut("album").and_then(Value::as_object_mut) {
                album.retain(|key, _| matches!(key.as_str(), "title" | "kind"));
            }
            obj.remove("songStats");
        }
    }
    let longitude = |song: &Value| {
        let code = song["originCountryCode"]
            .as_str()
            .unwrap_or_else(|| field(song, "countryCode"));
        data["longitudes"][code].as_f64().unwrap_or_default()
    };
    songs.sort_by(|a, b| {
        let region = |p: &Value| CONTINENTS.iter().position(|r| *r == continent(p));
        region(a)
            .cmp(&region(b))
            .then_with(|| longitude(a).total_cmp(&longitude(b)))
            .then_with(|| country(a).cmp(country(b)))
            .then_with(|| b["year"].as_i64().cmp(&a["year"].as_i64()))
            .then_with(|| a["rank"].as_i64().cmp(&b["rank"].as_i64()))
    });
    Ok(songs)
}

#[derive(Default)]
struct LivePins {
    retired: HashSet<i32>,
    paths: HashMap<i32, String>,
    titles: HashMap<String, i32>,
    charts: HashMap<String, i32>,
}
impl LivePins {
    fn resolve(&self, song: &Value) -> Option<&String> {
        let pin = if let Some(id) = song["pinId"].as_i64() {
            // Retired single-song entries now open their consolidated
            // country chart. A blocked entry is absent from both sets.
            let id = i32::try_from(id).ok()?;
            if self.retired.contains(&id) {
                *self.charts.get(field(song, "country"))?
            } else {
                id
            }
        } else {
            let key = ranking_title(song);
            *self
                .titles
                .get(&key)
                .or_else(|| self.charts.get(field(song, "country")))?
        };
        self.paths.get(&pin)
    }
}

pub(super) async fn music(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let songs = tokio::task::spawn_blocking(|| SONGS.as_ref().map_err(db_error))
        .await
        .map_err(db_error)??;
    let rows = app
        .db()
        .await?
        .query(&MUSIC.replace("{public}", PUBLIC), &[&viewer])
        .await
        .map_err(db_error)?;
    let mut pins = LivePins::default();
    for row in rows {
        let id: i32 = row.get(0);
        let Some(title) = row.get::<_, Option<String>>(1) else {
            pins.retired.insert(id);
            continue;
        };
        let tags: Vec<String> = row.get(2);
        pins.paths.insert(id, pin_path(id, &title));
        if tags.iter().any(|t| t == "Music Chart") {
            for tag in tags {
                pins.charts.entry(tag).or_insert(id);
            }
        } else {
            pins.titles.insert(title, id);
        }
    }
    Ok(doc(
        "Top music rankings per year",
        "",
        &music_page(songs, &pins, &q),
    ))
}

fn music_page(songs: &[Value], pins: &LivePins, q: &Params) -> String {
    let available = songs
        .iter()
        .filter_map(|song| Some((song, pins.resolve(song)?)))
        .collect::<Vec<_>>();
    let years = available
        .iter()
        .filter_map(|(s, _)| s["year"].as_u64())
        .collect::<BTreeSet<_>>();
    let continents = available
        .iter()
        .map(|(s, _)| continent(s))
        .collect::<BTreeSet<_>>();
    let charts = available
        .iter()
        .map(|(s, _)| field(s, "country"))
        .collect::<BTreeSet<_>>();
    let feature = available
        .iter()
        .max_by_key(|(s, _)| (s["rank"] == 1, s["year"].as_u64()))
        .map(|(song, url)| (*song, (*url).clone()));
    let mut html = hero(
        true,
        "Top music rankings per year on Chronopin, grouped by continent and country across official national music charts including Billboard, Oricon, Circle Chart, and the Official Charts UK, each backed by a native timeline pin.",
        feature,
    );
    html.push_str(r#"<div class="catalog-digest">"#);
    for (amount, label) in [
        (available.len().to_string(), "Rankings tracked"),
        (continents.len().to_string(), "Continents"),
        (charts.len().to_string(), "National charts"),
        (
            if available.is_empty() { "–" } else { "100%" }.into(),
            "Backed by pins",
        ),
    ] {
        let _ = write!(html, "<div><strong>{amount}</strong>{label}</div>");
    }
    html.push_str(
        r#"</div><form id="music-filters" action="/music" class="catalog-music-filters">"#,
    );
    let term = q.get("q").map(|s| s.trim()).unwrap_or_default();
    let selected = |key: &str| {
        q.get(key)
            .map(String::as_str)
            .filter(|s| !s.is_empty() && *s != "all")
    };
    let year = selected("year")
        .and_then(|x| x.parse::<u64>().ok())
        .filter(|y| years.contains(y));
    let region = selected("continent").filter(|s| continents.contains(s));
    let countries = available
        .iter()
        .filter(|(song, _)| region.is_none_or(|v| v == continent(song)))
        .map(|(s, _)| country(s))
        .collect::<BTreeSet<_>>();
    let place = selected("country").filter(|s| countries.contains(s));
    // Use the same validated state for the results, active tabs and links.
    let year_text = year.map(|y| y.to_string());
    let selected = |key: &str| match key {
        "continent" => region,
        "country" => place,
        "year" => year_text.as_deref(),
        "q" => Some(term).filter(|s| !s.is_empty()),
        _ => None,
    };
    let choices = [
        (
            "Year",
            years.iter().rev().map(u64::to_string).collect::<Vec<_>>(),
        ),
        (
            "Continent",
            CONTINENTS
                .iter()
                .filter(|s| continents.contains(**s))
                .map(|s| s.to_string())
                .collect(),
        ),
        ("Country", countries.iter().map(|s| s.to_string()).collect()),
    ];
    for (label, values) in choices {
        let key = label.to_ascii_lowercase();
        let _ = write!(
            html,
            r#"<nav aria-label="{label}"><strong>{label}</strong>"#
        );
        for option in std::iter::once("all".to_string()).chain(values) {
            let active = if selected(&key).unwrap_or("all") == option {
                r#" aria-current="true""#
            } else {
                ""
            };
            let mut url = form_urlencoded::Serializer::new(String::new());
            for k in ["year", "continent", "country", "q"] {
                if key == k {
                    if option != "all" {
                        url.append_pair(k, &option);
                    }
                } else if (k != "country" || key != "continent")
                    && let Some(v) = selected(k)
                {
                    url.append_pair(k, v);
                }
            }
            let _ = write!(
                html,
                r#"<a href="/music?{}#music-filters"{active}>{}</a>"#,
                esc(&url.finish()),
                if option == "all" {
                    "All".to_owned()
                } else {
                    esc(&option)
                }
            );
        }
        html.push_str("</nav>");
        if let Some(v) = selected(&key) {
            let _ = write!(
                html,
                r#"<input type="hidden" name="{key}" value="{}">"#,
                esc(v)
            );
        }
    }
    let _ = write!(
        html,
        r#"<div><input type="search" aria-label="Search rankings" name="q" value="{}" placeholder="Search songs or artists"><button>Search</button><a href="/music#music-filters">Reset</a></div></form>"#,
        esc(term)
    );
    let keyword = term.to_lowercase();
    let matched = available
        .into_iter()
        .filter(|(song, _)| {
            year.is_none_or(|y| song["year"] == y)
                && region.is_none_or(|v| v == continent(song))
                && place.is_none_or(|v| v == country(song))
                && (keyword.is_empty()
                    || ["title", "artist", "chartName", "country"]
                        .iter()
                        .any(|k| field(song, k).to_lowercase().contains(&keyword)))
        })
        .collect::<Vec<_>>();
    if matched.is_empty() {
        html.push_str(
            r#"<p>No matching rankings. <a href="/search?q=tag%3AMusic">Browse music pins</a></p>"#,
        );
    }
    let offset = q
        .get("track")
        .and_then(|track| {
            matched
                .iter()
                .position(|(song, _)| field(song, "id") == track.as_str())
        })
        .map(|index| index / 36 * 36)
        .or_else(|| {
            q.get("offset")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|n| *n < matched.len())
        })
        .unwrap_or_default();
    let mut group = None;
    for (song, path) in matched.iter().skip(offset).take(36) {
        let key = (continent(song), country(song));
        if group != Some(key) {
            if group.is_some() {
                html.push_str("</div></section>");
            }
            group = Some(key);
            let _ = write!(
                html,
                r#"<section><h2>{} <small>{}</small></h2><div class="catalog-grid">"#,
                esc(key.1),
                esc(key.0)
            );
        }
        let title = esc(field(song, "title"));
        let _ = write!(
            html,
            r#"<article id="track-{}">{}<div><small>{}</small><h3><a href="{path}">{title}</a></h3><p>{}</p>"#,
            esc(field(song, "id")),
            gallery(
                song,
                path,
                &title,
                &format!("#{} · {}", song["rank"], song["year"]),
                None
            ),
            chart_caption(song),
            esc(field(song, "artist"))
        );
        html.push_str(&music_actions(song));
        html.push_str("</div></article>");
    }
    if group.is_some() {
        html.push_str("</div></section>");
    }
    html.push_str(r#"<nav class="catalog-years" aria-label="Rankings pages">"#);
    for (allowed, start, label) in [
        (offset > 0, offset.saturating_sub(36), "Previous rankings"),
        (offset + 36 < matched.len(), offset + 36, "More rankings"),
    ] {
        if allowed {
            let mut scope = q.clone();
            scope.remove("track");
            scope.insert("offset".into(), start.to_string());
            let _ = write!(
                html,
                r#"<a href="/music?{}#music-filters">{label}</a>"#,
                esc(&query(&scope))
            );
        }
    }
    html.push_str("</nav></div></div>");
    html
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galleries_use_distinct_visible_media_and_link_to_the_authorized_pin() {
        let data = json!({"media":[
            {"type":1,"thumbName":"/thumb.jpg","originalUrl":"https://img.test/first","authorName":"<someone>"},
            {"type":1,"originalUrl":"https://img.test/first"},
            {"type":1,"originalUrl":"https://img.test/hidden","weight":0},
            {"type":3,"originalUrl":"https://youtu.be/abcdefghijk?q=off"},
            {"type":3,"originalUrl":"https://youtube.com.attacker.invalid/watch?v=abcdefghijk"}
        ]});
        let html = gallery(
            &data,
            "/pin/123/sample",
            "Sample",
            "Selection",
            Some("Read"),
        );
        assert_eq!(html.matches("data-photo=").count(), 2);
        assert_eq!(html.matches("fetchpriority=").count(), 1);
        assert!(html.contains("/pin/123/sample") && html.contains("data-original="));
        assert!(html.contains(r#"data-clip="abcdefghijk""#) && html.contains("Previous photo"));
        assert!(
            !html.contains("attacker.invalid")
                && !html.contains("<someone>")
                && !html.contains("img.test/hidden")
        );
        assert!(!html.contains("<iframe"));
    }

    #[test]
    fn music_filters_discard_stale_countries_when_a_continent_changes() {
        let mut pins = LivePins::default();
        pins.paths.insert(1, "/pin/1/first".into());
        pins.paths.insert(2, "/pin/2/second".into());
        let songs = [
            json!({"id":"first","pinId":1,"year":2025,"rank":1,"title":"First","continent":"Asia","country":"Japan"}),
            json!({"id":"second","pinId":2,"year":2025,"rank":1,"title":"Second","continent":"Europe","country":"France"}),
        ];
        let params = Params::from([
            ("continent".into(), "Asia".into()),
            ("country".into(), "France".into()),
        ]);
        let page = music_page(&songs, &pins, &params);
        assert!(page.contains(r#"id="track-first""#));
        assert!(!page.contains(r#"id="track-second""#));
        assert!(page.contains(">Japan</a>"));
        assert!(!page.contains(">France</a>") && !page.contains("country=France"));
    }

    #[test]
    fn chart_article_links_open_the_page_containing_the_selected_track() {
        let mut pins = LivePins::default();
        let songs = (1..=40)
            .map(|i| {
                pins.paths.insert(i, format!("/pin/{i}/example"));
                json!({"id":format!("track{i}"),"pinId":i,"year":2025,"rank":i,
              "title":format!("Song {i}"),"continent":"Asia","country":"India"})
            })
            .collect::<Vec<_>>();
        let selected = &songs[37];
        assert_eq!(
            ranking_url(selected),
            "/music?year=2025&continent=Asia&track=track38#track-track38"
        );
        let mut q = Params::default();
        q.insert("track".into(), "track38".into());
        let page = music_page(&songs, &pins, &q);
        assert!(page.contains(r#"id="track-track38""#));
        assert!(!page.contains(r#"id="track-track1""#));
        assert!(!page.contains("track=track38"));
    }

    #[test]
    fn music_media_has_a_nonscript_preview_and_a_verified_full_song_link() {
        let song = json!({"title":"My song","audioUrl":"https://example.test/sample.mp3","artworkUrl":"https://example.test/song.jpg","youtubeId":"abcdef-1234"});
        assert_eq!(slides(&song).len(), 2);
        let actions = music_actions(&song);
        assert!(
            actions.contains("controls preload=")
                && actions.contains("data-preview")
                && actions.contains("watch?v=abcdef-1234")
        );
        assert!(
            music_actions(&json!({"audioUrl":"javascript:bad","youtubeId":"bad/video"})).is_empty()
        );
    }

    #[test]
    fn product_year_links_feature_and_shelves_escape_pin_text() {
        let html = product_page(
            &json!({"years":[2026,2025],"cards":[
                {"id":44,"title":"Launch event","name":"Game <alpha>","shelf":5,"blurb":"<script>bad()</script>","originalUrl":"javascript:x"},
                {"id":45,"title":"Sound quality","name":"Headphones","shelf":2,"originalUrl":"https://example.test/sound.jpg"}
            ]}),
            "2025",
            Some("gaming"),
        );
        assert!(html.contains(r#"href="/products?year=2025&amp;shelf=gaming" data-shelf-link="gaming" aria-current="location""#));
        assert!(html.contains(r#"aria-labelledby="audio-title" hidden"#));
        assert!(html.contains(r#"aria-labelledby="gaming-title"><h2"#));
        assert!(html.contains(r#"href="/products?year=2025" aria-current="location""#));
        assert!(html.contains(r#"class="catalog-feature" href="/pin/45/sound-quality""#));
        assert!(
            html.contains("Video Games")
                && html.contains("Audio")
                && html.contains("/pin/44/launch-event")
        );
        assert!(
            !html.contains("<alpha>")
                && !html.contains("<script>")
                && !html.contains("javascript:")
        );
        assert!(product_page(&json!({}), "2026", None).contains("Browse electronics"));
    }

    #[test]
    fn products_fall_back_to_first_populated_shelf_and_keep_direct_links() {
        let data = json!({"years":[2026],"cards":[
            {"id":1,"title":"Card game","name":"Card game","shelf":6,"liked":true,"kidsFriendly":true},
            {"id":2,"title":"New release","name":"Release","shelf":10,"releaseDate":"2026-08-23","ratingScore":8,"ratingMax":10,"ratingUrl":"javascript:alert(1)"}
        ]});
        for key in [None, Some("audio"), Some("unknown")] {
            let html = product_page(&data, "2026", key);
            assert!(html.contains(r#"href="/products?shelf=tabletop" data-shelf-link="tabletop" aria-current="location""#));
            assert!(html.contains(r#"aria-labelledby="alcoholic-drinks-title" hidden"#));
            assert!(html.contains(
                r#"data-toggle="/api/pins/1/like" aria-label="Like" aria-pressed="true""#
            ));
            assert!(html.contains("Kids friendly") && html.contains("Aug 23, 2026"));
            assert!(!html.contains("javascript:"));
        }
    }

    #[test]
    fn retired_song_opens_only_the_live_country_chart() {
        let mut live = LivePins::default();
        live.charts.insert("Japan".into(), 10);
        live.retired.insert(55);
        let song = json!({"country":"Japan","pinId":55});
        assert_eq!(live.resolve(&song), None);
        live.paths.insert(10, "/pin/10/japan".into());
        assert_eq!(
            live.resolve(&song).map(String::as_str),
            Some("/pin/10/japan")
        );
    }

    #[test]
    fn charts_do_not_replace_missing_known_pins_or_leak_them_into_the_hero() {
        let mut live = LivePins::default();
        live.paths.insert(10, "/pin/10/japan".into());
        live.charts.insert("Japan".into(), 10);
        let songs = [
            json!({"title":"Hidden recording","country":"Japan","pinId":55,"year":2026,"rank":1}),
            json!({"title":"Festival song","country":"Japan","continent":"Asia","artist":"<Star>","year":2025,"rank":1,"audioUrl":"https://example.test/sample.mp3"}),
            json!({"title":"Earlier song","country":"Japan","continent":"Asia","artist":"Others","year":2024,"rank":2}),
        ];
        let html = music_page(
            &songs,
            &live,
            &Params::from([("year".into(), "2025".into())]),
        );
        assert!(
            !html.contains("Hidden recording")
                && !html.contains("Earlier song")
                && !html.contains("<Star>")
        );
        assert!(
            html.contains("Festival song")
                && html.contains("/pin/10/japan")
                && html.contains("sample.mp3")
        );
        assert!(
            music_page(&songs, &LivePins::default(), &Params::new()).contains("Browse music pins")
        );
    }
}
