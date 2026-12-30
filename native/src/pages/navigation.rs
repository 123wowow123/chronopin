use super::{esc, locale};
use std::fmt::Write;

// The original navbar and drawer use the same 24 px line icons at two scales.
const MENU: &str = "M4 7h16M4 12h16M4 17h16";
const TIMELINE: &str = "M6 4v16M10 7h9M10 12h6M10 17h8M4.5 7h3M4.5 12h3M4.5 17h3";
const MAP: &str = "M9 4 3 6.5v13.5L9 17.5l6 2.5 6-2.5V4l-6 2.5zM9 4v13.5M15 6.5V20";
const SUN: &str = "M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4";
const USER: &str = "M16 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0M4 21a8 8 0 0 1 16 0";
const MESSAGE: &str = "M7.9 20A9 9 0 1 0 4 16.1L2 22z";
const TAG: &str = "M3 12V4h8l10 10-8 8zM8.8 7.5a1.3 1.3 0 1 1-2.6 0 1.3 1.3 0 0 1 2.6 0";
const TREND: &str = "m3 17 6-6 4 4 8-8M15 7h6v6";
const COMPASS: &str =
    "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0M16.24 7.76l-2.12 6.36-6.36 2.12 2.12-6.36z";
const BELL: &str = "M6 16V11a6 6 0 1 1 12 0v5l2 2H4zM10 20a2 2 0 0 0 4 0";
const PLUS: &str = "M12 5v14M5 12h14";
const SEARCH: &str = "M18 11a7 7 0 1 1-14 0 7 7 0 0 1 14 0m2 9-4-4";
const TOOLS: &str = "M4 7h10M18 7h2M4 17h2M10 17h10M14 5v4M6 15v4";

fn icon(path: &str) -> String {
    format!(
        r#"<svg class="nav-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="{path}"/></svg>"#
    )
}

// The translated catalogue uses the shorter labels of the other account pages.
fn text(english: &str, key: &str) -> String {
    match locale::current() {
        Some(lang) if lang != "en" => esc(locale::label(lang, key)),
        _ => esc(english),
    }
}

fn rows(items: &[(&str, &str, &str)]) -> String {
    let mut html = String::new();
    for &(url, label, symbol) in items {
        let _ = write!(
            html,
            r#"<a class="nav-row" href="{url}">{}{}</a>"#,
            icon(symbol),
            text(label, label)
        );
    }
    html
}

fn views() -> String {
    format!(
        r#"<div data-view-switch><a data-view="timeline" href="/">{}{}</a><a data-view="map" href="/map">{}{}</a></div>"#,
        icon(TIMELINE),
        text("Timeline", "Timeline"),
        icon(MAP),
        text("Map", "Map")
    )
}

fn weather() -> String {
    format!(
        r#"<details class="nav-weather"><summary aria-label="{label}" title="{label}">{sun}<span>{label}</span></summary>
<div class="nav-weather-body"><strong>{label}</strong><output aria-live="polite"></output>
<button type="button" data-locate-weather>Use my location</button>
<button type="button" data-open-menu aria-haspopup="dialog" aria-controls="site-menu" aria-expanded="false">Menu</button></div></details>"#,
        label = text("Local weather", "Weather"),
        sun = icon(SUN)
    )
}

fn account() -> String {
    let profile = rows(&[
        ("/profile/preferences", "Preferences", TOOLS),
        ("/profile/search-alerts", "Search alerts", SEARCH),
        ("/notifications", "Notifications", BELL),
        ("/messages", "Messages", MESSAGE),
        ("/listings", "My listings", TAG),
    ]);
    format!(
        r#"<div class="nav-group" data-member><h2>You</h2>{profile}
<a class="nav-row" href="/admin/views" data-admin hidden>{shield}{admin}</a>
<a class="nav-row" href="/logout">{logout}{signout}</a></div>"#,
        shield = icon("M12 3 4 6v6c0 4.5 3.4 8.2 8 9 4.6-.8 8-4.5 8-9V6z"),
        admin = text("Admin", "Administration"),
        logout = icon("M9 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h3M14 7l5 5-5 5M19 12H9"),
        signout = text("Log out", "Sign out"),
    )
}

fn drawer(languages: &str, action: &str, member: bool) -> String {
    let topics = rows(&[
        (
            "/people",
            "People",
            "M12.5 8a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0M2.5 20a6.5 6.5 0 0 1 13 0M16 4.6a3.5 3.5 0 0 1 0 6.8M18 14.2a6.5 6.5 0 0 1 3.5 5.8",
        ),
        ("/forecasts", "Forecasts", TREND),
        ("/trades", "Trades", TREND),
    ]);
    let curated = rows(&[
        ("/restaurants", "Restaurants", MAP),
        (
            "/travel",
            "Travel",
            "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18",
        ),
        ("/activities", "Activities", COMPASS),
        (
            "/products",
            "Products",
            "M3 4h2l2.5 11h10L20 7H6.2M8 19h1M16 19h1",
        ),
        (
            "/cars",
            "Cars",
            "M5 17H3v-5l2-5h14l2 5v5h-2M5 12h14M9 17h6M9 17a2 2 0 1 1-4 0 2 2 0 0 1 4 0M19 17a2 2 0 1 1-4 0 2 2 0 0 1 4 0",
        ),
        ("/construction", "Construction", COMPASS),
        (
            "/music",
            "Music",
            "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0M21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
        ),
    ]);
    let more = rows(&[
        ("/map?show=market", "Marketplace", TAG),
        ("/tags", "All tags", TAG),
        (
            "/companies",
            "All companies",
            "M4 21V4h11v17M15 9h5v12M2 21h20M8 8h3M8 12h3M8 16h3",
        ),
        ("/on-this-day", "On this day", TIMELINE),
        ("/predictions", "Predictions", TREND),
        ("/search-guide", "Search guide", SEARCH),
    ]);
    let (profile, watched, personal) = if member {
        (
            format!(
                r#"<a class="nav-row nav-profile" href="/profile" data-member><span class="nav-avatar">{}</span><span data-username>{}</span></a>"#,
                icon(USER),
                text("My profile", "My profile")
            ),
            format!(
                r#"<a class="nav-row" href="/search?f=watch" data-member data-watched role="switch" aria-checked="false">{}{}<span aria-hidden="true"></span></a>"#,
                icon(
                    "M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0"
                ),
                text("Watched pins only", "Watched pins")
            ),
            account(),
        )
    } else {
        Default::default()
    };
    format!(
        r#"<dialog class="menu" id="site-menu" aria-label="Menu">
<div class="nav-drawer-head"><button type="button" class="nav-menu-trigger" aria-label="{close}" data-close-menu autofocus>{menu}</button><a class="brand" href="/">Chronopin</a></div>
{profile}<div class="nav-drawer-action">{action}</div>
<nav aria-label="Main">
<div class="nav-group nav-browse"><h2>Browse</h2>{views}{watched}</div>
<div data-drawer-panels></div>
{personal}
<div class="nav-group nav-drawer-weather">{weather}</div>
<div class="nav-group">{topics}</div>
<div class="nav-group"><h2>Curated</h2>{curated}</div>
<div class="nav-group">{more}</div>
<div class="nav-group nav-preferences">{languages}<button type="button" id="theme">Change theme</button></div>
</nav></dialog>"#,
        close = text("Close menu", "Menu"),
        menu = icon(MENU),
        views = views(),
        weather = weather()
    )
}

/// The page renderer already escaped the query. Keep private account fields out
/// of the markup, even when the request carries a session cookie.
pub(super) fn header(query: &str, languages: &str, bell: &str) -> String {
    let member = !bell.is_empty();
    let login = format!(
        r#"<a href="/login" class="nav-action" data-login>{}</a>"#,
        text("Log in", "Sign in")
    );
    let (action, tools, trigger) = if member {
        (
            format!(
                r#"<a href="/create" class="nav-action nav-create" data-member data-login-label="{login_label}">{}{}</a>"#,
                icon(PLUS),
                text("Create", "Create"),
                login_label = text("Log in", "Sign in"),
            ),
            format!(
                r#"<a data-member class="nav-messages" href="/messages" aria-label="Messages">{message}</a>{bell}
<button type="button" data-member class="nav-account" data-open-menu aria-haspopup="dialog" aria-controls="site-menu" aria-expanded="false">
<span class="nav-avatar">{user}</span><span data-username>{label}</span>{down}</button>"#,
                message = icon(MESSAGE),
                user = icon(USER),
                label = text("Account", "Account"),
                down = icon("m6 9 6 6 6-6")
            ),
            format!(r#"<span class="nav-avatar">{}</span>"#, icon(USER)),
        )
    } else {
        (format!("{}{login}", weather()), String::new(), icon(MENU))
    };
    let drawer = drawer(languages, if member { &action } else { &login }, member);
    format!(
        r#"<header data-navbar>
<button type="button" class="nav-menu-trigger" aria-label="{open}" data-open-menu aria-haspopup="dialog" aria-controls="site-menu" aria-expanded="false">{trigger}</button>
<a href="/" class="brand" aria-label="Chronopin"><img width="28" height="28" src="/assets/logo.svg" alt=""><b>Chronopin</b></a>
<div data-search-slot><form action="/search" role="search" dir="ltr">
<button type="submit" aria-label="Search">{search}</button>
<input id="site-search" name="q" type="search" maxlength="500" autocomplete="off" placeholder="Search" aria-label="Search pins" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="search-suggestions" value="{query}">
<button type="button" aria-label="Clear" data-clear-search hidden>{clear}</button>
<ul id="search-suggestions" role="listbox" aria-label="Search pins" hidden></ul></form></div>
<nav aria-label="Main">{views}{action}</nav>{tools}
</header>{drawer}"#,
        open = text("Open menu", "Menu"),
        search = icon(SEARCH),
        clear = icon("M6 6l12 12M18 6 6 18"),
        views = views()
    )
}

pub(super) fn footer(year: &str) -> String {
    format!(
        r#"<footer data-site-footer><nav aria-label="Chronopin"><span>© {year} Chronopin</span>
<a href="/forecasts">Forecasts</a><a href="/predictions">Predictions</a><a href="/construction">Construction</a><a href="/tags">All tags</a><a href="/companies">All companies</a>
<a href="/about">About</a><a href="/privacy">Privacy policy</a><a href="/terms">Terms of use</a><a href="/contact">Contact</a><a href="/search-guide">Search guide</a><a href="/embed">{embed}</a>
<a href="/advertise">Advertise</a><a href="/premium">Premium</a><a href="/heavy-use">Heavy use</a>
<button type="button" data-open-menu aria-haspopup="dialog" aria-controls="site-menu" aria-expanded="false">Menu</button>
</nav></footer>"#,
        embed = text("Embed widget", "Embed")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_has_one_search_and_menu_on_both_screen_sizes() {
        let query = esc(r#""><script>alert(0)</script>"#);
        let html = header(&query, &locale::selector(), "");
        assert!(html.contains(&format!(r#"value="{query}""#)));
        assert!(!html.contains("<script>"));
        assert_eq!(html.matches("data-view-switch").count(), 2);
        assert_eq!(html.matches(r#"href="/login""#).count(), 2);
        for id in [
            "site-menu",
            "site-search",
            "search-suggestions",
            "locale",
            "theme",
        ] {
            assert_eq!(html.matches(&format!(r#"id="{id}""#)).count(), 1, "{id}");
        }
        assert!(html.contains("data-drawer-panels"));
        assert!(!html.contains("data-member"));
        assert!(!html.contains("/logout"));
    }

    #[test]
    fn account_actions_share_the_single_authenticated_bell() {
        let html = header("", "", super::super::notices::bell(true));
        assert_eq!(html.matches(r#"id="inbox""#).count(), 1);
        assert_eq!(html.matches(r#"href="/create""#).count(), 2);
        for url in [
            "/profile",
            "/profile/preferences",
            "/search?f=watch",
            "/messages",
            "/notifications",
            "/logout",
        ] {
            assert!(html.contains(&format!(r#"href="{url}""#)), "{url}");
        }
    }

    #[test]
    fn footer_exposes_topic_hubs_and_site_policies_without_scripting() {
        let html = footer("2026");
        assert!(html.contains("© 2026 Chronopin"));
        for url in [
            "/forecasts",
            "/predictions",
            "/construction",
            "/tags",
            "/companies",
            "/privacy",
            "/terms",
            "/about",
            "/embed",
            "/contact",
            "/search-guide",
            "/advertise",
            "/heavy-use",
            "/premium",
        ] {
            assert!(html.contains(&format!(r#"href="{url}""#)), "{url}");
        }
    }
}
