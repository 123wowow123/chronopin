// Locale prefixes are explicit. Only HTML routes use them. Prefixes never
// select a privileged endpoint or alter a session.
use super::*;
use axum::{
    extract::Request,
    middleware::{Next, from_fn},
};
use regex::{Captures, Regex};
use std::sync::LazyLock;

pub(super) const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("ja", "日本語"),
    ("zh", "中文"),
    ("ko", "한국어"),
    ("hi", "हिन्दी"),
    ("ar", "العربية"),
    ("th", "ไทย"),
    ("it", "Italiano"),
    ("ru", "Русский"),
    ("pt", "Português"),
    ("ms", "Bahasa Melayu"),
    ("vi", "Tiếng Việt"),
    ("id", "Bahasa Indonesia"),
];
static LABELS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/labels.json")).expect("locale labels")
});
tokio::task_local! {static LANGUAGE:&'static str;}
pub(super) fn current() -> Option<&'static str> {
    LANGUAGE.try_with(|s| *s).ok()
}
pub(super) fn routes(pages: Router<App>) -> Router<App> {
    let mut all = pages.clone();
    for &(lang, _) in LANGUAGES {
        let tagged = pages
            .clone()
            .route_layer(from_fn(move |req: Request, next: Next| {
                dispatch(lang, req, next)
            }));
        // Axum nests the root at /es but internal links and GET forms use /es/.
        all = all.nest(&format!("/{lang}"), tagged).route(
            &format!("/{lang}/"),
            get(home).layer(from_fn(move |req: Request, next: Next| {
                dispatch(lang, req, next)
            })),
        );
    }
    all
}
async fn dispatch(lang: &'static str, mut req: Request, next: Next) -> Response {
    let uri = req.uri().clone();
    let path = uri.path();
    if path.starts_with("/assets/")
        || path.starts_with("/api/")
        || path.starts_with("/embed/")
        || path == "/favicon.ico"
    {
        return MISSING.into_response();
    }
    req.extensions_mut().insert(OriginalUri(uri));
    let mut response = LANGUAGE.scope(lang, next.run(req)).await;
    response.headers_mut().insert(
        header::CONTENT_LANGUAGE,
        header::HeaderValue::from_static(lang),
    );
    if let Some(location) = response
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        && location.starts_with('/')
        && !location.starts_with("//")
        && let Ok(value) = format!("/{lang}{location}").parse()
    {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response
}
pub(super) fn label<'a>(lang: &str, key: &'a str) -> &'a str {
    LABELS[lang][key].as_str().unwrap_or(key)
}
pub(super) fn script_labels(body: &str) -> String {
    let Some(lang) = current().filter(|s| *s != "en") else {
        return String::new();
    };
    let mut keys = vec![
        "Saved.",
        "Saving…",
        "Premium: follow traders' portfolio moves",
        "Copy link",
        "Copy",
        "Share address",
        "Email",
        "Message",
        "Copied",
        "Report",
        "Cancel",
        "Spam",
        "More actions",
        "Pin actions",
        "Messages",
        "No messages yet.",
        "Unread",
        "People",
        "No one found",
        "No unread chats",
        "No chats about listings yet",
        "No chats yet. Search for someone to start one.",
        "Buys",
        "Sells",
        "See more",
        "Notable trades",
        "Today",
        "Yesterday",
        "Earlier",
        "Notifications unavailable.",
        "Thread",
        "Turn off",
        "None",
        "Alert me",
        "Save",
        "Premium",
        "Turn on notifications",
        "Turn off notifications",
        "points",
        "Try again",
        "Loading…",
        "Close",
        "Weather",
        "Map",
        "Forecasts",
        "Source",
        "Image",
        "Link",
        "Remove",
        "Follow",
        "Unfollow",
        "Block",
        "Unblock",
        "Share",
    ];
    if body.contains("/assets/map-tools.js") {
        keys.extend([
            "Start",
            "Finish",
            "Compare",
            "Before",
            "After",
            "Clear",
            "Estimated",
            "Measure distance",
            "Finish measuring",
            "Undo point",
            "My location",
            "Elevation",
            "Search pins",
            "Search listings",
            "points",
            "Finish drawing",
            "Draw track",
            "Image URL",
            "Undo",
            "Redo",
            "Uploading image…",
            "Save",
            "Remove link",
        ]);
    }
    let words = keys
        .into_iter()
        .filter_map(|key| LABELS[lang][key].as_str().map(|value| (key, value)))
        .collect::<BTreeMap<_, _>>();
    let json = serde_json::to_string(&words).expect("static labels");
    format!(r#"<meta name="client-labels" content="{}">"#, esc(&json))
}
pub(super) fn selector() -> String {
    let lang = current().unwrap_or("en");
    let mut out = format!(
        r#"<label>{}<select id="locale">"#,
        esc(label(lang, "Language"))
    );
    for &(code, name) in LANGUAGES {
        let selected = if lang == code { " selected" } else { "" };
        let _ = write!(out, r#"<option value="{code}"{selected}>{name}</option>"#);
    }
    out.push_str("</select></label>");
    out
}

fn localize(lang: &str, html: &str) -> String {
    static LINKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#" (href|action)="(/[^"]*)""#).unwrap());
    // Only translate explicitly valued options to avoid changing submitted values.
    static TEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<(?:(?:button|label|summary|legend|a|h1|h2|th|dt|strong data-new)(?: [^>]*)?|option value="[^"]*"(?: [^>]*)?|span class="(?:notice-type|axis)"|input type="checkbox"[^>]*)>( ?)([A-Za-z][A-Za-z ,?&./…'\-]{1,75}?)( ?)<"#).unwrap()
    });
    static ATTR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(aria-label|placeholder)="([A-Za-z][A-Za-z ,?&./\-]{1,62})""#).unwrap()
    });
    let links = LINKS.replace_all(html, |c: &Captures| {
        let path = &c[2];
        if path.starts_with("//")
            || [
                "/api/",
                "/auth/",
                "/assets/",
                "/embed/",
                "/logout",
                "/favicon",
                "/manifest.webmanifest",
                "/apple-touch-icon.png",
            ]
            .iter()
            .any(|prefix| path.starts_with(prefix))
        {
            c[0].to_owned()
        } else {
            format!(r#" {}="/{lang}{path}""#, &c[1])
        }
    });
    let text = TEXT.replace_all(&links, |c: &Captures| {
        let key = &c[2];
        let translated = label(lang, key);
        if translated == key {
            c[0].to_owned()
        } else {
            let start = c.get(2).unwrap().start() - c.get(0).unwrap().start();
            let mut result = c[0].to_owned();
            result.replace_range(start..start + key.len(), &esc(translated));
            result
        }
    });
    let attrs = ATTR.replace_all(&text, |c: &Captures| {
        format!(r#"{}="{}""#, &c[1], esc(label(lang, &c[2])))
    });
    let root = if lang == "ar" {
        r#"<html lang="ar" dir="rtl">"#.into()
    } else {
        format!(r#"<html lang="{lang}">"#)
    };
    attrs.replacen(r#"<html lang="en">"#, &root, 1)
}
pub(super) fn render(html: String) -> Html<String> {
    match current() {
        Some(lang) => Html(localize(lang, &html)),
        None => Html(html),
    }
}
pub(super) fn title(input: &str) -> String {
    let Some(lang) = current() else {
        return esc(input);
    };
    if input.starts_with("Chronopin: upcoming release dates") {
        esc(label(lang, "Home"))
    } else {
        esc(label(lang, input))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_and_internal_navigation() {
        for &(lang, _) in &LANGUAGES[1..] {
            assert!(LABELS[lang].as_object().unwrap().len() >= 310);
            for key in [
                "Timeline",
                "Marketplace",
                "My profile",
                "Music",
                "Cars",
                "Travel",
                "Create",
                "About",
                "Advertise",
                "Mark all as read",
                "Load chart",
                "Draw track",
                "Follow back",
                "Search guide",
            ] {
                assert!(LABELS[lang][key].is_string(), "{lang} {key}");
            }
        }
        let controls = localize(
            "es",
            r#"<label><input type="checkbox" value="watch"> Watching</label><select><option>Map</option><option value="Map" selected>Map</option></select><label>From <input></label><span class="axis">Service</span><span>Service</span>"#,
        );
        assert!(!controls.contains(" Watching</label>"));
        assert!(
            controls.contains(r#"<option>Map</option><option value="Map" selected>Mapa</option>"#)
        );
        assert!(controls.contains("Desde <input>"));
        assert!(controls.contains("Servicio</span><span>Service"));
        let es = localize(
            "es",
            r#"<html lang="en"><a href="/map">Map</a><form action="/api/users"></form><a href="//other.example">External</a><script src="/assets/timeline.js"></script>"#,
        );
        assert!(es.contains(r#"href="/es/map">Mapa"#));
        assert!(es.contains(r#"action="/api/users""#));
        assert!(es.contains(r#"href="//other.example""#));
        assert!(es.contains(r#"src="/assets/timeline.js""#));
        assert!(localize("ar", r#"<html lang="en">"#).contains(r#"dir="rtl""#));
    }
}
