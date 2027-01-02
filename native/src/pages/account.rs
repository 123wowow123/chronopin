use super::*;
use crate::db_error;

pub(super) async fn defaults(app: &App, id: i32, p: &mut Params) -> Result<bool> {
    let db = app.db().await?;
    let row=db.query_opt(r#"SELECT "localePreference"::text,"defaultFilterSpanPreference"::text,coalesce("showCardStockPrices",true) FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?;
    if let Some(row) = row {
        if let Some(locale) = row.get::<_, Option<String>>(0) {
            p.entry("lang".into()).or_insert(locale);
        }
        if !["created_since", "pin", "around", "from_date_time"]
            .iter()
            .any(|k| p.contains_key(*k))
            && let Some(span) = row.get::<_, Option<String>>(1)
            && timeline::cutoff(
                &Params::from([("created_within".into(), span.clone())]),
                Utc::now(),
            )
            .is_ok()
        {
            p.entry("created_within".into()).or_insert(span);
        }
        return Ok(row.get(2));
    }
    Ok(true)
}

pub(super) const BACK_TO_MENU: &str = r#"<button type="button" data-open-menu aria-haspopup="dialog" aria-controls="site-menu" aria-expanded="false" aria-label="Menu"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 12H4m7-7-7 7 7 7"/></svg></button>"#;

pub(super) fn tabs(path: &str) -> String {
    let current = match path {
        "/profile/following" | "/profile/search-alerts" => "/profile/notifications",
        _ => path,
    };
    let mut links = String::new();
    let english = locale::current().unwrap_or("en") == "en";
    for (url, label) in [
        ("/profile", if english { "Profile" } else { "My profile" }),
        ("/profile/notifications", "Notifications"),
        ("/profile/blocked", "Blocked"),
        ("/profile/preferences", "Preferences"),
        ("/profile/ads", if english { "Ads" } else { "My ads" }),
        ("/profile/password", "Password"),
    ] {
        let selected = if url == current {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(links, r#"<a href="{url}"{selected}>{label}</a>"#);
    }
    let mut out = format!(
        r#"<nav class="profile-tabs" aria-label="My profile">{BACK_TO_MENU}<div class="profile-sections">{links}</div></nav>"#
    );
    if current == "/profile/notifications" {
        out.push_str(r#"<nav class="profile-links" aria-label="Notifications">"#);
        for (url, label) in [
            ("/profile/notifications", "Settings"),
            ("/profile/following", "Following"),
            ("/profile/search-alerts", "Search alerts"),
            ("/notifications", "All notifications"),
        ] {
            let selected = if url == path {
                r#" aria-current="location""#
            } else {
                ""
            };
            let _ = write!(out, r#"<a href="{url}"{selected}>{label}</a>"#);
        }
        out.push_str("</nav>");
    }
    out
}

pub(super) async fn settings(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Result<Response> {
    let id = crate::auth::viewer(&app, &headers).await?;
    if id <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let (title, body) = if uri.path() == "/profile/password" {
        let db = app.db().await?;
        let row=db.query_opt(r#"SELECT password IS NOT NULL AND salt IS NOT NULL FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
        let content = if row.get::<_, bool>(0) {
            password(id)
        } else {
            r#"<div class="profile-panel"><h2>Sign-in provider</h2><p>This account has no Chronopin password. To change how you sign in, use your provider’s account settings.</p></div>"#.to_owned()
        };
        ("Change password", content)
    } else if uri.path() == "/profile/notifications" {
        let db = app.db().await?;
        let row = db
            .query_opt(
                r#"SELECT coalesce(u."remindBeforeStart",false),coalesce(d.enabled,false)
          FROM "User" u LEFT JOIN "DigestSubscription" d ON d."userId"=u.id
          WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL"#,
                &[&id],
            )
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?;
        let mut body = notification_controls(id, row.get(0), row.get(1));
        match db.query(WATCHES, &[&id]).await {
            Ok(rows) => watch_list(&mut body, &rows),
            Err(error) => {
                let _ = db_error(error);
                body.push_str(r#"<p>Couldn’t load your watch list. <a href="/profile/notifications">Try again</a></p>"#);
            }
        }
        ("Notifications", body)
    } else {
        let db = app.db().await?;
        let row = db
            .query_opt(
                r#"SELECT row_to_json(p) FROM (
          SELECT u."defaultFilterSpanPreference",u."themePreference",u."localePreference",
            u."showCardStockPrices",u."locationLatitude",u."locationLongitude",
            u."locationName",u."locationFromDevice",to_char(b."birthTime",'HH24:MI') AS "birthTime",
            b."birthPlaceName",b."birthLatitude",b."birthLongitude"
          FROM "User" u LEFT JOIN "UserBirth" b ON b."userId"=u.id
          WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL) p"#,
                &[&id],
            )
            .await
            .map_err(db_error)?
            .ok_or(MISSING)?;
        ("Preferences", preferences(id, &row.get::<_, Value>(0)))
    };
    let intro = match uri.path() {
        "/profile/password" if body.contains("data-settings") => {
            "Enter your current password, then choose a new one."
        }
        "/profile/password" => "",
        "/profile/notifications" => "",
        _ => "How Chronopin looks, and how the timeline opens for you.",
    };
    let nav = tabs(uri.path());
    let html = format!(
        r#"<section class="profile-page">{nav}<h1 class="profile-heading">{title}</h1><p class="profile-intro">{intro}</p><noscript>Enable JavaScript to save changes.</noscript>{body}</section>"#
    );
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        doc(title, "", &html),
    )
        .into_response())
}

// Use the same connected thread as the watch endpoint. A pin covered by
// a thread should not also offer an independent stop-watching action.
const WATCHES: &str = r#"WITH RECURSIVE members AS (
  SELECT p.id,p."parentId" FROM "ThreadWatch" w JOIN "Pin" p ON w."pinId"=p.id
  WHERE w."userId"=$1 AND p."utcDeletedDateTime" IS NULL
  UNION
  SELECT p.id,p."parentId" FROM members m JOIN "Pin" p ON p.id=m."parentId" OR p."parentId"=m.id
  WHERE p."utcDeletedDateTime" IS NULL
)
SELECT 'thread',p.id,p.title::text,'' FROM "ThreadWatch" w JOIN "Pin" p ON w."pinId"=p.id
WHERE w."userId"=$1 AND p."utcDeletedDateTime" IS NULL
UNION ALL
SELECT 'pin',p.id,p.title::text,'' FROM "Favorite" f JOIN "Pin" p ON f."pinId"=p.id
WHERE f."userId"=$1 AND f."utcDeletedDateTime" IS NULL AND p."utcDeletedDateTime" IS NULL
AND NOT EXISTS (SELECT FROM members WHERE id=p.id)
UNION ALL
SELECT 'person',p.id,p.name::text,p.slug::text FROM "PersonTradeWatch" w JOIN "Person" p ON w."personId"=p.id
WHERE w."userId"=$1 AND w."utcDeletedDateTime" IS NULL
UNION ALL
SELECT 'all',0,'All notable trades','' FROM "PersonTradeWatchAll" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL
ORDER BY 1,2 DESC"#;

fn watch_list(out: &mut String, rows: &[tokio_postgres::Row]) {
    out.push_str(r#"<div class="profile-grid watch-settings"><section class="profile-panel"><h2>Watched pins and threads</h2>"#);
    for trades in [false, true] {
        if trades {
            out.push_str(r#"<section class="profile-panel"><h2>Notable trades</h2>"#);
        }
        let mut empty = true;
        for row in rows {
            let kind: &str = row.get(0);
            if trades != matches!(kind, "all" | "person") {
                continue;
            }
            empty = false;
            let id: i32 = row.get(1);
            let title = esc(row.get(2));
            let (url, api) = match kind {
                "all" => ("/trades".to_owned(), "/api/people/trade-watch".to_owned()),
                "person" => (
                    format!("/person/{}", component(row.get(3))),
                    format!("/api/people/{id}/trade-watch"),
                ),
                "thread" => (format!("/pin/{id}"), format!("/api/pins/{id}/thread-watch")),
                _ => (format!("/pin/{id}"), format!("/api/pins/{id}/favorite")),
            };
            let prefix = if kind == "thread" { "Thread · " } else { "" };
            let _ = write!(
                out,
                r#"<form action="{api}" method="post" data-request="stop-watch" data-method="DELETE"><a href="{url}">{prefix}{title}</a><button disabled>Stop watching</button><span role="status"></span></form>"#
            );
        }
        if empty {
            out.push_str(if trades {
                r#"<p>Choose people to watch in <a href="/trades">Notable trades</a>.</p>"#
            } else {
                r#"<p>Use the eye on a pin or thread to watch it.</p>"#
            });
        }
        out.push_str("</section>");
    }
    out.push_str(r#"</div><script defer src="/assets/forms.js"></script>"#);
}

pub(super) fn notification_controls(id: i32, remind: bool, digest: bool) -> String {
    let reminder = if remind { " checked" } else { "" };
    let weekly = if digest { " checked" } else { "" };
    format!(
        r#"<div data-alert-settings><div data-push hidden></div>
    <form method="post" action="/api/users/{id}/preferences" data-settings="notifications" class="profile-panel">
    <label class="profile-choice"><input type="checkbox" role="switch" name="remindBeforeStart"{reminder}>Remind me before watched events start</label>
    <label class="profile-choice"><input type="checkbox" role="switch" name="weeklyDigest"{weekly}>Email me a weekly digest</label>
    <button disabled>Save notifications</button><p role="status"></p></form>
    <div class="profile-grid"><div class="profile-panel"><h2>Your tickers</h2><ul data-ticker-list></ul>
    <form data-ticker-form method="post"><label>Add my ticker<input name="tickers" required maxlength="240" placeholder="MSFT, AAPL" autocomplete="off"></label>
    <button disabled>Add</button><span role="status"></span></form>
    </div><div class="profile-panel"><h2>Price and odds alerts</h2><p>Use Alert me on a stock or prediction market to track changes.</p><div data-move-list=""></div></div></div></div>
    <script defer src="/assets/alerts.js"></script>"#
    )
}

fn password(id: i32) -> String {
    format!(
        r#"<form method="post" action="/api/users/{id}/password" data-settings="password" class="profile-panel"><div class="profile-password">
        <label>Current password<input name="oldPassword" type="password" required autocomplete="current-password"></label>
        <div><label>New password<input name="newPassword" type="password" minlength="3" maxlength="256" required autocomplete="new-password" aria-describedby="password-hint"></label>
        <div id="password-hint" aria-live="polite"><span>Use 3 or more characters.</span><div hidden data-strength><i></i></div></div></div>
        <label>Confirm new password<input name="confirm" type="password" required maxlength="256" autocomplete="new-password"></label>
        </div><button disabled>Change password</button><p role="status"></p></form>"#
    )
}

fn options(value: &str, choices: &[(&str, &str)]) -> String {
    choices
        .iter()
        .map(|(v, label)| {
            let selected = if value == *v { " selected" } else { "" };
            format!(r#"<option value="{v}"{selected}>{label}</option>"#)
        })
        .collect()
}
fn preferences(id: i32, p: &Value) -> String {
    let theme = options(
        field(p, "themePreference"),
        &[
            ("", "Default"),
            ("system", "System"),
            ("dark", "Dark"),
            ("light", "Light"),
            ("cream", "Cream"),
        ],
    );
    let locale = options(
        field(p, "localePreference"),
        &[
            ("", "Default"),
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
        ],
    );
    let saved = field(p, "defaultFilterSpanPreference");
    let spans = [
        ("", "All dates"),
        ("12h", "12 hours"),
        ("1d", "1 day"),
        ("3d", "3 days"),
        ("5d", "5 days"),
        ("1w", "1 week"),
        ("1mo", "1 month"),
        ("3mo", "3 months"),
        ("6mo", "6 months"),
        ("1y", "1 year"),
    ];
    let mut span = options(saved, &spans);
    if !spans.iter().any(|(value, _)| *value == saved) {
        let saved = esc(saved);
        let _ = write!(span, r#"<option value="{saved}" selected>{saved}</option>"#);
    }
    let stocks = if p["showCardStockPrices"] == true {
        " checked"
    } else {
        ""
    };
    let time = esc(field(p, "birthTime"));
    let location = market::place_picker(p, "Search for a location", "default-places", false);
    let birthplace = market::place_picker(
        &json!({"locationName":p["birthPlaceName"],"locationLatitude":p["birthLatitude"],"locationLongitude":p["birthLongitude"]}),
        "Search for your birthplace",
        "birth-places",
        false,
    );
    let device = if p["locationFromDevice"] == true {
        " checked"
    } else {
        ""
    };
    format!(
        r#"<div class="profile-grid"><form method="post" action="/api/users/{id}/preferences" data-settings="preferences" class="profile-panel"><h2>Display and timeline</h2>
        <label>Theme<select name="themePreference">{theme}</select></label>
        <label>Pin language<select name="localePreference">{locale}</select></label>
        <label>Show pins refreshed within<select name="defaultFilterSpanPreference">{span}</select></label>
        <label class="profile-choice"><input type="checkbox" role="switch" name="showCardStockPrices"{stocks}>Show stock prices on cards</label><button disabled>Save preferences</button><p role="status"></p></form>
        <form method="post" action="/api/users/{id}/preferences" data-settings="location" class="profile-panel"><h2>Location</h2>
        {location}
        <label class="profile-choice"><input type="checkbox" role="switch" name="locationFromDevice"{device}> Allow updates from this device</label>
        <button disabled>Save location</button><p role="status"></p></form>
        <form class="profile-panel" data-request="birth" data-method="PUT" action="/api/users/me/birth" method="post">
        <h2>Birth time and place</h2><p>Optional details for your <a href="/horoscope">horoscope</a>.</p>
        <label>Local time of birth<input type="time" name="time" value="{time}"></label>
        {birthplace}
        <button disabled>Save birth details</button><p role="status"></p></form></div><script defer src="/assets/forms.js"></script>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_tabs_mark_the_current_page_and_group_alerts() {
        for path in [
            "/profile",
            "/profile/ads",
            "/profile/password",
            "/profile/preferences",
            "/profile/blocked",
            "/profile/notifications",
        ] {
            let html = tabs(path);
            assert_eq!(html.matches(r#"aria-current="page""#).count(), 1);
            assert!(html.contains(&format!(r#"href="{path}" aria-current="page""#)));
            assert!(html.contains("data-open-menu"));
        }
        let nested = tabs("/profile/following");
        assert!(nested.contains(r#"href="/profile/notifications" aria-current="page""#));
        assert!(nested.contains(r#"href="/profile/following" aria-current="location""#));
        assert!(nested.contains("/profile/search-alerts"));
    }
    #[test]
    fn account_forms_escape_and_preselect() {
        let html = preferences(
            14,
            &json!({"locationName":"\"><img onerror=bad>","weeklyDigest":true,"localePreference":"ja","themePreference":"cream"}),
        );
        assert!(!html.contains("<img"));
        assert!(!html.contains("weeklyDigest"));
        assert!(notification_controls(14, false, true).contains(r#"name="weeklyDigest" checked"#));
        assert!(html.contains(r#"value="ja" selected"#));
        assert!(html.contains(r#"value="cream" selected"#));
        assert!(html.contains("/api/users/14/preferences"));
    }
    #[test]
    fn password_form_uses_post_and_never_prefills() {
        let html = password(14);
        assert!(html.contains(r#"method="post" action="/api/users/14/password""#));
        assert_eq!(html.matches(r#"type="password""#).count(), 3);
        assert!(!html.contains("value="));
    }
}
