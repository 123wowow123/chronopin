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
    let geo = editor::geo(p);
    let advanced = editor::advanced(p, tz, parent.is_some());
    let checked = if all { " checked" } else { "" };
    let _ = write!(
        out,
        r#"<label>Title<input name="title" required value="{}"></label>
        <label>Starts in {}<input type="datetime-local" required name="utcStartDateTime" value="{date}"></label>
        <label><input type="checkbox" name="allDay"{checked}> All day</label>
        <label>Source URL<input type="url" name="sourceUrl" placeholder="https://" value="{}"></label>
        <label>Location<input name="address" value="{}"></label>
        {geo}<label>Description<textarea name="description" rows="8">{}</textarea></label>
        {advanced}<button type="submit" disabled>{label}</button><p role="status"></p></form>{FORMS}<script defer src="/assets/map-tools.js"></script><script defer src="/assets/pin-editor.js"></script>"#,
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

async fn create(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    if user <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    if p.get("type").is_some_and(|t| t == "listing") {
        if let Some(kind) = p
            .get("kind")
            .filter(|k| matches!(k.as_str(), "item" | "vehicle" | "job" | "home"))
        {
            let params = Params::from([
                ("new".to_owned(), kind.clone()),
                ("type".to_owned(), "listing".to_owned()),
            ]);
            return market::editor(&app, user, &params).await;
        }
        return Ok(doc("Create listing", "", &market::picker(true)).into_response());
    }
    let html = format!(
        r#"<section class="publisher-page create-page"><header><h1>Create Pin</h1>{}</header>
        <div data-quick-start>
        <p>Paste a link and say what it is about. Add supporting links in your note, then review the pin before publishing.</p>
        <form data-quick-pin>
        <fieldset><label for="quick-url">Link</label>
        <input type="url" id="quick-url" required placeholder="https://www.example.com/news/…">
        <label for="quick-note">What is this pin about? <span>(optional)</span></label>
        <textarea id="quick-note" rows="4" maxlength="2000" aria-describedby="quick-note-hint" placeholder="The Tokyo opening, not the US one.&#10;More sources: https://news.example.com/…&#10;Video: https://youtube.com/watch?v=…"></textarea>
        <p id="quick-note-hint">We’ll look for a title, description and date on the linked page. You can edit the draft, add references and choose media before publishing.</p>
        <p role="status"></p>
        <div class="quick-actions"><a href="/">Cancel</a><button type="submit" disabled>Create pin</button></div>
        </fieldset></form></div>
        <div class="account pin-review" hidden><p data-review-message></p>{}</div></section>"#,
        market::tabs(false),
        pin_form(&Value::Null, zone(&headers), None)
    );
    Ok(doc("Create Pin", "", &html).into_response())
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
    let db = app.db().await?;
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
    let db = app.db().await?;
    let records=db.query(r#"SELECT row_to_json(item) FROM (SELECT id,"pinId",kind,title,status,price,currency,description,"locationName"
       FROM "Listing" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY "utcUpdatedDateTime" DESC) item"#,&[&user]).await.map_err(db_error)?;
    let ratings=db.query(r#"SELECT row_to_json(r) FROM (SELECT role,stars,body,"utcCreatedDateTime"::date AS day FROM "ListingRating"
       WHERE "rateeId"=$1 ORDER BY "utcCreatedDateTime" DESC LIMIT 100) r"#,&[&user]).await.map_err(db_error)?;
    let mut out = format!(
        r#"<section class="publisher-page my-listings"><header>{}<h1>Your listings</h1>
        <a class="seller-create" href="/create?type=listing"><svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M2 8h12M8 2v12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>Create listing</a></header>{FORMS}"#,
        account::BACK_TO_MENU
    );
    let selected = p
        .get("status")
        .map(String::as_str)
        .filter(|s| matches!(*s, "available" | "pending" | "sold"))
        .unwrap_or("all");
    let records = records
        .into_iter()
        .map(|row| row.get::<_, Value>(0))
        .collect::<Vec<_>>();
    out.push_str(r#"<nav aria-label="Listing status">"#);
    for (value, label) in [
        ("all", "All"),
        ("available", "Available"),
        ("pending", "Pending"),
        ("sold", "Sold"),
    ] {
        let count = records
            .iter()
            .filter(|r| value == "all" || r["status"] == value)
            .count();
        let current = if value == selected {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="?status={value}"{current}>{label} <span>{count}</span></a>"#
        );
    }
    out.push_str("</nav>");
    if records.is_empty() {
        out.push_str(&market::picker(false));
    } else if selected != "all" && !records.iter().any(|r| r["status"] == selected) {
        out.push_str(r#"<div class="seller-empty">No listings with this status. <a href="/listings">View all listings</a></div>"#);
    }
    for v in records
        .into_iter()
        .filter(|r| selected == "all" || r["status"] == selected)
    {
        out.push_str(r#"<article class="account seller-record">"#);
        let n = id(&v);
        let _ = write!(
            out,
            r#"<h2>{}</h2><p class="seller-meta">{} · {} {} · {}</p><p>{}</p><div class="seller-links">"#,
            esc(field(&v, "title")),
            esc(field(&v, "kind")),
            esc(field(&v, "currency")),
            esc(&v["price"].to_string()),
            esc(field(&v, "locationName")),
            esc(field(&v, "description"))
        );
        if v["status"] != "sold" {
            let _ = write!(
                out,
                r#"<a href="/map?show=market&amp;listing={n}">View listing</a>"#
            );
        }
        if let Some(pin) = v["pinId"].as_i64() {
            let _ = write!(out, r#"<a href="/pin/{pin}">View pin</a>"#);
        }
        let _ = write!(
            out,
            r#"<a href="/listings?edit={n}">Edit listing</a></div><form method="post" action="/api/listings/{n}" data-request="listing-status" data-method="PATCH">{}<button disabled>Update status</button><p role="status"></p></form>
        <form method="post" action="/api/listings/{n}" data-request="listing-delete" data-method="DELETE"><button disabled>Delete listing</button><p role="status"></p></form>"#,
            select(
                "status",
                "Status",
                "available pending sold",
                field(&v, "status")
            )
        );
        out.push_str("</article>");
    }
    out.push_str("<h2>Ratings received</h2>");
    if ratings.len() == 100 {
        out.push_str("<p>Showing your 100 most recent ratings.</p>");
    }
    out.push_str(r#"<div class="seller-ratings">"#);
    let ratings = ratings
        .into_iter()
        .map(|row| row.get::<_, Value>(0))
        .collect::<Vec<_>>();
    for (role, label) in [("seller", "As seller"), ("buyer", "As buyer")] {
        let scores = ratings
            .iter()
            .filter(|r| r["role"] == role)
            .filter_map(|r| r["stars"].as_f64())
            .collect::<Vec<_>>();
        let average = if scores.is_empty() {
            "No ratings yet".into()
        } else {
            format!(
                "★ {:.1} ({})",
                scores.iter().sum::<f64>() / scores.len() as f64,
                scores.len()
            )
        };
        let _ = write!(out, "<span>{label} <strong>{average}</strong></span>");
    }
    out.push_str("</div>");
    if !ratings.is_empty() {
        out.push_str(&dashboard::table(&ratings));
    }
    out.push_str(
        r#"<div class="seller-links"><a href="/profile">My profile</a><a href="/map?show=market">Marketplace</a></div>"#,
    );
    out.push_str("</section>");
    Ok(doc("Your listings", "", &out).into_response())
}

async fn ads(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Result<Response> {
    let user = crate::auth::viewer(&app, &headers).await?;
    if user <= 0 {
        let target = signin::link("/login", &uri.to_string());
        return Ok(Redirect::temporary(&target).into_response());
    }
    let db = app.db().await?;
    let records=db.query(r#"SELECT row_to_json(a) FROM (SELECT id,title,status,plan,"priceCents"/100.0 AS price_usd,"impressionsBought" AS purchased,
        "impressionsServed" AS served,"dailyLimit" AS daily_limit,"rejectionReason" AS feedback FROM "SponsoredAd" WHERE "userId"=$1 ORDER BY id DESC) a"#,&[&user]).await.map_err(db_error)?;
    let table = dashboard::table(
        &records
            .into_iter()
            .map(|r| r.get::<_, Value>(0))
            .collect::<Vec<_>>(),
    );
    let controls = ads::controls(false);
    let nav = account::tabs("/profile/ads");
    Ok(doc("My ads", "", &format!(r#"<section class="profile-page profile-ads">{nav}<h1 class="sr">My ads</h1>
        <h2>Advertise on Chronopin</h2><p class="profile-intro"><a href="/advertise">Advertising options</a></p>
        {controls}<details class="profile-panel"><summary>Campaign overview</summary>{table}</details></section>"#)).into_response())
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
    let (birth, sky) = reading(&app, user, true).await?;
    let mut out = format!(
        r#"<section class="publisher-page my-horoscope"><header>{}<h1>Your horoscope</h1></header>"#,
        account::BACK_TO_MENU
    );
    if let Ok(date) = field(&birth, "birthday").parse::<NaiveDate>() {
        let name = sign(date);
        let today = field(&sky, "day");
        let reading = sky["text"]
            .as_str()
            .unwrap_or("No reading has been published for today.");
        let _ = write!(
            out,
            r#"<article><h2>{name}</h2><time>{today}</time><p>{}</p><a href="/profile">My profile</a></article>"#,
            esc(reading)
        );
        if !items(&sky, "transits").is_empty() {
            out.push_str("<h2>Today's transits</h2><ul>");
            for t in items(&sky, "transits") {
                let _ = write!(
                    out,
                    "<li>{} {} natal {} ({}°)</li>",
                    esc(field(t, "planet")),
                    esc(field(t, "aspect")),
                    esc(field(t, "natal")),
                    t["orb"]
                );
            }
            out.push_str("</ul>");
        }
    } else {
        out.push_str(
            r#"<p><a href="/profile">Add your birthday to get your daily horoscope.</a></p>"#,
        );
    }
    let coord = |k: &str| birth[k].as_f64().map(|v| v.to_string()).unwrap_or_default();
    let _ = write!(
        out,
        r#"<details class="account birth-details"><summary>Birth time and place</summary><form method="post" action="/api/users/me/birth" data-request="birth" data-method="PUT">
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
    Ok(doc("Your horoscope", "", &out).into_response())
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

const BIRTH: &str = r#"SELECT row_to_json(x) FROM (SELECT u.birthday,u."localePreference",to_char(b."birthTime",'HH24:MI') AS time,b."birthTimeZone" AS "timeZone",b."birthLatitude" AS latitude,b."birthLongitude" AS longitude,b."birthPlaceName" AS name FROM "User" u LEFT JOIN "UserBirth" b ON b."userId"=u.id WHERE u.id=$1 AND u."utcDeletedDateTime" IS NULL) x"#;
async fn reading(app: &App, user: i32, localize: bool) -> Result<(Value, Value)> {
    let db = app.db().await?;
    let birth: Value = db
        .query_opt(BIRTH, &[&user])
        .await
        .map_err(db_error)?
        .ok_or(MISSING)?
        .get(0);
    let today = Utc::now().date_naive();
    let Ok(date) = field(&birth, "birthday").parse::<NaiveDate>() else {
        return Ok((
            birth,
            json!({"day":today,"sign":null,"transits":[],"text":null}),
        ));
    };
    let name = sign(date).to_lowercase();
    let (key, transits) = super::sky::transits(date, &birth, today);
    let lang = if localize {
        field(&birth, "localePreference")
    } else {
        ""
    };
    let row=db.query_one(r#"SELECT
 (SELECT coalesce(t.text,h.text)::text FROM "TransitHoroscope" h LEFT JOIN "TransitHoroscopeTranslation" t ON h.day=t.day AND h.transits=t.transits AND t.locale=$4 WHERE h.transits=$1 AND h.day=$2 AND $1<>''),
 (SELECT coalesce(t.text,h.text)::text FROM "DailyHoroscope" h LEFT JOIN "DailyHoroscopeTranslation" t ON h.day=t.day AND h.sign=t.sign AND t.locale=$4 WHERE h.sign=$3 AND h.day=$2)"#,&[&key,&today,&name,&lang]).await.map_err(db_error)?;
    let own: Option<String> = row.get(0);
    let personal = own.is_some();
    let text = own.or_else(|| row.get(1));
    Ok((
        birth,
        json!({"day":today,"sign":name,"transits":transits,"personal":personal,"text":text}),
    ))
}
pub(super) async fn personal(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let id = crate::social::actor(&app, &h, false).await?;
    let (_, v) = reading(&app, id, false).await?;
    Ok((
        [
            (header::CACHE_CONTROL, "private, max-age=600"),
            (header::VARY, "Cookie, Authorization"),
        ],
        Json(v),
    )
        .into_response())
}
pub(super) async fn daily(State(app): State<App>, Query(p): Query<Params>) -> Result<Response> {
    let name = p.get("sign").ok_or(BAD)?;
    if !matches!(
        name.as_str(),
        "aries"
            | "taurus"
            | "gemini"
            | "cancer"
            | "leo"
            | "virgo"
            | "libra"
            | "scorpio"
            | "sagittarius"
            | "capricorn"
            | "aquarius"
            | "pisces"
    ) {
        return Err(BAD);
    }
    let today = Utc::now().date_naive();
    let db = app.db().await?;
    let Some(row) = db
        .query_opt(
            r#"SELECT text::text FROM "DailyHoroscope" WHERE day=$1 AND sign=$2"#,
            &[&today, name],
        )
        .await
        .map_err(db_error)?
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok((
        [(header::CACHE_CONTROL, "public, max-age=600")],
        Json(json!({"sign":name,"day":today,"text":row.get::<_,String>(0)})),
    )
        .into_response())
}

#[cfg(test)]
#[path = "../../tests/pages_browser/editor.rs"]
mod pages_browser;
