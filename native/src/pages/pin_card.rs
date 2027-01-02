// Timeline and search share the same card markup, including subsequent pages.
use super::*;

mod date_ranges;

fn label(key: &str) -> String {
    esc(locale::label(locale::current().unwrap_or("en"), key))
}

fn icon(path: &str) -> String {
    format!(
        r#"<svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#
    )
}

pub(super) fn search_url(key: &str, value: &str) -> String {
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

fn predicted(p: &Value) -> bool {
    tagged(p, "Predicted") || (p["dateConfidence"] == "estimated" && tagged(p, "Prediction Market"))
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
    impact(
        out,
        &p["marketImpact"],
        field(p, "marketImpactReason"),
        field(p, "marketImpactAssets"),
    );
    if p["curated"] == true {
        out.push_str(r#"<a class="card-status" data-tone="curated" href="/search?q=tag%3ACurated">Curated</a>"#);
    }
    if tagged(p, "Seasonal") {
        out.push_str(r#"<a class="card-status" data-tone="seasonal" href="/search?q=tag%3ASeasonal">Seasonal</a>"#);
    }
    if predicted(p) {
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

fn place_links(out: &mut String, address: &str) {
    out.push_str(r#"<span class="card-address">"#);
    let mut place = address;
    if let Some((prefix, rest)) = address.split_once(':')
        && ["Estimated", "Estimated location"]
            .iter()
            .any(|s| prefix.trim().eq_ignore_ascii_case(s))
    {
        place = rest;
        let _ = write!(
            out,
            r#"<a class="estimated-place" href="/search?q=place%3AEstimated">{}</a>"#,
            label("Estimated")
        );
    }
    for (i, name) in place
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(
            out,
            r#"<a href="{}">{}</a>"#,
            search_url("place", name),
            esc(name)
        );
    }
    out.push_str("</span>");
}

fn place(out: &mut String, p: &Value, detail: bool, overlay: bool) {
    let company = field(p, "company");
    let address = field(p, "address");
    // On the detail page the map already labels a geocoded location.
    if detail && !address.is_empty() && map_position(p).is_none() {
        if overlay {
            let _ = write!(out, r#"<span class="card-address">{}</span>"#, esc(address));
        } else {
            place_links(out, address);
        }
    } else if !detail && !address.is_empty() {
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
    let supported = !name.contains('/')
        || [
            "restaurant-dishes/",
            "restaurant-images/",
            "restaurant-galleries/",
            "landing-galleries/",
        ]
        .iter()
        .any(|prefix| name.starts_with(prefix));
    if !supported
        || name.contains(['?', '#', ',', ' '])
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
        watch: match start {
            Some(seconds) => format!("{base}{id}&t={seconds}s"),
            None => format!("{base}{id}"),
        },
        id,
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

pub(crate) fn youtube_poster(m: &Value) -> Option<String> {
    video_link(m)?.poster()
}
impl Video {
    fn poster(&self) -> Option<String> {
        (self.provider == "YouTube")
            .then(|| format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", self.id))
    }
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
                    ((m["type"] == 1 || m["type"] == "1") && safe_url(url))
                        .then(|| published_image(url))
                });
            // Prefer the stored poster. A provider still is sufficient for a
            // YouTube link without a local thumbnail. Never mount the player.
            let src = src.or_else(|| video.as_ref().and_then(Video::poster));
            if src.is_none() && video.is_none() {
                return None;
            }
            let dimension =
                |key: &str, fallback| m[key].as_u64().filter(|n| *n > 0).unwrap_or(fallback);
            let w = dimension("thumbWidth", dimension("originalWidth", 1000));
            let h = dimension("thumbHeight", dimension("originalHeight", 562));
            // On the article only, turn a tall infographic into readable
            // full-width bands. Bound the number of slides for bad metadata.
            let ratio = h as f64 / w as f64;
            let bands = if detail && (m["type"] == 1 || m["type"] == "1") && ratio >= 2.2 {
                (ratio.round() as usize).clamp(2, 24)
            } else {
                1
            };
            Some((src, w, h, video, bands))
        })
        .collect::<Vec<_>>();
    images.sort_by_key(|(_, _, _, video, _)| video.is_none());
    let count: usize = images.iter().map(|image| image.4).sum();
    // A player draws its own controls. Put the place in a separate row
    // for the entire gallery so it stays visible while changing slides.
    let place_row = count == 0 || (detail && images.iter().any(|image| image.3.is_some()));
    if place_row {
        out.push_str(r#"<div class="card-place">"#);
        place(out, p, detail, false);
        out.push_str("</div>");
        if count == 0 {
            return;
        }
    }
    let gallery = if count > 1 {
        r#" data-media-carousel="true""#
    } else {
        ""
    };
    // Stills are capped at 416px in article galleries. A full-width band or
    // 16:9 player can grow taller, independently of the stills and poster art.
    let mut ratio = f64::INFINITY;
    let mut uncapped = f64::INFINITY;
    for (_, w, h, video, bands) in &images {
        let slide = if detail && video.is_some() {
            16.0 / 9.0
        } else {
            *w as f64 * *bands as f64 / *h as f64
        };
        ratio = ratio.min(slide);
        if detail && count > 1 && (*bands > 1 || video.is_some()) {
            uncapped = uncapped.min(slide);
        }
    }
    let extra = if uncapped.is_finite() {
        format!(";--uncapped-ratio:{uncapped:.9}")
    } else {
        String::new()
    };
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
        r#"<div class="card-media" dir="ltr"{gallery} style="--media-ratio:{ratio:.9}{extra}">"#
    );
    let title = esc(field(p, "title"));
    let slides = images
        .iter()
        .flat_map(|image| (0..image.4).map(move |band| (image, band)));
    for (i, ((src, w, h, video, bands), band)) in slides.clone().enumerate() {
        let hidden = if i == 0 { "" } else { " hidden" };
        if let Some(video) = video {
            let provider = video.provider;
            let _ = write!(
                out,
                r#"<a class="card-photo"{hidden} data-video="{provider}" data-video-id="{}" href="{}" target="_blank" rel="noopener noreferrer" aria-label="Play video on {provider} · {title}" title="Play video on {provider}">"#,
                video.id,
                esc(&video.watch)
            );
        } else if *bands > 1 {
            let _ = write!(
                out,
                r#"<a class="card-photo" data-media-band="{band}" style="--band-top:-{}%;--band-ratio:{w}/calc({h} / {bands})"{hidden} {target}>"#,
                band * 100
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
    if !place_row {
        place(out, p, detail, true);
    }
    if count > 1 {
        out.push_str(r#"<div class="card-dots" role="group" aria-label="Media"><button type="button" data-step="-1" aria-label="Previous">‹</button>"#);
        for (i, ((_, _, _, video, _), _)) in slides.enumerate() {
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

// A delayed date compares UTC calendar days, independent of the viewer's timezone.
fn story_delay(p: &Value, day: NaiveDate) -> Option<(NaiveDate, String)> {
    use chrono::Datelike;
    let first = field(p, "originalStartDate")
        .get(..10)?
        .parse::<NaiveDate>()
        .ok()?;
    let days = (day - first).num_days();
    if days <= 0 || field(p, "dateConfidence") == "cancelled" {
        return None;
    }
    let months = (day.year() - first.year()) * 12 + day.month() as i32 - first.month() as i32;
    let (span, unit) = if days < 14 {
        (days as f64, "day")
    } else if months < 2 {
        ((days as f64 / 7.).round(), "week")
    } else if months < 18 {
        (months as f64, "month")
    } else {
        ((months as f64 / 6.).round() / 2., "year")
    };
    let plural = if span == 1. { "" } else { "s" };
    Some((first, format!("{span} {unit}{plural}")))
}

fn impact(out: &mut String, weight: &Value, reason: &str, assets: &str) {
    if let Some(n) = weight.as_u64().filter(|n| *n >= 3) {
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
            esc(reason),
            esc(assets),
            icon(r#"<path d="m3 17 6-6 4 4 8-8M15 7h6v6"/>"#)
        );
    }
}
fn date_row(out: &mut String, p: &Value, tz: Tz, now: DateTime<Utc>, link: &str, market: &Value) {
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
        {
            let mut text = event_text(p, tz, start, end);
            if link.is_empty() && p["allDay"] == true && p["allDayStated"] == true {
                text.push_str(" - ");
                text.push_str(&label("All day"));
            }
            text
        }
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
        "unknown" => "muted",
        _ => "",
    };
    if !tone.is_empty() {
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
    let delay = if link.is_empty() {
        story_delay(p, start.date_naive())
    } else {
        None
    };
    if let Some((first, span)) = &delay {
        let estimated = field(p, "delayReasoning")
            .split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("estimated"));
        let approx = if estimated { "~" } else { "" };
        let _ = write!(
            out,
            r#"<span class="card-badge" data-tone="danger" title="First promised for {first}">{approx}{span} late</span>"#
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
    if link.is_empty() {
        impact(
            out,
            &market["weight"],
            field(market, "reason"),
            field(market, "assets"),
        );
    } else {
        compact_badges(out, p);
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
    if !reason.is_empty() && (link.is_empty() || level != "unknown") {
        let text = if link.is_empty() {
            date_ranges::reasoning(p, reason)
        } else if reason.contains("data-ref") {
            editor::display(reason, &editor::sources(p))
                .replace(r##"href="#ref-"##, &format!(r##"href="{link}#ref-"##))
        } else {
            esc(reason)
        };
        let _ = write!(out, r#"<div class="card-reason" dir="auto">{text}</div>"#);
    }
    if let Some((first, span)) = delay {
        let reason = esc(field(p, "delayReasoning"));
        let _ = write!(
            out,
            r#"<div class="card-reason" dir="auto">Delayed from {} to {}: {span} later. {reason}</div>"#,
            first.format("%m/%d/%Y"),
            start.format("%m/%d/%Y")
        );
    }
}

fn actions(out: &mut String, p: &Value, detail: bool, admin: bool) {
    let n = id(p);
    out.push_str(r#"<div class="card-actions"><div class="card-price">"#);
    if let Some(amount) = p["price"].as_f64().filter(|v| *v != 0.) {
        if detail {
            let kind = if field(p, "productName").is_empty() {
                "Cost"
            } else {
                "MSRP"
            };
            let _ = write!(
                out,
                r#"<span class="story-price-label">{}</span> "#,
                label(kind)
            );
        }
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
    if detail && admin {
        let _ = write!(
            out,
            r#"<a href="/update/{n}" class="pin-edit" aria-label="{0}" title="{0}">{1}</a>"#,
            label("Edit pin"),
            icon(r#"<path d="M4 20h4L18.5 9.5a2.1 2.1 0 0 0-4-4L4 16v4zM13.5 6.5l4 4"/>"#)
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
    date_row(&mut out, p, tz, now, &link, &Value::Null);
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
    actions(&mut out, p, false, false);
    out.push_str("</article>");
    out
}

// The pin page shares its gallery, date and actions with the listing. Its
// sources are a separate grid region so they can follow comments on mobile.
pub(super) fn story(p: &Value, tz: Tz) -> String {
    story_with_signals(p, tz, &Value::Null, "", false)
}

fn restaurant_region(p: &Value) -> Option<&'static str> {
    if !items(p, "categories").iter().any(|c| c == "Food")
        || !["Restaurant Opening", "Restaurant", "Restaurants"]
            .iter()
            .any(|name| tagged(p, name))
    {
        return None;
    }
    let tags = items(p, "tags");
    guides::PLACES.iter().find_map(|(slug, (city, _, _))| {
        tags.iter()
            .any(|tag| field(tag, "name") == city.as_str())
            .then_some(slug.as_str())
    })
}

fn story_clock(out: &mut String, p: &Value, mut start: DateTime<Utc>, data: &Value) {
    let project = ["Proposed", "In Progress", "Completed", "Withdrawn"]
        .iter()
        .any(|status| tagged(p, status));
    let mut all_day = p["allDay"] == true;
    let mut end = timestamp(p, "utcEndDateTime").filter(|_| project);
    let table = items(&data["performance"][0], "tables")
        .iter()
        .find(|t| t["display"] == "timeline" && items(t, "columns").len() == 4)
        .unwrap_or(&Value::Null);
    let mark = |date: &str, name: &str| {
        let day = analytics::milestone_day(date)?;
        Some((day, json!([day.to_string(), name, date])))
    };
    let mut marks = items(table, "rows")
        .iter()
        .filter_map(|row| mark(row[0].as_str()?, row[1].as_str()?))
        .collect::<Vec<_>>();
    let mut stage = "";
    let mut finish = "Completion";
    if marks.len() >= 2 {
        // Launch pins can have earlier history. Timeline dates include the last
        // milestone, unlike an all-day pin's exclusive end.
        marks.sort_by_key(|m| m.0);
        let first = marks[0].0.and_time(chrono::NaiveTime::MIN).and_utc();
        if first < start {
            start = first;
            all_day = true;
        }
        end = marks
            .last()
            .map(|m| m.0.and_time(chrono::NaiveTime::MIN).and_utc());
        stage = table["stages"][0].as_str().unwrap_or("");
        if !project {
            finish = if items(p, "categories")
                .iter()
                .any(|c| c == "Computing" || c == "Semiconductors")
            {
                "Commercialization"
            } else {
                "Final milestone"
            };
        }
    } else {
        marks.clear();
        if let Some(until) = end {
            if all_day {
                end = until.checked_sub_days(chrono::Days::new(1));
            }
            marks.extend(
                items(&data["factory"][0]["profile"], "milestones")
                    .iter()
                    .filter_map(|m| mark(field(m, "date"), field(m, "label"))),
            );
        }
    }
    let _ = write!(
        out,
        r#"<div class="story-clock" hidden data-pin-start="{}" data-pin-since="{}" data-all-day="{all_day}""#,
        start.to_rfc3339(),
        esc(field(p, "utcCreatedDateTime"))
    );
    if let Some(until) = end.filter(|date| *date > start) {
        let marks = Value::Array(marks.into_iter().map(|m| m.1).collect());
        let _ = write!(
            out,
            r#" data-pin-end="{}" data-finish="{}" data-stage="{}" data-marks="{}""#,
            until.to_rfc3339(),
            label(finish),
            esc(stage),
            esc(&marks.to_string())
        );
    }
    let _ = write!(
        out,
        r#"><b>{}</b><progress aria-label="{}" max="1"></progress><time></time></div>"#,
        label("Starts in"),
        label("Elapsed")
    );
}

pub(super) fn story_with_signals(
    p: &Value,
    tz: Tz,
    signals: &Value,
    author_card: &str,
    admin: bool,
) -> String {
    let mut out = String::from(r#"<article class="pin-story"><div class="story-meta">"#);
    if let Some(category) = p["categories"][0].as_str() {
        let _ = write!(
            out,
            r#"<a class="story-chip" href="{}">{}</a>"#,
            search_url("tag", category),
            label(category)
        );
    }
    if let Some(posted) = timestamp(p, "utcCreatedDateTime") {
        let at = posted.with_timezone(&tz);
        let posted = label("Posted");
        let date = at.format("%m/%d/%Y");
        let time = at.format("%-I:%M %P");
        let _ = write!(
            out,
            r#"<span>{posted} <a href="/search?q=posted%3A{}"><time datetime="{}" title="{posted} {date} at {time}">{date}<span> at {time}</span></time></a></span>"#,
            at.date_naive(),
            esc(field(p, "utcCreatedDateTime"))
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
    out.push_str("<nav>");
    if let Some(region) = restaurant_region(p) {
        let _ = write!(
            out,
            r#"<a class="story-chip curated" href="/restaurants/{}">{}{}</a>"#,
            component(region),
            icon(
                r#"<path d="M20 10c0 5-8 12-8 12S4 15 4 10a8 8 0 1 1 16 0Z"/><circle cx="12" cy="10" r="3"/>"#
            ),
            label("Curated restaurants")
        );
    }
    let music_chart = tagged(p, "Music Chart");
    let song = if music_chart || tagged(p, "Music Ranking") {
        catalog::story_song(p)
    } else {
        None
    };
    if music_chart || song.is_some() {
        let url = song
            .map(catalog::ranking_url)
            .unwrap_or_else(|| "/music".to_owned());
        let _ = write!(
            out,
            r#"<a class="story-chip" href="{}">{}{}</a>"#,
            esc(&url),
            icon(r#"<path d="M9 18V5l12-2v13a3 3 0 1 1-2-3M9 18a3 3 0 1 1-2-3M9 9l12-2"/>"#),
            label("Music Rankings")
        );
    }
    let timeline = label("To timeline");
    let _ = write!(
        out,
        r#"<a class="story-chip" href="/?pin={}">{}{timeline}</a>{}</nav></div>"#,
        id(p),
        icon(
            r#"<path d="M6 3v18M10 6h10M10 12h7M10 18h10"/><circle cx="6" cy="6" r="1.5"/><circle cx="6" cy="18" r="1.5"/>"#
        ),
        menu(p, &canonical, true)
    );
    let source = field(p, "sourceUrl");
    if let Some(video) = song.and_then(|track| track["youtubeId"].as_str())
        && !items(p, "media")
            .iter()
            .any(|m| m["type"] == 3 || m["type"] == "3")
        && watch_url(&format!("https://youtu.be/{video}")).is_some()
    {
        let mut pin = p.clone();
        let mut media_items = items(p, "media").to_vec();
        media_items.push(json!({"type":3,"originalUrl":format!("https://youtu.be/{video}")}));
        pin["media"] = Value::Array(media_items);
        media(&mut out, &pin, &canonical, true);
    } else {
        media(&mut out, p, &canonical, true);
    }
    date_row(
        &mut out,
        p,
        tz,
        Utc::now(),
        "",
        &signals["analytics"]["market-impact"][0],
    );
    date_ranges::render(&mut out, p, tz, signals);
    if p["dateConfidence"] == "cancelled" && timestamp(p, "utcStartDateTime").is_some() {
        let _ = write!(
            out,
            r#"<div class="story-clock cancelled"><b>{}</b></div>"#,
            label("Cancelled: no countdown")
        );
    } else if let Some(start) = timestamp(p, "utcStartDateTime") {
        story_clock(&mut out, p, start, &signals["analytics"]);
    }
    if has_place(p) {
        ratings(&mut out, p, true);
    }
    analytics::before_title(&mut out, &signals["analytics"]);
    let title = esc(field(p, "title"));
    if safe_url(source) {
        let _ = write!(
            out,
            r#"<h1 dir="auto"><a href="{0}" target="_blank" rel="noopener noreferrer">{title}</a><a class="story-source" href="{0}" target="_blank" rel="noopener noreferrer" aria-label="{1}">{2}</a></h1>"#,
            esc(source),
            label("Open the source"),
            icon(
                r#"<path d="M13 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-7M14 3h7v7M21 3 10 14"/>"#
            )
        );
    } else {
        let _ = write!(out, r#"<h1 dir="auto">{title}</h1>"#);
    }
    if let Some(original) = p["originalTitle"]
        .as_str()
        .filter(|s| !s.is_empty() && (p["translatedTo"].is_string() || *s != field(p, "title")))
    {
        let _ = write!(
            out,
            r#"<details class="story-original"><summary>{}</summary><p lang="en">{}: <span>{}</span></p></details>"#,
            label("Translated automatically from the original"),
            label("Original title"),
            esc(original)
        );
    }
    out.push_str(r#"<div class="article-badges">"#);
    story_badges(&mut out, p);
    out.push_str("</div>");
    awards(&mut out, p);
    out.push_str(&analytics::after_title(p, signals));
    if let Some(song) = song {
        music_panel(&mut out, song);
    }
    let sources = editor::sources(p);
    for (key, class) in [
        ("description", "story-intro"),
        ("longFormSummary", "story-summary"),
    ] {
        let raw = field(p, key);
        if !raw.is_empty() {
            // Let wide tables scroll independently without shrinking short ones.
            let content = editor::display(raw, &sources)
                .replace("<table", r#"<div class="story-table" tabindex="0"><table"#)
                .replace("</table>", "</table></div>");
            let _ = write!(
                out,
                r#"<div dir="auto" class="copy {class}">{content}</div>"#
            );
        }
    }
    analytics::after_text(&mut out, p, signals);
    out.push_str(author_card);
    actions(&mut out, p, true, admin);
    for merchant in items(p, "merchants") {
        let url = field(merchant, "url");
        if safe_url(url) {
            let _ = write!(
                out,
                r#"<a class="story-chip" target="_blank" rel="sponsored noopener noreferrer" href="{}">{}</a> "#,
                esc(url),
                esc(field(merchant, "label"))
            );
        }
    }
    out.push_str("</article>");
    out
}

pub(super) fn address(p: &Value) -> String {
    let address = field(p, "address");
    let location = if address.is_empty() {
        String::new()
    } else {
        let title = label("Share address");
        let (estimated, place) = address
            .split_once(':')
            .filter(|(prefix, _)| {
                prefix.trim().eq_ignore_ascii_case("estimated")
                    || prefix.trim().eq_ignore_ascii_case("estimated location")
            })
            .map_or((false, address), |(_, place)| (true, place.trim()));
        let mut parts = String::new();
        if estimated {
            let _ = write!(
                parts,
                r#"<a class="place-estimate" href="{}">{}</a> "#,
                search_url("place", "Estimated"),
                label("Estimated")
            );
        }
        for (i, part) in place
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .enumerate()
        {
            if i > 0 {
                parts.push_str(", ");
            }
            let _ = write!(
                parts,
                r#"<a href="{}">{}</a>"#,
                search_url("place", part),
                esc(part)
            );
        }
        format!(
            r#"<span><button type="button" class="address-share" data-address="{}" aria-label="{title}" title="{title}" aria-haspopup="menu" aria-expanded="false">{}{}</button><span class="place-links">{parts}</span></span>"#,
            esc(address),
            icon(
                r#"<path d="M20 10c0 6-8 12-8 12S4 16 4 10a8 8 0 1 1 16 0Z"/><circle cx="12" cy="10" r="3"/>"#
            ),
            dots()
        )
    };
    let map_label = if locale::current().is_some_and(|lang| lang != "en") {
        label("Map")
    } else {
        "To map".to_owned()
    };
    let map = if map_position(p).is_some() {
        format!(
            r#"<a class="story-chip" data-to-map href="/map?pin={}">{}{map_label}</a>"#,
            id(p),
            icon(r#"<path d="m3 6 6-3 6 3 6-3v15l-6 3-6-3-6 3zM9 3v15m6-12v15"/>"#)
        )
    } else {
        String::new()
    };
    format!(r#"<div class="story-address">{location}{map}</div>"#)
}

pub(super) fn flight_caption(path: &Value) -> String {
    if !path.is_object() {
        return String::new();
    }
    let heading = if path["estimated"] == true {
        "Estimated flight path"
    } else {
        "Flight path"
    };
    let mut out = format!(r#"<p class="flight-caption"><span>{heading}"#);
    let name = field(path, "label").trim();
    if !name.is_empty() {
        let _ = write!(out, " · {}", esc(name));
    }
    out.push_str("</span>");
    let url = field(path, "sourceUrl");
    if safe_url(url) {
        let _ = write!(
            out,
            r#"<a href="{}" target="_blank" rel="noopener noreferrer">Full simulation</a>"#,
            esc(url)
        );
    }
    out.push_str("</p>");
    out
}

#[test]
fn flight_caption_requires_a_track_and_only_links_web_sources() {
    assert!(flight_caption(&Value::Null).is_empty());
    let html = flight_caption(&json!({
        "estimated":true,"label":"<test>","sourceUrl":"javascript:alert(1)"
    }));
    assert!(html.contains("Estimated flight path · &lt;test&gt;"));
    assert!(!html.contains("href"));
    assert!(
        flight_caption(&json!({"sourceUrl":"https://example.org"})).contains("Full simulation")
    );
}

pub(super) fn tags(p: &Value, names: &std::collections::HashSet<String>) -> String {
    let mut chips = String::new();
    let mut seen = std::collections::HashSet::new();
    let tags = items(p, "tags");
    let mut add = |name: &str, kind: &str| {
        let name = name.trim();
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            return;
        }
        let _ = write!(
            chips,
            r#"<li><a class="{}" href="{}">{}</a></li>"#,
            kind,
            search_url("tag", name),
            esc(name)
        );
    };
    // Site tags lead, followed by derived filters, categories and ordinary topics.
    for name in [
        "Proposed",
        "In Progress",
        "Completed",
        "Withdrawn",
        "Rumor",
        "Seasonal",
    ] {
        if tagged(p, name) {
            add(name, "site-tag");
        }
    }
    if tagged(p, "Thread") {
        add("Thread", "reserved");
    }
    if predicted(p) {
        add("Predicted", "reserved");
    }
    for tag in tags.iter().filter(|t| t["kind"] == "reserved") {
        add(field(tag, "name"), "reserved");
    }
    for category in items(p, "categories")
        .iter()
        .skip(1)
        .filter_map(Value::as_str)
    {
        add(category, "category");
    }
    for tag in tags {
        let name = field(tag, "name").trim();
        if !names.contains(&name.to_lowercase()) {
            add(name, "topic");
        }
    }
    if chips.is_empty() {
        return String::new();
    }
    format!(
        r#"<section class="tags pin-tags" aria-labelledby="tags-heading"><h2 id="tags-heading">{}</h2><ul>{chips}</ul></section>"#,
        label("Tags")
    )
}

// These counters are positive integers. Arabic and Russian distinguish
// additional plural forms, the other locale bundles share one/other keys.
fn counted(n: u64, one: &str, other: &str) -> String {
    let locale = locale::current().unwrap_or("en");
    let text = match (locale, n, n % 100, n % 10) {
        ("ar", 2, _, _) => label(&format!("{other} [two]")),
        ("ar", _, 3..=10, _) | ("ru", _, 0..=11 | 15.., 2..=4) => label(&format!("{other} [few]")),
        ("ar", _, 11..=99, _) => label(&format!("{other} [many]")),
        ("ru", _, 0..=10 | 12.., 1) => label(one),
        ("ru", _, _, _) => label(&format!("{other} [many]")),
        (_, 1, _, _) => label(one),
        _ => label(other),
    };
    text.replace("{count}", &n.to_string())
}

fn has_place(p: &Value) -> bool {
    ["googlePlaceId", "yelpBusinessId", "reservationUrl"]
        .iter()
        .any(|key| !field(&p["place"], key).is_empty())
}

fn music_panel(out: &mut String, song: &Value) {
    let origin = field(song, "originCountry");
    let country = if origin.is_empty() {
        field(song, "country")
    } else {
        origin
    };
    let _ = write!(
        out,
        r#"<section data-music-panel><span role="img" aria-label="{}">{}</span><div><a href="{}">#{} on {} ({})</a><div><b>Origin</b>"#,
        esc(country),
        esc(song["originFlag"]
            .as_str()
            .unwrap_or_else(|| field(song, "countryFlag"))),
        esc(&catalog::ranking_url(song)),
        song["rank"].as_u64().unwrap_or_default(),
        esc(field(song, "chartName")),
        song["year"].as_u64().unwrap_or_default()
    );
    let chip = |name: &str| {
        format!(
            r#"<a class="story-chip" href="/search?q={}">{}</a>"#,
            component(name),
            esc(name)
        )
    };
    out.push_str(&chip(country));
    let area = field(song, "originArea");
    if !area.is_empty() && area != country {
        out.push_str(&chip(area));
    }
    let genres = items(song, "genres");
    if !genres.is_empty() {
        out.push_str("<b>Genres</b>");
        for genre in genres.iter().filter_map(Value::as_str) {
            out.push_str(&chip(genre));
        }
    }
    if let Some(title) = song["album"]["title"].as_str() {
        let kind = match field(&song["album"], "kind") {
            "single" => "Single",
            "ep" => "EP",
            _ => "Album",
        };
        let _ = write!(out, "<b>{kind}</b>{}", chip(title));
    }
    let _ = write!(out, "</div><p>{}", esc(field(song, "chartAuthority")));
    if let Some(amount) = song["streamsOrUnits"].as_str() {
        let _ = write!(out, " · {}", esc(amount));
    }
    out.push_str("</p></div></section>");
}

fn compact_badges(out: &mut String, p: &Value) {
    rating(out, p);
    if let Some(n) = p["episodeCount"].as_u64().filter(|n| *n > 0) {
        let _ = write!(out, r#"<span class="card-episodes">▶ {n} episodes</span>"#);
    }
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

fn story_badges(out: &mut String, p: &Value) {
    if !has_place(p) {
        ratings(out, p, false);
    }
    if let Some(n) = p["episodeCount"].as_u64().filter(|n| *n > 0) {
        let (one, other, title) = match field(p, "episodeStatus") {
            "ongoing" => (
                "{count} episode so far",
                "{count} episodes so far",
                "Out so far; the run is still going",
            ),
            "planned" => (
                "{count} episode planned",
                "{count} episodes planned",
                "Announced for a run still to finish",
            ),
            _ => (
                "{count} episode",
                "{count} episodes",
                "The whole run, which has finished",
            ),
        };
        let _ = write!(
            out,
            r#"<span class="card-episodes" title="{}">{}<b>{}</b></span>"#,
            label(title),
            icon(r#"<path d="M6 4l14 8-14 8Z"/>"#),
            counted(n, one, other)
        );
    }
    if let Some(volume) = p["marketVolume"]
        .as_f64()
        .or_else(|| field(p, "marketVolume").parse().ok())
        .filter(|v| v.is_finite() && *v > 0.)
    {
        let mut amount = volume;
        let mut suffix = "";
        for scale in ["K", "M", "B", "T"] {
            if amount < 999.95 {
                break;
            }
            amount /= 1000.;
            suffix = scale;
        }
        let amount = (amount * 10.).round() / 10.;
        let _ = write!(
            out,
            r#"<span class="story-volume" data-stored-volume="{volume}" title="{}">{}<b>{}</b></span>"#,
            label(
                "Money traded on the prediction markets this pin cites. Polymarket reports dollars; Kalshi counts contracts, priced here at their last trade."
            ),
            icon(r#"<path d="m3 18 7-7 4 4 7-9m-7 0h7v7"/>"#),
            label("{amount} traded").replace("{amount}", &format!("${amount}{suffix}"))
        );
    }
}

fn ratings(out: &mut String, p: &Value, place: bool) {
    let mut rows = String::new();
    let mut count = 0;
    let mut sum = 0.;
    let star = icon(r#"<path d="m12 2 3 6.5 7 1-5 5 1 7-6-3.5-6 3.5 1-7-5-5 7-1Z"/>"#);
    for rating in items(p, "ratings") {
        let (Some(score), Some(max)) = (rating["score"].as_f64(), rating["scoreMax"].as_f64())
        else {
            continue;
        };
        if max <= 0. {
            continue;
        }
        let source = field(rating, "source");
        let name = source.to_ascii_lowercase();
        // Forecasts have their own source chips but aren't reviews.
        if !name.ends_with("forecast") {
            count += 1;
            sum += score / max * 100.;
        }
        let value = if max == 100.
            && matches!(
                name.as_str(),
                "rotten tomatoes" | "anilist" | "steam" | "kalshi rt forecast"
            ) {
            format!("{}%", score.round())
        } else {
            let plain = |v: f64| (v * 100.).round() / 100.;
            format!("{}/{}", plain(score), plain(max))
        };
        let url = field(rating, "url");
        let linked = safe_url(url);
        if place {
            let tag = if linked { "a" } else { "span" };
            let source = esc(source);
            let _ = write!(
                rows,
                r#"<{tag} class="place-rating" title="{source}: {value}""#
            );
            if linked {
                let _ = write!(
                    rows,
                    r#" href="{}" target="_blank" rel="noopener noreferrer nofollow""#,
                    esc(url)
                );
            }
            let _ = write!(rows, "><b>{value}</b><span>{source}</span></{tag}>");
            continue;
        }
        if linked {
            let _ = write!(
                rows,
                r#"<li><a class="story-rating" href="{}" target="_blank" rel="noopener noreferrer nofollow">"#,
                esc(url)
            );
        } else {
            rows.push_str(r#"<li><span class="story-rating">"#);
        }
        let _ = write!(rows, "{star}<span>{}</span><b>{value}</b>", esc(source));
        if linked {
            rows.push_str(&icon(r#"<path d="M13 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-7M14 3h7v7M21 3 10 14"/>"#));
            rows.push_str("</a></li>");
        } else {
            rows.push_str("</span></li>");
        }
    }
    if place {
        let hidden = if rows.is_empty() { " hidden" } else { "" };
        let _ = write!(
            out,
            r#"<section class="story-place" data-place-id="{}" aria-label="{}"{hidden}><div class="place-facts"><div class="place-scores"{hidden}>{star}{rows}</div></div></section>"#,
            id(p),
            label("This place right now")
        );
        return;
    }
    if rows.is_empty() {
        return;
    }
    let _ = write!(
        out,
        r#"<ul class="story-ratings" aria-label="{}">"#,
        label("Ratings")
    );
    if count > 1 {
        let percent = (sum / f64::from(count)).round();
        let _ = write!(
            out,
            r#"<li><a class="card-rating" href="/search?q=rating%3A%3E%3D{percent}" title="{}">{star}<b>{percent}%</b><small>{}<br>{}</small></a></li>"#,
            label("Average of {count} ratings: {average} percent")
                .replace("{count}", &count.to_string())
                .replace("{average}", &percent.to_string()),
            label("average"),
            counted(count as u64, "{count} source", "{count} sources")
        );
    }
    out.push_str(&rows);
    out.push_str("</ul>");
}

fn awards(out: &mut String, p: &Value) {
    use std::cmp::Reverse;
    let mut groups = BTreeMap::new();
    let mut nominations = 0;
    for row in items(p, "awards") {
        let nominated = match field(row, "result") {
            "won" => false,
            "nominated" => true,
            _ => continue,
        };
        let Some(year) = row["year"].as_i64() else {
            continue;
        };
        let key = (
            nominated,
            Reverse(year),
            field(row, "body"),
            field(row, "work"),
        );
        let (_, names) = groups
            .entry(key)
            .or_insert_with(|| (field(row, "sourceUrl"), Vec::new()));
        let name = field(row, "award");
        if !names.contains(&name) {
            names.push(name);
            nominations += usize::from(nominated);
        }
    }
    if groups.is_empty() {
        return;
    }
    let _ = write!(
        out,
        r#"<section class="story-awards"><h2>{}</h2>"#,
        label("Awards")
    );
    let mut wins = String::new();
    let mut nominees = String::new();
    for ((nominated, Reverse(year), body, work), (url, names)) in groups {
        let (list, mark) = if nominated {
            (&mut nominees, "🎗️")
        } else {
            (&mut wins, "🏆")
        };
        let _ = write!(list, r#"<li><span aria-hidden="true">{mark}</span><span>"#);
        if safe_url(url) {
            let _ = write!(
                list,
                r#"<a href="{}" target="_blank" rel="noopener noreferrer">{} {year} ↗</a>"#,
                esc(url),
                esc(body)
            );
        } else {
            let _ = write!(list, "{} {year}", esc(body));
        }
        let _ = write!(
            list,
            ": {} {}</span></li>",
            esc(&names.join(", ")),
            label("(for {work})").replace("{work}", &format!("<i>{}</i>", esc(work)))
        );
    }
    if !wins.is_empty() {
        let _ = write!(out, "<ul>{wins}</ul>");
    }
    if nominations > 0 {
        let heading = if wins.is_empty() {
            counted(
                nominations as u64,
                "Nominated: {count} nomination",
                "Nominated: {count} nominations",
            )
        } else {
            counted(
                nominations as u64,
                "Also nominated: {count} nomination",
                "Also nominated: {count} nominations",
            )
        };
        let _ = write!(
            out,
            "<details><summary>{heading}</summary><ul>{nominees}</ul></details>"
        );
    }
    out.push_str("</section>");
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
                r#"data-video="YouTube" data-video-id="CL1EFACsWag""#,
                r#"href="https://www.youtube.com/watch?v=CL1EFACsWag&amp;t=10s""#,
                r#"src="https://i.ytimg.com/vi/CL1EFACsWag/hqdefault.jpg""#,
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
                "https://www.youtube.com/watch?v=CL1EFACsWag&t=10s",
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
    fn story_keeps_the_location_on_the_map_and_slices_tall_artwork_only_in_detail() {
        let mut p = json!({"id":42,"title":"Infographic","categories":["Public News"],
            "latitude":10.0,"longitude":1.0,"address":"A & B","company":"Alpha",
            "sourceUrl":"https://example.org/a","media":[{"type":1,"thumbName":"/tall.jpg",
            "thumbWidth":400,"thumbHeight":1200}],"price":1499,"productName":"Laptop"});
        let html = story(&p, chrono_tz::UTC);
        assert_eq!(html.matches("data-media-band=").count(), 3);
        for needle in [
            "--band-top:-200%",
            "To timeline",
            "Open the source",
            "MSRP",
            "card-company",
            "/search?q=tag%3A%22Public%20News%22",
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("card-address"));
        let card = render(&p, chrono_tz::UTC);
        assert!(card.contains("card-address") && !card.contains("data-media-band"));
        p["latitude"] = Value::Null;
        assert!(story(&p, chrono_tz::UTC).contains("A &amp; B"));
    }

    #[test]
    fn restaurant_navigation_and_translated_titles_belong_on_the_article() {
        let mut p = json!({"id":42,"title":"Cena","originalTitle":"Dinner & drinks",
            "translatedTo":"es","categories":["Food"],"tags":[{"name":"Restaurant Opening"},{"name":"Honolulu"}],
            "address":"Estimated location: Main St, Honolulu, HI","utcCreatedDateTime":"2026-09-14T13:05:00Z"});
        let html = story(&p, chrono_tz::UTC);
        for needle in [
            r#"href="/restaurants/honolulu""#,
            "Curated restaurants",
            "Translated automatically from the original",
            "Original title: <span>Dinner &amp; drinks</span>",
            "place%3AEstimated",
            "place%3A%22Main%20St%22",
            "place%3AHonolulu",
            r#"title="Posted 09/14/2026 at 1:05 pm""#,
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        p["categories"] = json!(["Travel"]);
        assert_eq!(restaurant_region(&p), None);
        p["categories"] = json!(["Food"]);
        p["tags"] = json!([{"name":"Honolulu"}]);
        assert_eq!(restaurant_region(&p), None);
    }

    #[test]
    fn article_reserves_full_width_for_bands_and_players_without_using_poster_dimensions() {
        let mut p = json!({"id":42,"title":"Concert","company":"Stage","media":[
            {"type":3,"originalUrl":"https://youtu.be/CL1EFACsWag","thumbWidth":100,"thumbHeight":400},
            {"type":1,"thumbName":"/portrait.jpg","thumbWidth":300,"thumbHeight":600}
        ]});
        let html = story(&p, chrono_tz::UTC);
        assert!(html.contains("--media-ratio:0.500000000;--uncapped-ratio:1.777777778"));
        assert!(html.find("card-company").unwrap() < html.find("card-media").unwrap());
        assert!(!render(&p, chrono_tz::UTC).contains("--uncapped-ratio"));
        p["media"][0] =
            json!({"type":1,"thumbName":"/poster.jpg","thumbWidth":500,"thumbHeight":1500});
        let html = story(&p, chrono_tz::UTC);
        assert!(html.contains("--media-ratio:0.500000000;--uncapped-ratio:1.000000000"));
        assert!(html.find("card-company").unwrap() > html.find("card-media").unwrap());
    }

    #[test]
    fn duration_meter_uses_inclusive_project_dates_and_skips_ordinary_events() {
        let mut pin = json!({"id":1, "title":"Example", "allDay":true,
            "utcStartDateTime":"2026-03-01T00:00:00Z","utcEndDateTime":"2036-01-01T00:00:00Z"});
        assert!(!story(&pin, chrono_tz::UTC).contains("data-pin-end"));
        pin["tags"] = json!([{"name":"In Progress"}]);
        let data = json!({"analytics":{"factory":[{"profile":{"milestones":[
            {"date":"Q2 2027","label":"First <power>"},{"date":"TBD","label":"Later"}
        ]}}]}});
        let html = story_with_signals(&pin, chrono_tz::UTC, &data, "", false);
        assert!(html.contains(r#"data-pin-end="2035-12-31T00:00:00+00:00""#));
        assert!(html.contains("2027-04-01") && html.contains("First &lt;power&gt;"));
        pin["utcEndDateTime"] = json!("2026-03-02T00:00:00Z");
        assert!(!story(&pin, chrono_tz::UTC).contains("data-pin-end"));
        pin["allDay"] = json!(false);
        assert!(
            story(&pin, chrono_tz::UTC).contains(r#"data-pin-end="2026-03-02T00:00:00+00:00""#)
        );
    }

    #[test]
    fn timeline_meter_uses_first_and_last_placeable_milestones() {
        let pin = json!({"id":1, "title":"Chip", "categories":["Computing"],
            "utcStartDateTime":"2026-03-01T00:00:00Z"});
        let data = json!({"analytics":{"performance":[{"tables":[{
            "display":"timeline","columns":["Date","Milestone","Status","Source"],"stages":["Launch"],
            "rows":[["2028","Available"],["H2 2027","Unknown"],["March 2025","Announced"]]
        }]}]}});
        let html = story_with_signals(&pin, chrono_tz::UTC, &data, "", false);
        assert!(html.contains(r#"data-pin-start="2025-03-01T00:00:00+00:00""#));
        assert!(html.contains(r#"data-pin-end="2028-12-31T00:00:00+00:00""#));
        assert!(html.contains(r#"data-finish="Commercialization" data-stage="Launch""#));
    }

    #[test]
    fn legacy_date_values_do_not_add_unrecognized_badges() {
        let mut pin = json!({"id":1, "title":"Example", "dateConfidence":"exact",
            "utcStartDateTime":"2026-09-10T03:00:00Z"});
        assert!(!story(&pin, chrono_tz::UTC).contains(">exact</a>"));
        pin["dateConfidence"] = json!("unknown");
        assert!(story(&pin, chrono_tz::UTC).contains(">unverified</a>"));
    }

    #[test]
    fn article_marks_only_stated_all_day_dates_and_explains_delays() {
        let mut p = json!({"id":42,"title":"Opening","utcStartDateTime":"2026-09-14T00:00:00Z","allDay":true,
            "originalStartDate":"2026-06-14","delayReasoning":"Estimated <venue> change."});
        assert!(!story(&p, chrono_tz::UTC).contains(" - All day"));
        p["allDayStated"] = json!(true);
        let html = story(&p, chrono_tz::America::Los_Angeles);
        assert!(html.contains("09/14/2026 - All day"));
        assert!(html.contains("~3 months late") && html.contains("&lt;venue&gt;"));
        p["dateConfidence"] = json!("cancelled");
        let cancelled = story(&p, chrono_tz::UTC);
        assert!(cancelled.contains("Cancelled: no countdown"));
        assert!(!cancelled.contains("data-pin-start") && !cancelled.contains("months late"));
    }

    #[test]
    fn venue_ratings_share_a_live_panel_and_are_not_averaged() {
        let mut p = json!({"id":12,"title":"Cafe","place":{"googlePlaceId":"abc"},
            "ratings":[{"source":"MICHELIN","score":2,"scoreMax":3},{"source":"Guide","score":9,"scoreMax":10}]});
        let html = story(&p, chrono_tz::UTC);
        assert!(html.contains(r#"data-place-id="12""#));
        assert_eq!(html.matches(r#"class="place-rating""#).count(), 2);
        assert!(html.find("place-scores").unwrap() < html.find("<h1").unwrap());
        assert!(!html.contains("story-ratings") && !html.contains("card-rating"));
        p["ratings"] = Value::Null;
        assert!(story(&p, chrono_tz::UTC).contains(r#"class="place-scores" hidden"#));
        p["place"] = Value::Null;
        assert!(!story(&p, chrono_tz::UTC).contains("data-place-id"));
    }

    #[test]
    fn article_shows_review_sources_and_groups_awards_without_averaging_forecasts() {
        let p = json!({"id":12,"title":"Anime","marketVolume":"3940000","ratings":[
            {"source":"Steam","score":84,"scoreMax":100,"url":"https://example.org/steam"},
            {"source":"A & B","score":9,"scoreMax":10,"url":"javascript:bad()"},
            {"source":"Kalshi RT Forecast","score":14,"scoreMax":100}],
            "episodeCount":12,"episodeStatus":"ongoing","awards":[
            {"body":"Festival","year":2026,"work":"A < B","result":"won","award":"Best Film"},
            {"body":"Festival","year":2026,"work":"A < B","result":"won","award":"Best Score"},
            {"body":"Festival","year":2025,"work":"B","result":"nominated","award":"Director"}]});
        let html = story(&p, chrono_tz::UTC);
        for needle in [
            "87%",
            "2 sources",
            "84%",
            "14%",
            "A &amp; B",
            "https://example.org/steam",
            "12 episodes so far",
            "$3.9M traded",
            "Best Film, Best Score",
            "A &lt; B",
            "Also nominated: 1 nomination",
        ] {
            assert!(html.contains(needle), "{needle}");
        }
        assert!(!html.contains("javascript:"));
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
        assert!(pin_evidence::render(&p, chrono_tz::UTC).contains(r#"id="ref-1""#));
        assert!(
            tags(&p, &Default::default()).contains(r#"href="/search?q=tag%3A%22Test%20tag%22""#)
        );
    }

    #[test]
    fn old_photo_urls_have_public_originals_and_prepared_sizes() {
        let url =
            "https://chronopin.blob.core.windows.net/thumb/restaurant-images/sedona/photo.webp";
        let p = json!({"id":7, "title":"Dinner", "media":[{"thumbName":url},{"type":1,"originalUrl":url}]});
        let html = story(&p, chrono_tz::UTC);
        assert!(!html.contains("blob.core.windows.net"));
        assert!(
            html.contains("https://img.chronopin.com/thumb/restaurant-images/sedona/photo.webp")
        );
        assert!(html.contains("/r/v1/640/restaurant-images/sedona/photo.webp 640w"));
        assert!(prepared("https://img.chronopin.com/thumb/other/img.jpg", true).is_empty());
        for original in [
            format!("{url}?sig=example"),
            "https://example.org/thumb/other.jpg".into(),
        ] {
            assert_eq!(published_image(&original), original);
        }
    }

    #[test]
    fn article_chips_refine_search_without_duplicating_categories() {
        let p = json!({"dateConfidence":"estimated", "tags":[{"name":"Prediction Market"}, {"name":"science"}], "categories":["Economy", "Science"]});
        let chips = tags(&p, &Default::default());
        assert!(chips.contains(r#"class="reserved" href="/search?q=tag%3APredicted""#));
        assert!(chips.contains(r#"class="category" href="/search?q=tag%3AScience""#));
        assert_eq!(chips.matches("<li>").count(), 3);
        assert!(!chips.contains("Economy"));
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
