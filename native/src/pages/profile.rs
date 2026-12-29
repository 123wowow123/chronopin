use super::*;
use crate::db_error;
const SCRIPT: &str = r#"<script defer src="/assets/forms.js"></script><noscript>Enable JavaScript to save changes.</noscript>"#;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route(
            "/assets/forms.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/forms.js"),
                )
            }),
        )
        .route("/signup", get(account))
        .route("/signup/details", get(account))
        .route("/profile", get(account))
        .route("/verify-email", get(verify))
        .route("/notifications", get(notifications))
        .route("/notifications/trades", get(notifications))
        .route("/profile/search-alerts", get(search_alerts))
}

fn profile_form(profile: &Value, mode: &str) -> String {
    let signup = mode == "signup";
    let details = mode == "details";
    let endpoint = if signup {
        "/api/users"
    } else {
        "/api/users/me"
    };
    let method = if signup { "POST" } else { "PATCH" };
    let mut out = format!(
        r#"<form method="post" action="{endpoint}" data-method="{method}" data-request="{mode}">"#
    );
    for (name, label, kind, complete) in [
        ("userName", "Username", "text", "username"),
        ("firstName", "First name", "text", "given-name"),
        ("lastName", "Last name", "text", "family-name"),
        ("email", "Email", "email", "email"),
        ("birthday", "Birthday (optional)", "date", "bday"),
        ("phone", "Phone (optional)", "tel", "tel"),
    ] {
        let optional = matches!(name, "birthday" | "phone");
        if !optional && details {
            continue;
        }
        let raw = field(profile, name);
        let value = esc(if name == "userName" {
            raw.trim_start_matches('@')
        } else {
            raw
        });
        let attr = match name {
            "userName" => {
                r#"required pattern="[a-zA-Z0-9_\-]+" title="Letters, numbers, underscores and hyphens""#
            }
            "birthday" => r#"min="1900-01-01""#,
            "phone" => "",
            "email" => r#"required maxlength="254""#,
            _ => "required",
        };
        let _ = write!(
            out,
            r#"<label>{label}<input {attr} name="{name}" type="{kind}" autocomplete="{complete}" value="{value}"></label>"#
        );
    }
    if signup {
        out.push_str(r#"<label>Password<input type="password" name="password" required minlength="3" maxlength="256" autocomplete="new-password"></label>
            <label>Confirm password<input type="password" name="confirm" required maxlength="256" autocomplete="new-password"></label>
            <p>Review our <a href="/terms">terms</a> and <a href="/privacy">privacy policy</a>.</p>"#);
    } else if !details {
        let _ = write!(
            out,
            r#"<label>About me<textarea name="about" maxlength="500" rows="4">{}</textarea></label>"#,
            esc(field(profile, "about"))
        );
    }
    let label = if signup {
        "Create account"
    } else {
        "Save details"
    };
    let _ = write!(
        out,
        r#"<button disabled>{label}</button><p role="status"></p></form>{SCRIPT}"#
    );
    out
}
async fn account(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(params): Query<Params>,
) -> Result<Response> {
    let next = signin::destination(&params);
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let mut out = format!(
        r#"<section class="prose account" data-landing="{}">"#,
        esc(&next)
    );
    let title = match uri.path() {
        "/signup" => "Create account",
        "/signup/details" => "Complete your profile",
        _ => "My profile",
    };
    let _ = write!(out, "<h1>{title}</h1>");
    if uri.path() == "/signup" {
        if viewer > 0 {
            return Ok(Redirect::temporary("/profile").into_response());
        }
        let _ = write!(
            out,
            r#"<a href="{}">Already registered? Sign in</a>"#,
            signin::link("/login", &next)
        );
        out.push_str(&profile_form(&Value::Null, "signup"));
        signin::providers(&mut out);
    } else {
        if viewer <= 0 {
            return Ok(Redirect::temporary("/login").into_response());
        }
        let db = app.pool.get().await.map_err(db_error)?;
        let row=db.query_opt(r#"SELECT row_to_json(account) FROM (SELECT "userName","firstName","lastName",email,birthday,phone,about,role,"pictureUrl","emailVerifiedDateTime"
            FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL) account"#,&[&viewer]).await.map_err(db_error)?.ok_or(MISSING)?;
        let profile: Value = row.get(0);
        if uri.path() == "/signup/details" {
            out.push_str(r#"<p>You can add your birthday and phone number now or return to your profile later.</p><a href="/profile" data-skip-details>Skip for now</a>"#);
            out.push_str(&profile_form(&profile, "details"));
        } else {
            out.push_str(r#"<nav><a href="/messages">Messages</a><a href="/notifications">Notifications</a><a href="/profile/preferences">Preferences</a><a href="/profile/following">Following</a><a href="/profile/blocked">Blocked</a><a href="/profile/password">Password</a><a href="/search?f=watch">Watched pins</a><a href="/profile/search-alerts">Search alerts</a><a href="/listings">Listings</a><a href="/profile/ads">My ads</a><a href="/horoscope">Horoscope</a><a href="/create">Create a pin</a>"#);
            if profile["role"] == "admin" {
                out.push_str(r#"<a href="/admin/users">Administration</a>"#);
            }
            out.push_str(r#"<a href="/logout">Sign out</a></nav>"#);
            if profile["emailVerifiedDateTime"].is_null() && !field(&profile, "email").is_empty() {
                out.push_str(r#"<form method="post" action="/api/users/me/verification" data-request="resend"><p>Your email is unverified.</p><button disabled>Resend verification email</button><p role="status"></p></form>"#);
            }
            if let Some(url) = image_url(&json!({"thumbName":profile["pictureUrl"]})) {
                let _ = write!(
                    out,
                    r#"<img src="{}" alt="Profile picture" width="90" height="90"><form method="post" action="/api/users/me/picture" data-method="DELETE" data-request="avatar-delete"><button disabled>Remove picture</button><p role="status"></p></form>"#,
                    esc(&url)
                );
            }
            out.push_str(r#"<form method="post" action="/api/users/me/picture" data-method="PUT" data-request="avatar"><label>Profile picture (up to 5 MB)<input type="file" name="picture" required accept="image/*"></label><button disabled>Update picture</button><p role="status"></p></form>"#);
            out.push_str(&profile_form(&profile, "profile"));
        }
    }
    out.push_str("</section>");
    Ok(doc(title, "", &out).into_response())
}
async fn verify(Query(q): Query<Params>) -> Html<String> {
    let message = match q.get("status").map(String::as_str) {
        Some("ok") => "Your email has been verified.",
        Some("expired") => {
            "The verification link has expired. Request a new one from your profile."
        }
        _ => "The verification link is invalid. Request a new one from your profile.",
    };
    doc(
        "Verify email",
        "",
        &format!(
            r#"<section class="prose"><h1>Verify email</h1><p>{message}</p><nav><a href="/profile">My profile</a><a href="/">Timeline</a></nav></section>"#
        ),
    )
}

const TRADE_NOTICES: &str = r#"SELECT row_to_json(r),count(*) OVER() FROM (
 SELECT t."filedDate" AS filed,p.name AS person,t."txDate" AS traded,t.ticker,t.asset,t."txType" AS transaction,t."amountLow" AS minimum,t."amountHigh" AS maximum
 FROM "PersonTrade" t JOIN "Person" p ON t."personId"=p.id WHERE t."filedDate">=current_date-27
 AND (EXISTS(SELECT FROM "PersonTradeWatch" w WHERE w."userId"=$1 AND w."personId"=p.id AND w."utcDeletedDateTime" IS NULL)
 OR EXISTS(SELECT FROM "PersonTradeWatchAll" w WHERE w."userId"=$1 AND w."utcDeletedDateTime" IS NULL))
 ORDER BY t."filedDate" DESC,t.id DESC) r LIMIT 50 OFFSET $2"#;

async fn notifications(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(p): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let trades = uri.path().ends_with("/trades");
    let title = if trades {
        "Watched trades in the last four weeks"
    } else {
        "Notifications"
    };
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(0, 1000000);
    let (values, total) = if trades {
        let db = app.pool.get().await.map_err(db_error)?;
        let rows = db
            .query(TRADE_NOTICES, &[&viewer, &offset])
            .await
            .map_err(db_error)?;
        let total = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or(0);
        (
            rows.into_iter()
                .map(|r| r.get::<_, Value>(0))
                .collect::<Vec<_>>(),
            total,
        )
    } else {
        let result =
            crate::notifications::entries(&app, viewer, zone(&headers).name(), None, 100).await?;
        let data = items(&result, "notifications");
        (
            data.iter()
                .skip(offset as usize)
                .take(50)
                .cloned()
                .collect::<Vec<_>>(),
            data.len() as i64,
        )
    };
    let mut html = format!(
        r#"<section class="workspace"><nav><a href="/profile">My profile</a><a href="/notifications">All notifications</a><a href="/notifications/trades">Watched trades</a><a href="/profile/notifications">Settings</a></nav><h1>{title}</h1>"#
    );
    if trades {
        html.push_str(&dashboard::table(&values));
    } else {
        if values.is_empty() {
            html.push_str("<p>No notifications.</p>");
        }
        if values.iter().any(|v| v["read"] == false) {
            let _ = write!(
                html,
                r#"<form method="post" action="/api/notifications/read" data-request="mark-read"><button disabled>Mark all as read</button><span role="status"></span></form>{SCRIPT}"#
            );
        }
        for n in &values {
            let actor = ["companyName", "personName", "ticker", "searchName"]
                .iter()
                .map(|k| field(n, k))
                .chain(std::iter::once(field(&n["actor"], "userName")))
                .filter(|v| !v.is_empty())
                .map(esc)
                .collect::<Vec<_>>()
                .join(" · ");
            let marker = if n["read"] == false {
                "<strong>New</strong> · "
            } else {
                ""
            };
            let _ = write!(
                html,
                r#"<article class="notice">{marker}<time>{}</time> · {} · {}"#,
                esc(field(n, "utcCreatedDateTime")
                    .split('T')
                    .next()
                    .unwrap_or("")),
                esc(field(n, "type")),
                actor
            );
            if let Some(pin) = n["pinId"].as_i64() {
                let _ = write!(
                    html,
                    r#" <a href="/pin/{pin}">{}</a>"#,
                    esc(field(n, "pinTitle"))
                );
            }
            if n["groupCount"].as_i64().unwrap_or(0) > 1 {
                let pins = items(n, "pinIds")
                    .iter()
                    .filter_map(Value::as_i64)
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>();
                if pins.len() > 1 {
                    let _ = write!(
                        html,
                        r#" <a href="/search?q=pin%3A{}">View {} pins</a>"#,
                        pins.join(","),
                        pins.len()
                    );
                }
            }
            if let Some(comment) = n["commentText"].as_str() {
                let _ = write!(html, "<p>{}</p>", esc(comment));
            }
            html.push_str("</article>");
        }
    }
    html.push_str(&dashboard::pager(&p, uri.path(), offset, 50, total));
    html.push_str("</section>");
    Ok(doc(title, "", &html).into_response())
}

async fn search_alerts(
    State(app): State<App>,
    headers: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"SELECT id,query::text,label::text,"notifyBell","notifyDigest" FROM "SearchAlert" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id DESC"#,&[&viewer]).await.map_err(db_error)?;
    let mut out = format!(
        r#"<section class="prose account"><a href="/profile">My profile</a><h1>Search alerts</h1>{SCRIPT}"#
    );
    let mut form = |search: &str, label: &str, bell: bool, digest: bool, key: Option<i32>| {
        let (action, method, label_text) = match key {
            Some(id) => (format!("/api/search-alerts/{id}"), "PATCH", "Save"),
            None => ("/api/search-alerts".to_owned(), "POST", "Add alert"),
        };
        let checked = |on| if on { "checked" } else { "" };
        let _ = write!(
            out,
            r#"<form method="post" action="{action}" data-method="{method}" data-request="alert"><label>Search<input required name="query" value="{}" {}></label>
          <label>Label<input name="label" value="{}"></label><label><input type="checkbox" name="notifyBell" {}> Notifications</label>
          <label><input type="checkbox" name="notifyDigest" {}> Weekly digest</label><button disabled>{label_text}</button> <a href="/search?q={}">View results</a><p role="status"></p></form>"#,
            esc(search),
            if key.is_some() { "readonly" } else { "" },
            esc(label),
            checked(bell),
            checked(digest),
            component(search)
        );
        if key.is_some() {
            let _ = write!(
                out,
                r#"<form method="post" action="{action}" data-request="alert-delete" data-method="DELETE"><button disabled>Remove alert</button><p role="status"></p></form>"#
            );
        }
    };
    form(
        q.get("q").map(String::as_str).unwrap_or(""),
        "",
        true,
        true,
        None,
    );
    for row in rows {
        form(
            row.get(1),
            row.get::<_, Option<&str>>(2).unwrap_or(""),
            row.get(3),
            row.get(4),
            Some(row.get(0)),
        );
    }
    out.push_str("</section>");
    Ok(doc("Search alerts", "", &out).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signup_does_not_request_privileges() {
        let html = profile_form(&Value::Null, "signup");
        assert!(html.contains("/api/users"));
        assert!(!html.contains("name=\"role\""));
        assert_eq!(html.matches("type=\"password\"").count(), 2);
    }
    #[test]
    fn profile_escapes_and_omits_password() {
        let html = profile_form(
            &json!({"userName":"@alex","about":"</textarea><script>","password":"sensitive"}),
            "profile",
        );
        assert!(html.contains("value=\"alex\""));
        assert!(!html.contains("<script>") && !html.contains("sensitive"));
        assert!(!html.contains("name=\"password\""));
    }
}
