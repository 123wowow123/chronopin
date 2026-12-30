// Timeline and search share the same card markup, including subsequent pages.
use super::*;

fn label(key: &str) -> String {
    esc(locale::label(locale::current().unwrap_or("en"), key))
}

fn icon(path: &str) -> String {
    format!(
        r#"<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#
    )
}

fn search_url(key: &str, value: &str) -> String {
    let cleaned = value.replace(['"', '“', '”'], "");
    let term = if cleaned.contains(char::is_whitespace) {
        format!(r#"{key}:"{cleaned}""#)
    } else {
        format!("{key}:{cleaned}")
    };
    format!("/search?q={}", component(&term))
}

fn tagged(p: &Value, tag: &str) -> bool {
    items(p, "tags")
        .iter()
        .any(|v| field(v, "name").eq_ignore_ascii_case(tag))
}

fn timestamp(p: &Value, key: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(field(p, key))
        .ok()
        .map(|at| at.to_utc())
}

fn map_position(p: &Value) -> Option<(f64, f64)> {
    let (lat, lon) = (p["latitude"].as_f64()?, p["longitude"].as_f64()?);
    ((1..=i64::from(i32::MAX)).contains(&id(p)) && lat.abs() <= 90. && lon.abs() <= 180.)
        .then_some((lat, lon))
}

pub(super) fn dots() -> String {
    icon(
        r#"<g fill="currentColor" stroke="none"><circle cx="12" cy="5" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="12" cy="19" r="2"/></g>"#,
    )
}

// Only public identifiers belong on the trigger. The current viewer's block
// and hidden-pin lists are read on demand, never embedded in shared cards.
fn menu(p: &Value, link: &str, on_page: bool) -> String {
    let name = label(if on_page {
        "Pin actions"
    } else {
        "More actions"
    });
    let author = &p["user"];
    format!(
        r#"<button type="button" class="card-menu" aria-label="{name}" title="{name}" aria-haspopup="menu" aria-expanded="false" data-menu-pin="{}" data-menu-url="{}" data-author-id="{}" data-author-name="{}" data-company-id="{}" data-company-name="{}">{}</button>"#,
        id(p),
        esc(link),
        id(author),
        esc(field(author, "userName")),
        p["companyId"].as_i64().unwrap_or_default(),
        esc(field(p, "company")),
        dots()
    )
}

fn heading(out: &mut String, p: &Value, tz: Tz, link: &str, now: DateTime<Utc>) {
    out.push_str(r#"<div class="card-meta"><div class="card-posted">"#);
    if let Some(category) = p["categories"][0].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(
            out,
            r#"<a href="{}">{}</a>"#,
            search_url("tag", category),
            esc(category)
        );
    }
    let posted = timestamp(p, "utcCreatedDateTime").map(|t| t.with_timezone(&tz));
    if let Some(at) = posted {
        let _ = write!(
            out,
            r#"<a href="/search?q=posted%3A{}"><time datetime="{}" title="Posted {}">{}</time></a>"#,
            at.date_naive(),
            esc(field(p, "utcCreatedDateTime")),
            at.format("%m/%d/%Y at %-I:%M %P"),
            at.format("%m/%d/%Y")
        );
    }
    if let Some((lat, lon)) = map_position(p) {
        let n = id(p);
        let _ = write!(
            out,
            r#"<a class="card-location" href="/map?pin={n}" data-place-pin="{n}" data-lat="{lat}" data-lon="{lon}" referrerpolicy="no-referrer" hidden></a>"#
        );
    }
    out.push_str(r#"</div><div class="card-badges">"#);
    if let Some(n) = p["marketImpact"].as_u64().filter(|n| *n >= 3) {
        let tone = if n >= 7 {
            "danger"
        } else if n >= 5 {
            "warning"
        } else {
            "muted"
        };
        let _ = write!(
            out,
            r#"<a class="card-badge impact" data-tone="{tone}" href="/search?q=impact%3A%3E%3D{n}" title="Market impact {n}/10&#10;{}&#10;{}">{}{n}</a>"#,
            esc(field(p, "marketImpactReason")),
            esc(field(p, "marketImpactAssets")),
            icon(r#"<path d="m3 17 6-6 4 4 8-8M15 7h6v6"/>"#)
        );
    }
    if p["curated"] == true {
        out.push_str(r#"<a class="card-status" data-tone="curated" href="/search?q=tag%3ACurated">Curated</a>"#);
    }
    if tagged(p, "Seasonal") {
        out.push_str(r#"<a class="card-status" data-tone="seasonal" href="/search?q=tag%3ASeasonal">Seasonal</a>"#);
    }
    if tagged(p, "Predicted")
        || (p["dateConfidence"] == "estimated" && tagged(p, "Prediction Market"))
    {
        out.push_str(r#"<a class="card-status" data-tone="predicted" href="/search?q=tag%3APredicted">Predicted</a>"#);
    }
    if posted.is_some_and(|at| at.date_naive() == now.with_timezone(&tz).date_naive()) {
        out.push_str(
            r#"<a class="card-status" data-tone="new" href="/search?q=posted%3Atoday">New</a>"#,
        );
    } else if timestamp(p, "utcLastUpdateDateTime")
        .is_some_and(|at| (now - at) < chrono::Duration::days(1))
    {
        out.push_str(r#"<a class="card-status" data-tone="success" href="/search?q=updated%3A%3E%3Dyesterday">Updated</a>"#);
    }
    if p["parentId"].is_number() || p["rootThread"] == true {
        let _ = write!(
            out,
            r#"<a class="card-thread" href="{link}" aria-label="View thread">{}</a>"#,
            icon(
                r#"<circle cx="6" cy="6" r="2"/><circle cx="18" cy="18" r="2"/><path d="M6 8v4a4 4 0 0 0 4 4h6"/>"#
            )
        );
    }
    out.push_str(&menu(p, link, false));
    let _ = write!(
        out,
        r#"</div></div><h2 dir="auto"><a href="{link}">{}</a></h2>"#,
        esc(field(p, "title"))
    );
}

fn place(out: &mut String, p: &Value) {
    let company = field(p, "company");
    let address = field(p, "address");
    if !address.is_empty() {
        let url = if map_position(p).is_some() {
            format!("/map?pin={}", id(p))
        } else {
            search_url("place", address)
        };
        let _ = write!(
            out,
            r#"<a class="card-address" href="{url}" title="{0}">{0}</a>"#,
            esc(address)
        );
    }
    if !company.is_empty() {
        let _ = write!(
            out,
            r#"<span class="card-company"><a href="{}">"#,
            search_url("company", company)
        );
        let logo = field(p, "companyLogoUrl");
        if safe_url(logo) {
            let _ = write!(
                out,
                r#"<img loading="lazy" width="14" height="14" src="{}" alt="" referrerpolicy="no-referrer">"#,
                esc(logo)
            );
        }
        let _ = write!(out, "<span>{}</span></a>", esc(company));
    }
    for stock in items(p, "stocks").iter().take(3) {
        if let Some(symbol) = crate::extra::stocks::normalize(field(stock, "symbol")) {
            let _ = write!(
                out,
                r#"<span data-quote="{symbol}" data-quote-pin="{}"></span>"#,
                id(p)
            );
        }
    }
    if !company.is_empty() {
        out.push_str("</span>");
    }
}

// Use the prepared widths already stored alongside production thumbnails.
// The original thumbnail remains a fallback for newly uploaded media.
fn prepared(src: &str, detail: bool) -> String {
    let Some(name) = src
        .strip_prefix("https://img.chronopin.com/thumb/")
        .or_else(|| src.strip_prefix("https://chronopin.blob.core.windows.net/thumb/"))
    else {
        return String::new();
    };
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if name.contains(['/', '?', '#', ',', ' '])
        || !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "avif" | "webp")
    {
        return String::new();
    }
    let base = &src[..src.len() - name.len()];
    let suffix = if ext == "webp" { "" } else { ".webp" };
    let urls = [240, 640, 1280]
        .map(|w| format!("{base}r/v1/{w}/{name}{suffix} {w}w"))
        .join(", ");
    let sizes = if detail {
        "(max-width: 1024px) 100vw, 50vw"
    } else {
        "(max-width: 640px) 100vw, 448px"
    };
    format!(r#" srcset="{}" sizes="{sizes}""#, esc(&urls))
}

// The public watch link works with scripts disabled. Player URLs are built
// on demand from the same validated provider and ID, never from stored HTML.
struct Video {
    provider: &'static str,
    id: String,
    watch: String,
    start: Option<u32>,
}

fn watch_url(raw: &str) -> Option<Video> {
    let url = if raw.starts_with("//") {
        Url::parse(&format!("https:{raw}"))
    } else {
        Url::parse(raw)
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let host = url.domain()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
    let query = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let (provider, base, id) = match host {
        "youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "youtube-nocookie.com"
        | "youtu.be" => {
            let id = match path.as_slice() {
                [short] if host == "youtu.be" => short.to_string(),
                ["watch"] => query("v")?,
                ["embed" | "shorts" | "v" | "live", id] => id.to_string(),
                _ => return None,
            };
            if id.len() != 11 {
                return None;
            }
            ("YouTube", "https://www.youtube.com/watch?v=", id)
        }
        "vimeo.com" | "player.vimeo.com" => {
            let id = match path.as_slice() {
                [id] | ["video", id] | ["channels", _, id] | ["groups", _, "videos", id] => *id,
                _ => return None,
            };
            if id.len() < 5 || !id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            ("Vimeo", "https://vimeo.com/", id.to_owned())
        }
        "dailymotion.com" | "dai.ly" => {
            let name = match path.as_slice() {
                [short] if host == "dai.ly" => *short,
                ["video", name] | ["embed", "video", name] => *name,
                _ => return None,
            };
            let id = name.split('_').next()?;
            if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            (
                "Dailymotion",
                "https://www.dailymotion.com/video/",
                id.to_owned(),
            )
        }
        "clips.twitch.tv" | "twitch.tv" | "m.twitch.tv" => {
            let id = match path.as_slice() {
                ["embed"] if host == "clips.twitch.tv" => query("clip")?,
                [short] if host == "clips.twitch.tv" => short.to_string(),
                [_, "clip", id] => id.to_string(),
                _ => return None,
            };
            ("Twitch", "https://clips.twitch.tv/", id)
        }
        _ => return None,
    };
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let start = if provider == "YouTube" {
        query("start")
            .or_else(|| query("t"))
            .and_then(|n| n.strip_suffix('s').unwrap_or(&n).parse::<u32>().ok())
            .filter(|n| (1..=86400).contains(n))
    } else {
        None
    };
    Some(Video {
        provider,
        watch: format!("{base}{id}"),
        id,
        start,
    })
}

fn video_link(m: &Value) -> Option<Video> {
    use std::sync::LazyLock;
    static PLAYER: LazyLock<scraper::Selector> =
        LazyLock::new(|| scraper::Selector::parse("iframe[src]").unwrap());
    watch_url(field(m, "originalUrl")).or_else(|| {
        let html = m["html"].as_str()?;
        let fragment = scraper::Html::parse_fragment(html);
        fragment
            .select(&PLAYER)
            .find_map(|frame| watch_url(frame.attr("src")?))
    })
}

fn local_poster(src: &str) -> bool {
    if src.contains(char::is_control) {
        return false;
    }
    (src.starts_with('/') && !src.starts_with("//") && !src.contains('\\'))
        || Url::parse(src).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && matches!(
                    url.domain(),
                    Some("img.chronopin.com" | "chronopin.blob.core.windows.net")
                )
        })
}

fn media(out: &mut String, p: &Value, link: &str, detail: bool) {
    let mut images = items(p, "media")
        .iter()
        .filter_map(|m| {
            let is_video = m["type"] == 3 || m["type"] == "3";
            let video = if is_video { video_link(m) } else { None };
            let src = image_url(m)
                .filter(|url| !is_video || local_poster(url))
                .or_else(|| {
                    let url = field(m, "originalUrl");
                    ((m["type"] == 1 || m["type"] == "1") && safe_url(url)).then(|| url.to_owned())
                });
            if src.is_none() && video.is_none() {
                return None;
            }
            let dimension =
                |key: &str, fallback| m[key].as_u64().filter(|n| *n > 0).unwrap_or(fallback);
            Some((
                src,
                dimension("thumbWidth", dimension("originalWidth", 1000)),
                dimension("thumbHeight", dimension("originalHeight", 562)),
                video,
            ))
        })
        .collect::<Vec<_>>();
    images.sort_by_key(|(_, _, _, video)| video.is_none());
    let count = images.len();
    if count == 0 {
        out.push_str(r#"<div class="card-place">"#);
        place(out, p);
        out.push_str("</div>");
        return;
    }
    let gallery = if count > 1 {
        r#" data-media-carousel="true""#
    } else {
        ""
    };
    // Reserve the tallest slide upfront so paging images never moves the card below.
    let ratio = images
        .iter()
        .map(|(_, w, h, _)| *w as f64 / *h as f64)
        .fold(f64::INFINITY, f64::min);
    let source = field(p, "sourceUrl");
    let target = if detail && safe_url(source) {
        format!(
            r#"href="{}" target="_blank" rel="noopener noreferrer""#,
            esc(source)
        )
    } else {
        format!(r#"href="{link}""#)
    };
    let _ = write!(
        out,
        r#"<div class="card-media" dir="ltr"{gallery} style="--media-ratio:{ratio:.6}">"#
    );
    let title = esc(field(p, "title"));
    for (i, (src, w, h, video)) in images.iter().enumerate() {
        let hidden = if i == 0 { "" } else { " hidden" };
        if let Some(video) = video {
            let provider = video.provider;
            let start = video
                .start
                .map(|s| format!(r#" data-start-seconds="{s}""#))
                .unwrap_or_default();
            let _ = write!(
                out,
                r#"<a class="card-photo"{hidden} data-video="{provider}" data-video-id="{}"{start} href="{}" target="_blank" rel="noopener noreferrer" aria-label="Play video on {provider} · {title}" title="Play video on {provider}">"#,
                video.id,
                esc(&video.watch)
            );
        } else {
            let _ = write!(out, r#"<a class="card-photo"{hidden} {target}>"#);
        }
        if let Some(src) = src {
            let load = if detail && i == 0 {
                r#"loading="eager" fetchpriority="high""#
            } else {
                r#"loading="lazy""#
            };
            let _ = write!(
                out,
                r#"<img {load} decoding="async" draggable="false" src="{}"{} width="{w}" height="{h}" alt="{title}" referrerpolicy="no-referrer">"#,
                esc(src),
                prepared(src, detail)
            );
        }
        if video.is_some() {
            out.push_str(r#"<span class="card-play" aria-hidden="true"><svg viewBox="0 0 24 24" width="28" height="28" fill="currentColor"><path d="M8 5.2v13.6L19 12z"/></svg></span>"#);
        }
        out.push_str("</a>");
    }
    place(out, p);
    if count > 1 {
        out.push_str(r#"<div class="card-dots" role="group" aria-label="Media"><button type="button" data-step="-1" aria-label="Previous">‹</button>"#);
        for (i, (_, _, _, video)) in images.iter().enumerate() {
            let kind = if video.is_some() { "Video" } else { "Image" };
            let _ = write!(
                out,
                r#"<button type="button" data-slide="{i}" aria-label="{kind} {} of {count}" aria-pressed="{}"></button>"#,
                i + 1,
                i == 0
            );
        }
        out.push_str(r#"<button type="button" data-step="1" aria-label="Next">›</button></div>"#);
    }
    out.push_str("</div>");
}

fn event_text(p: &Value, tz: Tz, start: DateTime<Utc>, end: Option<DateTime<Utc>>) -> String {
    let prefix = if p["dateConfidence"] == "cancelled" {
        ""
    } else {
        "Starts "
    };
    if p["allDay"] == true {
        let day = start.date_naive();
        if let Some(last) = end
            .and_then(|v| v.date_naive().pred_opt())
            .filter(|d| *d > day)
        {
            return format!("{} - {}", day.format("%m/%d/%Y"), last.format("%m/%d/%Y"));
        }
        format!("{prefix}{}", day.format("%m/%d/%Y"))
    } else {
        let zone = if tz == chrono_tz::UTC { " UTC" } else { "" };
        format!(
            "{prefix}{}{zone}",
            start.with_timezone(&tz).format("%m/%d/%Y %-I:%M%p")
        )
    }
}

fn date_row(out: &mut String, p: &Value, tz: Tz, now: DateTime<Utc>, link: &str) {
    let Some(start) = timestamp(p, "utcStartDateTime") else {
        return;
    };
    let end = timestamp(p, "utcEndDateTime");
    let date = if p["allDay"] == true {
        start.date_naive()
    } else {
        start.with_timezone(&tz).date_naive()
    };
    let delta = (date - now.with_timezone(&tz).date_naive()).num_days();
    let _ = write!(
        out,
        r#"<div class="card-date"><a href="/search?q=date%3A{date}"><time datetime="{}">{}</time></a>"#,
        esc(field(p, "utcStartDateTime")),
        event_text(p, tz, start, end)
    );
    if !link.is_empty()
        && map_position(p).is_some()
        && start.date_naive() > NaiveDate::from_ymd_opt(1940, 1, 1).unwrap()
    {
        out.push_str(r#"<span class="card-weather" aria-hidden="true"></span>"#);
    }
    let level = field(p, "dateConfidence").to_ascii_lowercase();
    let tone = match level.as_str() {
        "confirmed" => "success",
        "scheduled" => "info",
        "estimated" => "warning",
        "delayed" | "cancelled" => "danger",
        _ => "muted",
    };
    if !level.is_empty() {
        let label = if level == "unknown" {
            "unverified"
        } else {
            level.as_str()
        };
        let _ = write!(
            out,
            r#"<a class="card-badge" data-tone="{tone}" href="{}">{}</a>"#,
            search_url("confidence", label),
            esc(label)
        );
    }
    if let Some(score) = p["confidenceScore"].as_u64() {
        let (tone, band) = match score {
            75.. => ("success", "high"),
            50.. => ("info", "medium"),
            25.. => ("warning", "low"),
            _ => ("danger", "low"),
        };
        let _ = write!(
            out,
            r#"<a class="card-badge" data-tone="{tone}" href="/search?q=confidence%3A{band}" title="Overall confidence {score}%">{score}%<span> {}</span></a>"#,
            label("confidence")
        );
    }
    rating(out, p);
    if let Some(n) = p["episodeCount"].as_u64().filter(|n| *n > 0) {
        let _ = write!(out, r#"<span class="card-episodes">▶ {n} episodes</span>"#);
    }
    if level != "cancelled" && !link.is_empty() {
        let label = match delta {
            0 => "Today".to_owned(),
            1 => "Tomorrow".to_owned(),
            -1 => "Yesterday".to_owned(),
            d if d < 0 => format!("{} days ago", -d),
            d => format!("In {d} days"),
        };
        let _ = write!(out, r#"<span class="card-distance">{label}</span>"#);
    }
    out.push_str("</div>");
    let reason = field(p, "dateConfidenceReasoning");
    if !reason.is_empty() && level != "unknown" {
        let text = if reason.contains("data-ref") {
            editor::display(reason, &editor::sources(p))
                .replace(r##"href="#ref-"##, &format!(r##"href="{link}#ref-"##))
        } else {
            esc(reason)
        };
        let _ = write!(out, r#"<div class="card-reason" dir="auto">{text}</div>"#);
    }
}

fn actions(out: &mut String, p: &Value) {
    let n = id(p);
    out.push_str(r#"<div class="card-actions"><div class="card-price">"#);
    if let Some(amount) = p["price"].as_f64().filter(|v| *v != 0.) {
        let currency = field(p, "priceCurrency");
        let (symbol, code) = match currency {
            "" | "USD" => ("$", "USD"),
            "EUR" => ("€", "EUR"),
            "GBP" => ("£", "GBP"),
            "JPY" => ("¥", "JPY"),
            other => (other, other),
        };
        let _ = write!(
            out,
            r#"<span data-money="{amount}" data-currency="{}">{}{amount}</span>"#,
            esc(code),
            esc(symbol)
        );
    }
    out.push_str(&esc(field(p, "restaurantPriceRange")));
    out.push_str("</div>");
    if let Some(score) = p["searchScore"].as_f64() {
        let _ = write!(
            out,
            r#"<span class="card-score" title="Relevance">{score:.2}<meter min="0" max="1" value="{score}"></meter></span>"#
        );
    }
    let views = p["viewCount"].as_u64().unwrap_or(0);
    let _ = write!(
        out,
        r#"<div class="card-counts"><span title="{views} views">{}<span data-views="{n}">{views}</span><span class="sr"> views</span></span>"#,
        icon(r#"<path d="M5 20v-6M12 20V5M19 20v-10"/>"#)
    );
    for (key, action, on, count, path) in [
        (
            "like",
            "Like",
            "hasLike",
            "likeCount",
            r#"<path d="M12 20.5s-8.5-5-8.5-11A4.8 4.8 0 0 1 12 6.6a4.8 4.8 0 0 1 8.5 2.9c0 6-8.5 11-8.5 11z"/>"#,
        ),
        (
            "favorite",
            "Watch",
            "hasFavorite",
            "favoriteCount",
            r#"<path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#,
        ),
    ] {
        let label = label(action);
        let picker = if key == "like" {
            format!(
                r#" data-like-picker="{}" aria-expanded="false""#,
                esc(field(p, "myReaction"))
            )
        } else {
            String::new()
        };
        let _ = write!(
            out,
            r#"<button type="button" data-toggle="/api/pins/{n}/{key}"{picker} aria-pressed="{}" title="{label}">{}<span class="sr">{label} </span><span data-count>{}</span></button>"#,
            p[on] == true,
            icon(path),
            p[count].as_u64().unwrap_or(0)
        );
    }
    out.push_str("</div></div>");
}

pub(super) fn render(p: &Value, tz: Tz) -> String {
    let now = Utc::now();
    let link = href(p);
    let tense = if p["allDay"] == true {
        let today = now.with_timezone(&tz).date_naive();
        let start = day(p, tz).unwrap_or(today);
        if start > today {
            "future"
        } else if timestamp(p, "utcEndDateTime").map_or(start < today, |t| t.date_naive() <= today)
        {
            "past"
        } else {
            "ongoing"
        }
    } else if let Some(start) = timestamp(p, "utcStartDateTime") {
        if start > now {
            "future"
        } else if timestamp(p, "utcEndDateTime").unwrap_or(start) <= now {
            "past"
        } else {
            "ongoing"
        }
    } else {
        "ongoing"
    };
    let mut out = format!(
        r#"<article class="pin-card" data-tense="{tense}" data-pin-id="{}"><div class="card-clip"><div class="card-body">"#,
        id(p)
    );
    heading(&mut out, p, tz, &link, now);
    media(&mut out, p, &link, false);
    date_row(&mut out, p, tz, now, &link);
    analytics::card_markets(&mut out, p);
    let raw = field(p, "description");
    if !raw.is_empty() {
        let _ = write!(
            out,
            r#"<div class="card-copy" dir="auto">{}</div>"#,
            ammonia::clean(raw)
        );
    }
    let _ = write!(
        out,
        r#"</div><a class="card-more" href="{link}">Show more</a></div>"#
    );
    actions(&mut out, p);
    out.push_str("</article>");
    out
}

// The pin page shares its gallery, date and actions with the listing. Its
// sources are a separate grid region so they can follow comments on mobile.
pub(super) fn story(p: &Value, tz: Tz) -> String {
    let mut out = String::from(r#"<article class="pin-story"><div class="story-meta">"#);
    if let Some(category) = p["categories"][0].as_str() {
        let _ = write!(
            out,
            r#"<a class="story-chip" href="/tag/{}">{}</a>"#,
            component(&topic_slug(category)),
            esc(category)
        );
    }
    if let Some(posted) = timestamp(p, "utcCreatedDateTime") {
        let at = posted.with_timezone(&tz);
        let _ = write!(
            out,
            r#"<a href="/search?q=posted%3A{}">Posted <time datetime="{}">{}<span> at {}</span></time></a>"#,
            at.date_naive(),
            esc(field(p, "utcCreatedDateTime")),
            at.format("%m/%d/%Y"),
            at.format("%-I:%M %P")
        );
    }
    let author = field(&p["user"], "userName");
    if !author.is_empty() {
        let _ = write!(
            out,
            r#"<a class="story-author" href="{}">{}</a>"#,
            search_url("user", author),
            esc(author)
        );
    }
    let canonical = href(p);
    let timeline = label("Timeline");
    let _ = write!(
        out,
        r#"<nav><a class="story-chip" href="/?pin={}">{}{timeline}</a>{}</nav></div>"#,
        id(p),
        icon(
            r#"<path d="M6 3v18M10 6h10M10 12h7M10 18h10"/><circle cx="6" cy="6" r="1.5"/><circle cx="6" cy="18" r="1.5"/>"#
        ),
        menu(p, &canonical, true)
    );
    let source = field(p, "sourceUrl");
    media(&mut out, p, &canonical, true);
    date_row(&mut out, p, tz, Utc::now(), "");
    if let Some(start) =
        timestamp(p, "utcStartDateTime").filter(|_| p["dateConfidence"] != "cancelled")
    {
        let _ = write!(
            out,
            r#"<div class="story-clock" hidden data-pin-start="{}" data-pin-since="{}" data-all-day="{}"><b>Starts in</b><progress aria-label="Elapsed" max="1"></progress><time></time></div>"#,
            start.to_rfc3339(),
            esc(field(p, "utcCreatedDateTime")),
            p["allDay"] == true
        );
    }
    let title = esc(field(p, "title"));
    if safe_url(source) {
        let _ = write!(
            out,
            r#"<h1 dir="auto"><a href="{}" target="_blank" rel="noopener noreferrer">{title} {}</a></h1>"#,
            esc(source),
            icon(
                r#"<path d="M13 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-7M14 3h7v7M21 3 10 14"/>"#
            )
        );
    } else {
        let _ = write!(out, r#"<h1 dir="auto">{title}</h1>"#);
    }
    if let Some(original) = p["originalTitle"]
        .as_str()
        .filter(|s| *s != field(p, "title"))
    {
        let _ = write!(
            out,
            r#"<details class="story-original"><summary>Original title</summary><p lang="en">{}</p></details>"#,
            esc(original)
        );
    }
    let sources = editor::sources(p);
    for (key, class) in [
        ("description", "story-intro"),
        ("longFormSummary", "story-summary"),
    ] {
        let raw = field(p, key);
        if !raw.is_empty() {
            let content = editor::display(raw, &sources);
            let _ = write!(
                out,
                r#"<div dir="auto" class="copy {class}">{content}</div>"#
            );
        }
    }
    actions(&mut out, p);
    for merchant in items(p, "merchants") {
        let url = field(merchant, "url");
        if safe_url(url) {
            let _ = write!(
                out,
                r#"<a class="story-chip" rel="sponsored noreferrer" href="{}">{}</a> "#,
                esc(url),
                esc(field(merchant, "label"))
            );
        }
    }
    out.push_str("</article>");
    out
}

pub(super) fn sources(p: &Value) -> String {
    let sources = editor::sources(p);
    if sources.is_empty() {
        return String::new();
    }
    let mut out = String::from(r#"<section class="story-sources"><h2>Sources</h2><ol>"#);
    for (index, url) in sources.into_iter().enumerate() {
        let number = index + 1;
        let _ = write!(
            out,
            r#"<li id="ref-{number}"><a rel="nofollow noreferrer" href="{0}">{0}</a></li>"#,
            esc(url)
        );
    }
    out.push_str("</ol></section>");
    out
}

pub(super) fn address(p: &Value) -> String {
    let address = field(p, "address");
    let location = if address.is_empty() {
        String::new()
    } else {
        let title = label("Share address");
        format!(
            r#"<span><button type="button" class="address-share" aria-label="{title}" title="{title}" aria-haspopup="menu" aria-expanded="false">{}{}</button><a href="{}">{}</a></span>"#,
            icon(
                r#"<path d="M20 10c0 6-8 12-8 12S4 16 4 10a8 8 0 1 1 16 0Z"/><circle cx="12" cy="10" r="3"/>"#
            ),
            dots(),
            search_url("place", address),
            esc(address)
        )
    };
    let map_label = if locale::current().is_some_and(|lang| lang != "en") {
        label("Map")
    } else {
        "View on map".to_owned()
    };
    let map = if map_position(p).is_some() {
        format!(
            r#"<a class="story-chip" href="/map?pin={}">{}{map_label}</a>"#,
            id(p),
            icon(r#"<path d="m3 6 6-3 6 3 6-3v15l-6 3-6-3-6 3zM9 3v15m6-12v15"/>"#)
        )
    } else {
        String::new()
    };
    format!(r#"<div class="story-address">{location}{map}</div>"#)
}

pub(super) fn tags(p: &Value) -> String {
    let mut out = String::from(r#"<div class="tags">"#);
    let company = field(p, "company");
    if !company.is_empty() {
        let _ = write!(
            out,
            r#"<a href="/company/{}">{}</a>"#,
            component(&topic_slug(company)),
            esc(company)
        );
    }
    for name in items(p, "categories")
        .iter()
        .skip(1)
        .filter_map(Value::as_str)
        .chain(
            items(p, "tags")
                .iter()
                .filter(|t| t["kind"] != "reserved")
                .take(40)
                .map(|t| field(t, "name")),
        )
        .filter(|name| !name.is_empty())
    {
        let _ = write!(
            out,
            r#"<a href="/tag/{}">{}</a>"#,
            component(&topic_slug(name)),
            esc(name)
        );
    }
    out.push_str("</div>");
    out
}

fn rating(out: &mut String, p: &Value) {
    // Forecast probabilities are not third-party reviews.
    let scores = items(p, "ratings")
        .iter()
        .filter_map(|rating| {
            let source = field(rating, "source");
            let max = rating["scoreMax"].as_f64()?;
            let score = rating["score"].as_f64()?;
            (max > 0. && !source.to_ascii_lowercase().ends_with("forecast"))
                .then_some((source, score, max))
        })
        .collect::<Vec<_>>();
    if scores.is_empty() {
        return;
    }
    let percent = (scores.iter().map(|(_, v, max)| v * 100. / max).sum::<f64>()
        / scores.len() as f64)
        .round();
    let (title, label) = match scores.as_slice() {
        [(src, v, max)]
            if *max != 100.
                || !matches!(
                    src.to_ascii_lowercase().as_str(),
                    "rotten tomatoes" | "anilist" | "steam"
                ) =>
        {
            (esc(src), format!("{v}/{max}"))
        }
        [(src, _, _)] => (esc(src), format!("{percent}%")),
        _ => (
            format!("Average of {} reviews", scores.len()),
            format!("{percent}%"),
        ),
    };
    let _ = write!(
        out,
        r#"<a class="card-rating" href="/search?q=rating%3A%3E%3D{percent}" title="{title}"><span aria-hidden="true">★</span>{label}</a>"#
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_menu_escapes_public_fields_and_preserves_the_canonical_link() {
        let p = json!({"id":51,"title":"Translated","originalTitle":"Original","user":{"id":8,"userName":"<reader>"},"companyId":9,"company":"A \"Team\"","address":"3 <Road>","email":"private"});
        let card = menu(&p, &href(&p), false);
        assert!(card.contains(r#"data-menu-url="/pin/51/original""#));
        assert!(
            card.contains("More actions")
                && card.contains("&lt;reader&gt;")
                && card.contains("&quot;Team&quot;")
        );
        assert!(!card.contains("private"));
        assert!(menu(&p, &href(&p), true).contains("Pin actions"));
        let address = address(&p);
        assert!(address.contains("Share address") && address.contains("3 &lt;Road&gt;"));
    }

    #[test]
    fn media_confidence_and_action_hooks() {
        let p = json!({"id":5,"title":"Power","media":[{"thumbName":"https://img.chronopin.com/thumb/a.jpg","thumbWidth":640,"thumbHeight":360},{"thumbName":"https://img.chronopin.com/thumb/b.webp"}],"company":"One & Two","latitude":1.0,"longitude":2.0,"dateConfidence":"scheduled","confidenceScore":86,"allDay":true,"utcStartDateTime":"2026-09-20T00:00:00Z","utcEndDateTime":"2026-09-23T00:00:00Z","hasFavorite":true});
        let html = render(&p, chrono_tz::America::Los_Angeles);
        for needle in [
            "09/20/2026 - 09/22/2026",
            "86%",
            "r/v1/640/a.jpg.webp",
            "r/v1/640/b.webp 640w",
            r#"data-slide="1""#,
            "One &amp; Two",
            "/map?pin=5",
            r#"data-toggle="/api/pins/5/favorite" aria-pressed="true""#,
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains(".webp.webp"));
    }
    #[test]
    fn location_badges_need_public_coordinates_and_a_supported_date() {
        let mut pin = json!({"id":7,"title":"Equator","latitude":0.0,"longitude":-90.5,
            "utcStartDateTime":"2026-09-20T00:00:00Z"});
        let html = render(&pin, chrono_tz::UTC);
        assert!(html.contains(r#"href="/map?pin=7" data-place-pin="7" data-lat="0" data-lon="-90.5" referrerpolicy="no-referrer" hidden"#));
        assert!(html.contains(r#"class="card-weather" aria-hidden="true""#));
        assert!(!html.contains("/weather"));
        pin["utcStartDateTime"] = json!("1900-01-01T00:00:00Z");
        let old = render(&pin, chrono_tz::UTC);
        assert!(old.contains("data-place-pin"));
        assert!(!old.contains("card-weather"));
        pin["utcStartDateTime"] = json!("2026-09-20T00:00:00Z");
        for lat in [Value::Null, json!("0"), json!(-91.0)] {
            pin["latitude"] = lat;
            let html = render(&pin, chrono_tz::UTC);
            assert!(!html.contains("data-place-pin") && !html.contains("card-weather"));
        }
    }
    #[test]
    fn video_posters_lead_without_loading_a_player() {
        let p = json!({"id":11,"title":"Watch & listen","media":[
            {"type":1,"thumbName":"/picture.jpg"},
            {"type":3,"thumbName":"/poster.jpg","originalUrl":"https://www.youtube.com/embed/CL1EFACsWag?autoplay=1",
             "html":"<iframe src='https://evil.invalid/'></iframe>"},
            {"type":"3","thumbName":"https://evil.invalid/video.jpg","html":"<iframe src='//player.vimeo.com/video/1234567' onload='alert(1)'></iframe>"}
        ]});
        for html in [render(&p, chrono_tz::UTC), story(&p, chrono_tz::UTC)] {
            for needle in [
                r#"href="https://www.youtube.com/watch?v=CL1EFACsWag""#,
                r#"href="https://vimeo.com/1234567""#,
                r#"aria-label="Play video on YouTube · Watch &amp; listen""#,
                r#"aria-label="Video 1 of 3""#,
                r#"aria-label="Image 3 of 3""#,
                r#"class="card-play""#,
            ] {
                assert!(html.contains(needle), "{needle}");
            }
            assert!(html.find("/poster.jpg").unwrap() < html.find("/picture.jpg").unwrap());
            for unsafe_part in ["evil.invalid", "<iframe", "onload=", "autoplay="] {
                assert!(!html.contains(unsafe_part));
            }
        }
    }

    #[test]
    fn playback_metadata_is_inert_and_bound_to_the_watch_link() {
        let pin = json!({"id":12,"title":"Playlist","media":[
            {"type":3,"originalUrl":"https://youtu.be/CL1EFACsWag?t=10s&autoplay=1&origin=evil.invalid"},
            {"type":3,"html":r#"<iframe src="//player.vimeo.com/video/56789?foo=evil.invalid" onload="alert(1)"></iframe>"#},
            {"type":3,"originalUrl":"https://dai.ly/x1234"},
            {"type":3,"originalUrl":"https://clips.twitch.tv/embed?clip=Clip_1&parent=evil.invalid"},
            {"type":3,"originalUrl":"https://evil.invalid/embed/fake","html":"<script>alert(1)</script>"}
        ]});
        let html = render(&pin, chrono_tz::UTC);
        assert!(html.contains(r#"data-pin-id="12""#));
        for page in [html, story(&pin, chrono_tz::UTC)] {
            assert_eq!(page.matches("data-video-id=").count(), 4);
            for needle in [
                r#"data-video="YouTube" data-video-id="CL1EFACsWag" data-start-seconds="10""#,
                r#"data-video="Vimeo" data-video-id="56789""#,
                r#"data-video="Dailymotion" data-video-id="x1234""#,
                r#"data-video="Twitch" data-video-id="Clip_1""#,
                r#"href="https://clips.twitch.tv/Clip_1" target="_blank" rel="noopener noreferrer""#,
            ] {
                assert!(page.contains(needle), "{needle}");
            }
            for unwanted in ["<iframe", "autoplay", "evil.invalid", "onload=", "<script"] {
                assert!(!page.contains(unwanted), "{unwanted}");
            }
        }
    }

    #[test]
    fn video_links_require_recognized_hosts_and_identifiers() {
        assert!(!local_poster("//evil.invalid/p.jpg"));
        assert!(!local_poster("/\n/evil.invalid/p.jpg"));
        assert!(!local_poster("https://img.chronopin.com.invalid/p.jpg"));
        assert!(!local_poster("https://name@img.chronopin.com/p.jpg"));
        assert!(!local_poster("https://img.chronopin.com:4000/p.jpg"));
        assert!(local_poster("https://img.chronopin.com/thumb/p.jpg"));
        for (url, expected) in [
            (
                "https://youtu.be/CL1EFACsWag?t=10",
                "https://www.youtube.com/watch?v=CL1EFACsWag",
            ),
            (
                "https://www.dailymotion.com/embed/video/x123abc",
                "https://www.dailymotion.com/video/x123abc",
            ),
            (
                "https://clips.twitch.tv/embed?clip=Clip_123&parent=unknown",
                "https://clips.twitch.tv/Clip_123",
            ),
        ] {
            assert_eq!(watch_url(url).unwrap().watch, expected)
        }
        for url in [
            "javascript:alert(1)",
            "https://youtube.com.invalid/watch?v=CL1EFACsWag",
            "https://youtube.com@evil.invalid/embed/CL1EFACsWag",
            "https://youtube.com/watch?v=CL1EFACs%22ag",
            "https://www.youtube.com/redirect?q=anything",
            "https://vimeo.com/abc",
            "https://player.vimeo.com:8443/video/1234567",
            "https://dai.ly/bad-id",
            "https://clips.twitch.tv/embed?clip=foo%26parent%3Devil.invalid",
        ] {
            assert!(watch_url(url).is_none(), "{url}");
        }
    }

    #[test]
    fn story_has_a_gallery_and_matching_source_anchors() {
        let p = json!({"id":10,"title":"Gallery","media":[{"thumbName":"/one.jpg"},{"thumbName":"/two.jpg"}],"sourceUrl":"https://example.org/source","longFormSummary":r#"<p>Text<cite data-ref="https://example.org/source"></cite></p>"#,"tags":[{"name":"Test tag"}],"ratings":[{"source":"Steam","score":84,"scoreMax":100},{"source":"Forecast","score":1,"scoreMax":100}],"utcStartDateTime":"2026-11-25T00:00:00.000Z"});
        let html = story(&p, chrono_tz::UTC);
        for needle in [
            "data-media-carousel",
            "/one.jpg",
            "/two.jpg",
            r#"href="/?pin=10""#,
            "#ref-1",
            "data-pin-start",
            "84%",
            r#"data-views="10""#,
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(sources(&p).contains(r#"id="ref-1""#));
        assert!(tags(&p).contains("/tag/test-tag"));
    }
    #[test]
    fn plain_text_and_safe_html_share_no_unsafe_links() {
        let p = json!({"id":13,"title":"<script>","dateConfidence":"cancelled","description":"<em>ok</em><script>alert(1)</script>","company":"<img onerror=alert(1)>","companyLogoUrl":"javascript:alert(1)","address":"<svg onload=alert()>","media":[{"type":1,"originalUrl":"javascript:alert(1)"}],"utcStartDateTime":"2026-01-01T00:10:00Z"});
        let html = render(&p, chrono_tz::America::Los_Angeles);
        assert!(html.contains("<em>ok</em>") && html.contains("12/31/2025 4:10PM"));
        for needle in [
            "<script>",
            "<svg onload",
            "<img onerror",
            "javascript:",
            "Starts ",
            "card-media",
        ] {
            assert!(!html.contains(needle), "{needle}");
        }
    }
}
