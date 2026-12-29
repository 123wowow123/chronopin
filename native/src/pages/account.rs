use super::*;
use crate::db_error;

pub(super) async fn defaults(app: &App, id: i32, p: &mut Params) -> Result<bool> {
    let db = app.pool.get().await.map_err(db_error)?;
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
        ("Change password", password(id))
    } else {
        let db = app.pool.get().await.map_err(db_error)?;
        let row=db.query_opt(r#"SELECT row_to_json(p) FROM (
          SELECT u."defaultFilterSpanPreference",u."themePreference",u."localePreference",
            u."showCardStockPrices",u."remindBeforeStart",u."locationLatitude",u."locationLongitude",
            u."locationName",u."locationFromDevice",coalesce(d.enabled,false) AS "weeklyDigest"
          FROM "User" u LEFT JOIN "DigestSubscription" d ON d."userId"=u.id
          WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL) p"#,&[&id]).await.map_err(db_error)?.ok_or(MISSING)?;
        ("Preferences", preferences(id, &row.get::<_, Value>(0)))
    };
    let (title, alerts) = if uri.path() == "/profile/notifications" {
        ("Notifications", notification_controls())
    } else {
        (title, "")
    };
    let html = format!(
        r#"<section class="prose account"><nav><a href="/profile">My profile</a><a href="/profile/preferences">Preferences</a><a href="/profile/notifications">Notifications</a><a href="/profile/following">Following</a><a href="/profile/blocked">Blocked</a><a href="/profile/password">Password</a><a href="/profile/search-alerts">Search alerts</a></nav><h1>{title}</h1><noscript>Enable JavaScript to save changes.</noscript>{alerts}{body}</section>"#
    );
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        doc(title, "", &html),
    )
        .into_response())
}

pub(super) fn notification_controls() -> &'static str {
    r#"<div data-alert-settings><div data-push hidden></div>
    <h2>Your tickers</h2><ul data-ticker-list></ul>
    <form data-ticker-form method="post"><label>Add my ticker<input name="tickers" required maxlength="240" placeholder="MSFT, AAPL" autocomplete="off"></label>
    <button disabled>Add</button><span role="status"></span></form>
    <h2>Price and odds alerts</h2><div data-move-list=""></div><h2>Preferences</h2></div>
    <script defer src="/assets/alerts.js"></script>"#
}

fn password(id: i32) -> String {
    format!(
        r#"<form method="post" action="/api/users/{id}/password" data-settings="password">
        <label>Current password<input name="oldPassword" type="password" required autocomplete="current-password"></label>
        <label>New password<input name="newPassword" type="password" minlength="3" maxlength="256" required autocomplete="new-password"></label>
        <label>Confirm new password<input name="confirm" type="password" required maxlength="256" autocomplete="new-password"></label>
        <button disabled>Change password</button><p role="status"></p></form>"#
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
    let span = esc(field(p, "defaultFilterSpanPreference"));
    let mut checks = String::new();
    for (key, label) in [
        ("showCardStockPrices", "Show stock prices on cards"),
        ("remindBeforeStart", "Remind me before watched events start"),
        ("weeklyDigest", "Email me a weekly digest"),
    ] {
        let checked = if p[key] == true { " checked" } else { "" };
        let _ = write!(
            checks,
            r#"<label><input type="checkbox" name="{key}"{checked}> {label}</label>"#
        );
    }
    let coord = |k: &str| p[k].as_f64().map(|v| v.to_string()).unwrap_or_default();
    let (lat, lon, name) = (
        coord("locationLatitude"),
        coord("locationLongitude"),
        esc(field(p, "locationName")),
    );
    let device = if p["locationFromDevice"] == true {
        " checked"
    } else {
        ""
    };
    format!(
        r#"<form method="post" action="/api/users/{id}/preferences" data-settings="preferences">
        <label>Theme<select name="themePreference">{theme}</select></label>
        <label>Pin language<select name="localePreference">{locale}</select></label>
        <label>Show pins refreshed within<input name="defaultFilterSpanPreference" value="{span}" placeholder="All dates" maxlength="20" aria-describedby="span-help"></label>
        <small id="span-help">Try 12h, 3d, 1w or 1mo. Leave blank for all dates.</small>
        {checks}<button disabled>Save preferences</button><p role="status"></p></form>
        <h2>Location</h2><form method="post" action="/api/users/{id}/preferences" data-settings="location">
        <label>Location name<input name="name" value="{name}" maxlength="200"></label>
        <label>Latitude<input type="number" step="any" min="-90" max="90" name="latitude" value="{lat}"></label>
        <label>Longitude<input type="number" step="any" min="-180" max="180" name="longitude" value="{lon}"></label>
        <small>Leave all three fields blank to remove your location.</small>
        <label><input type="checkbox" name="locationFromDevice"{device}> Allow updates from this device</label>
        <button disabled>Save location</button><p role="status"></p></form>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_forms_escape_and_preselect() {
        let html = preferences(
            14,
            &json!({"locationName":"\"><img onerror=bad>","weeklyDigest":true,"localePreference":"ja","themePreference":"cream"}),
        );
        assert!(!html.contains("<img"));
        assert!(html.contains(r#"name="weeklyDigest" checked"#));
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
