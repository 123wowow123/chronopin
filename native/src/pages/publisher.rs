use super::*;
use crate::db_error;
use chrono::Datelike;

const FORMS: &str = r#"<script defer src="/assets/forms.js"></script><noscript>Enable JavaScript to save changes.</noscript>"#;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/create", get(create))
        .route("/update/{id}", get(change))
        .route("/respond/{id}", get(change))
        .route("/listings", get(listings))
        .route("/profile/ads", get(ads))
        .route("/horoscope", get(horoscope))
}

fn pin_form(p: &Value, tz: Tz, parent: Option<i32>) -> String {
    let n = id(p);
    let (url, method, label) = if n > 0 {
        (format!("/api/pins/{n}"), "PUT", "Save changes")
    } else {
        ("/api/pins".into(), "POST", "Publish pin")
    };
    let mut out = format!(
        r#"<form method="post" action="{url}" data-method="{method}" data-pin="{n}" data-request="pin">"#
    );
    if let Some(parent) = parent {
        let _ = write!(
            out,
            r#"<input type="hidden" name="parentId" value="{parent}">"#
        );
    }
    let all = p["allDay"] == true;
    let date = editor::stamp(p, "utcStartDateTime", tz);
    let advanced = editor::advanced(p, tz, parent.is_some());
    let checked = if all { " checked" } else { "" };
    let _ = write!(
        out,
        r#"<label>Title<input name="title" required value="{}"></label>
        <label>Starts in {}<input type="datetime-local" required name="utcStartDateTime" value="{date}"></label>
        <label><input type="checkbox" name="allDay"{checked}> All day</label>
        <label>Source URL<input type="url" name="sourceUrl" placeholder="https://" value="{}"></label>
        <label>Location<input name="address" value="{}"></label>
        <label>Description<textarea name="description" rows="8">{}</textarea></label>
        {advanced}<button type="submit" disabled>{label}</button><p role="status"></p></form>{FORMS}"#,
        esc(field(p, "title")),
        tz.name(),
        esc(field(p, "sourceUrl")),
        esc(field(p, "address")),
        esc(field(p, "description"))
    );
    if n > 0 {
        let _ = write!(
            out,
            r#"<form method="post" action="/api/pins/{n}" data-method="DELETE" data-request="pin-delete"><button disabled>Delete pin</button><p role="status"></p></form>"#
        );
    }
    out
}

async fn create(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    if crate::auth::viewer(&app, &headers).await? <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let html = format!(
        r#"<section class="prose account"><nav><a href="/profile">My profile</a><a href="/listings">Marketplace</a></nav><h1>Create a pin</h1>{}</section>"#,
        pin_form(&Value::Null, zone(&headers), None)
    );
    Ok(doc("Create a pin", "", &html).into_response())
}

async fn change(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Path(n): Path<i32>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let reply = uri.path().starts_with("/respond/");
    let db = app.pool.get().await.map_err(db_error)?;
    let row = db
        .query_opt(editor::LOAD, &[&n, &viewer])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?;
    if !reply && !row.get::<_, Option<bool>>(1).unwrap_or(false) {
        return Err(StatusCode::FORBIDDEN);
    }
    let p: Value = row.get(0);
    let (title, form) = if reply {
        (
            "Respond to a pin",
            pin_form(&Value::Null, zone(&headers), Some(n)),
        )
    } else {
        ("Edit pin", pin_form(&p, zone(&headers), None))
    };
    let html = format!(
        r#"<section class="prose account"><h1>{title}</h1><a href="/pin/{n}">{}</a>{form}</section>"#,
        esc(field(&p, "title"))
    );
    Ok(doc(title, "", &html).into_response())
}

fn select(key: &str, label: &str, choices: &str, current: &str) -> String {
    let mut html = format!(r#"<label>{label}<select name="{key}" required>"#);
    for choice in choices.split_whitespace() {
        let selected = if choice == current { " selected" } else { "" };
        let _ = write!(
            html,
            r#"<option value="{choice}"{selected}>{choice}</option>"#
        );
    }
    html.push_str("</select></label>");
    html
}

async fn listings(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    if user <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    if p.contains_key("new") || p.contains_key("edit") {
        return market::editor(&app, user, &p).await;
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let records=db.query(r#"SELECT row_to_json(item) FROM (SELECT id,"pinId",kind,title,status,price,currency,description,"locationName"
       FROM "Listing" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY "utcUpdatedDateTime" DESC) item"#,&[&user]).await.map_err(db_error)?;
    let ratings=db.query(r#"SELECT row_to_json(r) FROM (SELECT role,stars,body,"utcCreatedDateTime"::date AS day FROM "ListingRating"
       WHERE "rateeId"=$1 ORDER BY "utcCreatedDateTime" DESC LIMIT 100) r"#,&[&user]).await.map_err(db_error)?;
    let mut out = format!(
        r#"<section class="prose account"><a href="/profile">My profile</a><h1>My listings</h1>{FORMS}{}"#,
        market::MENU
    );
    if records.is_empty() {
        out.push_str("<p>You have no listings.</p>");
    }
    for row in records {
        let v: Value = row.get(0);
        let n = id(&v);
        let _ = write!(
            out,
            "<h2>{}</h2><p>{} · {} {} · {}</p><p>{}</p>",
            esc(field(&v, "title")),
            esc(field(&v, "kind")),
            esc(field(&v, "currency")),
            esc(&v["price"].to_string()),
            esc(field(&v, "locationName")),
            esc(field(&v, "description"))
        );
        if let Some(pin) = v["pinId"].as_i64() {
            let _ = write!(out, r#"<a href="/pin/{pin}">View pin</a>"#);
        }
        let _ = write!(
            out,
            r#"<a href="/listings?edit={n}">Edit listing</a><form method="post" action="/api/listings/{n}" data-request="listing-status" data-method="PATCH">{}<button disabled>Update status</button><p role="status"></p></form>
        <form method="post" action="/api/listings/{n}" data-request="listing-delete" data-method="DELETE"><button disabled>Delete listing</button><p role="status"></p></form>"#,
            select(
                "status",
                "Status",
                "available pending sold",
                field(&v, "status")
            )
        );
    }
    out.push_str("<h2>Ratings received</h2>");
    out.push_str(&dashboard::table(
        &ratings
            .into_iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>(),
    ));
    out.push_str("</section>");
    Ok(doc("My listings", "", &out).into_response())
}

async fn ads(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    if user <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let records=db.query(r#"SELECT row_to_json(a) FROM (SELECT id,title,status,plan,"priceCents"/100.0 AS price_usd,"impressionsBought" AS purchased,
        "impressionsServed" AS served,"dailyLimit" AS daily_limit,"rejectionReason" AS feedback FROM "SponsoredAd" WHERE "userId"=$1 ORDER BY id DESC) a"#,&[&user]).await.map_err(db_error)?;
    let table = dashboard::table(
        &records
            .into_iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>(),
    );
    Ok(doc("My ads","",&format!(r#"<section class="workspace"><nav><a href="/profile">My profile</a><a href="/advertise">Advertise</a></nav><h1>My ads</h1>{table}</section>"#)).into_response())
}

fn sign(d: NaiveDate) -> &'static str {
    let day = d.month() * 100 + d.day();
    match day {
        120..=218 => "Aquarius",
        219..=320 => "Pisces",
        321..=419 => "Aries",
        420..=520 => "Taurus",
        521..=620 => "Gemini",
        621..=722 => "Cancer",
        723..=822 => "Leo",
        823..=922 => "Virgo",
        923..=1022 => "Libra",
        1023..=1121 => "Scorpio",
        1122..=1221 => "Sagittarius",
        _ => "Capricorn",
    }
}

async fn horoscope(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    if user <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_one(r#"SELECT row_to_json(x) FROM (SELECT u.birthday,u."localePreference",to_char(b."birthTime",'HH24:MI') AS time,b."birthLatitude" AS latitude,b."birthLongitude" AS longitude,b."birthPlaceName" AS name FROM "User" u LEFT JOIN "UserBirth" b ON b."userId"=u.id WHERE u.id=$1) x"#,&[&user]).await.map_err(db_error)?;
    let birth: Value = row.get(0);
    let mut out = String::from(
        r#"<section class="prose account"><a href="/profile">My profile</a><h1>Daily horoscope</h1>"#,
    );
    if let Ok(date) = field(&birth, "birthday").parse::<NaiveDate>() {
        let name = sign(date);
        let today = Utc::now().with_timezone(&zone(&headers)).date_naive();
        let hint=db.query_opt(r#"SELECT coalesce(t.text,h.text)::text FROM "DailyHoroscope" h LEFT JOIN "DailyHoroscopeTranslation" t ON h.day=t.day AND h.sign=t.sign AND t.locale=$3 WHERE h.sign=$1 AND h.day=$2"#,&[&name.to_lowercase(),&today,&field(&birth,"localePreference")]).await.map_err(db_error)?;
        let reading = hint
            .map(|r| r.get::<_, String>(0))
            .unwrap_or_else(|| "No reading has been published for today.".into());
        let _ = write!(
            out,
            "<h2>{name}</h2><time>{today}</time><p>{}</p>",
            esc(&reading)
        );
    } else {
        out.push_str(r#"<p>Add your birthday to <a href="/profile">your profile</a> to see your sun sign.</p>"#);
    }
    let coord = |k: &str| birth[k].as_f64().map(|v| v.to_string()).unwrap_or_default();
    let _ = write!(
        out,
        r#"<details><summary>Birth time and place</summary><form method="post" action="/api/users/me/birth" data-request="birth" data-method="PUT">
        <label>Local time of birth<input name="time" type="time" value="{}"></label>
        <label>Place name<input name="name" value="{}"></label>
        <label>Latitude<input type="number" step="any" min="-90" max="90" name="latitude" value="{}"></label>
        <label>Longitude<input type="number" step="any" min="-180" max="180" name="longitude" value="{}"></label>
        <button disabled>Save birth details</button><p role="status"></p></form></details>{FORMS}</section>"#,
        esc(field(&birth, "time")),
        esc(field(&birth, "name")),
        coord("latitude"),
        coord("longitude")
    );
    Ok(doc("Daily horoscope", "", &out).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_boundaries() {
        assert_eq!(sign("1990-03-20".parse().unwrap()), "Pisces");
        assert_eq!(sign("1990-03-21".parse().unwrap()), "Aries");
        assert_eq!(sign("2000-01-19".parse().unwrap()), "Capricorn");
        assert_eq!(sign("2000-01-20".parse().unwrap()), "Aquarius");
    }
    #[test]
    fn pin_date_and_parent() {
        let mut p =
            json!({"id":7,"utcStartDateTime":"2026-01-02T00:00:00Z","allDay":true,"title":"<img>"});
        let tz = chrono_tz::America::Los_Angeles;
        let html = pin_form(&p, tz, None);
        assert!(html.contains("2026-01-02T00:00"));
        assert!(!html.contains("<img>"));
        assert!(html.contains("/api/pins/7"));
        p["allDay"] = false.into();
        assert!(pin_form(&p, tz, None).contains("2026-01-01T16:00"));
        assert!(pin_form(&Value::Null, tz, Some(7)).contains(r#"name="parentId" value="7""#));
    }
}
