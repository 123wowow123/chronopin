use super::*;

// These paths already contain the encoded, canonical slug from the topic
// router (or a numeric thread id). Calendar feeds never use locale prefixes.
pub(super) fn menu(origin: &str, path: &str) -> String {
    let Some((kind, slug)) = path.strip_prefix('/').and_then(|p| p.split_once('/')) else {
        return String::new();
    };
    if !matches!(kind, "tag" | "person" | "company" | "thread")
        || slug.is_empty()
        || slug.contains(['/', '?', '#'])
    {
        return String::new();
    }
    let feed = format!("{}/api/calendar{path}.ics", origin.trim_end_matches('/'));
    let Some((_, authority)) = feed.split_once("://") else {
        return String::new();
    };
    let google = component(&format!("webcal://{authority}"));
    let lang = locale::current().unwrap_or("en");
    let t = |text| esc(locale::label(lang, text));
    format!(
        r#"<details class="calendar-subscribe">
<summary aria-haspopup="menu" aria-label="{subscribe}" title="{subscribe}">
<svg class="nav-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="16" rx="2"/><path d="M3 10h18M7 3v4m10-4v4"/></svg><span>{subscribe}</span></summary>
<div role="menu" aria-label="{subscribe}">
<a role="menuitem" target="_blank" rel="noopener noreferrer" href="https://calendar.google.com/calendar/r?cid={google}"><b>{add}</b><small>{hint}</small></a>
<button role="menuitem" type="button" data-calendar-copy="{feed}" data-copied="{copied}"><b aria-live="polite">{copy}</b><small>{help}</small></button>
<input type="url" readonly aria-label="{copy}" hidden value="{feed}">
</div></details>"#,
        subscribe = t("Subscribe to calendar"),
        add = t("Add to Google Calendar"),
        hint = t("Opens Google Calendar and adds the feed"),
        copy = t("Copy feed URL"),
        help = t("For Apple Calendar, Outlook and others"),
        copied = t("Copied"),
        feed = esc(&feed)
    )
}

#[test]
fn links_encode_the_feed_once_per_url() {
    let html = menu("https://example.org/", "/person/l%C3%A9a");
    assert!(
        html.contains("webcal%3A%2F%2Fexample.org%2Fapi%2Fcalendar%2Fperson%2Fl%25C3%25A9a.ics")
    );
    assert!(
        html.contains(
            r#"data-calendar-copy="https://example.org/api/calendar/person/l%C3%A9a.ics""#
        )
    );
    assert!(menu("https://example.org", "/thread/17").contains("/thread/17.ics"));
    assert!(menu("https://example.org", "/company/page-works/example").is_empty());
    assert!(menu("https://example.org", "/search").is_empty());
}
