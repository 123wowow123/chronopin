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
                    concat!(
                        include_str!("../../static/forms.js"),
                        "\n;",
                        include_str!("../../static/photo-tags.js"),
                        "\n;",
                        include_str!("../../static/dish-reviews.js")
                    ),
                )
            }),
        )
        .route("/signup", get(account))
        .route("/signup/details", get(account))
        .route("/profile", get(account))
        .route("/profile/", get(recover_tab))
        .route("/profile/{*tab}", get(recover_tab))
        .route("/verify-email", get(verify))
        .route("/notifications", get(notifications))
        .route("/notifications/preview", get(notices::preview))
        .route("/trades/preview", get(notices::guest_trades))
        .route("/profile/search-alerts", get(search_alerts))
}

// Static routes win. Keep a valid tab's query through canonicalization and
// sign-in, but discard stale parameters on unknown profile links.
async fn recover_tab(OriginalUri(uri): OriginalUri) -> Redirect {
    let path = uri.path().trim_end_matches('/');
    if matches!(
        path,
        "/profile"
            | "/profile/notifications"
            | "/profile/blocked"
            | "/profile/preferences"
            | "/profile/ads"
            | "/profile/password"
            | "/profile/following"
            | "/profile/search-alerts"
    ) {
        let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
        Redirect::permanent(&format!("{path}{query}"))
    } else {
        Redirect::temporary("/profile")
    }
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
    let mut fields = [
        ("userName", "Username", "text", "username"),
        ("firstName", "First name", "text", "given-name"),
        ("lastName", "Last name", "text", "family-name"),
        ("email", "Email", "email", "email"),
        ("birthday", "Birthday (optional)", "date", "bday"),
        ("phone", "Phone (optional)", "tel", "tel"),
    ];
    if !details {
        // Keep birthday and phone together above the email field.
        fields[3..].rotate_left(1);
    }
    for (name, label, kind, complete) in fields {
        let label = if signup || details {
            match name {
                "userName" => "User Handle",
                "firstName" => "First Name",
                "lastName" => "Last Name",
                "phone" => "Phone Number (optional)",
                _ => label,
            }
        } else {
            label
        };
        let label = esc(locale::label(locale::current().unwrap_or("en"), label));
        let optional = matches!(name, "birthday" | "phone");
        if !optional && details {
            continue;
        }
        if mode == "profile" {
            match name {
                "firstName" => out.push_str(r#"<div class="profile-pair">"#),
                "birthday" => out.push_str("</div>"),
                "email" => {
                    let _ = write!(
                        out,
                        r#"<label>About me<textarea name="about" maxlength="500" rows="4">{}</textarea></label>"#,
                        esc(field(profile, "about"))
                    );
                }
                _ => {}
            }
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
        let prefix = if signup && name == "userName" {
            r#"<span class="handle-prefix" aria-hidden="true">@</span>"#
        } else {
            ""
        };
        let hint = if (signup || details) && optional {
            let words = locale::label(
                locale::current().unwrap_or("en"),
                "You can leave this blank and add it later in your profile.",
            );
            format!("<small>{}</small>", esc(words))
        } else {
            String::new()
        };
        let _ = write!(
            out,
            r#"<label>{label}{prefix}<input {attr} name="{name}" type="{kind}" autocomplete="{complete}" value="{value}">{hint}</label>"#
        );
    }
    if signup {
        out.push_str(r#"<label>Password<input type="password" name="password" required minlength="3" maxlength="256" autocomplete="new-password"></label>
            <label>Confirm password<input type="password" name="confirm" required maxlength="256" autocomplete="new-password"></label>
            <p class="auth-terms">Review our <a href="/terms">terms</a> and <a href="/privacy">privacy policy</a>.</p>"#);
    }
    let label = if signup {
        "Create account"
    } else if details {
        "Save"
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
    let classes = match uri.path() {
        "/signup" => "account auth-entry auth-signup",
        "/profile" => "profile-page",
        "/signup/details" => "account auth-entry auth-confirm auth-details",
        _ => "prose account",
    };
    let mut out = format!(
        r#"<section class="{classes}" data-landing="{}">"#,
        esc(&next)
    );
    let title = match uri.path() {
        "/signup" => "Create your account",
        "/signup/details" => "A little more about you",
        _ => "My profile",
    };
    if uri.path() == "/profile" {
        out.push_str(&super::account::tabs("/profile"));
        let _ = write!(
            out,
            r#"<h1 class="profile-heading">{title}</h1><p class="profile-intro">How you appear on your pins and comments.</p>"#
        );
    } else {
        let _ = write!(out, "<h1>{title}</h1>");
    }
    if uri.path() == "/signup" {
        if viewer > 0 {
            return Ok(Redirect::temporary("/profile").into_response());
        }
        let lang = locale::current().unwrap_or("en");
        let intro = if lang == "en" && !crate::auth::providers().is_empty() {
            "Pick a handle, then sign up with email or one of the providers below."
        } else {
            locale::label(lang, "Choose a handle to create your account.")
        };
        let intro = esc(intro);
        let registered = esc(locale::label(lang, "Already have an account?"));
        let _ = write!(out, r#"<p class="auth-intro">{intro}</p>"#);
        out.push_str(&profile_form(&Value::Null, "signup"));
        signin::providers(&mut out);
        let _ = write!(
            out,
            r#"<p class="auth-switch">{registered} <a href="{}">Sign in</a></p>"#,
            signin::link("/login", &next)
        );
    } else {
        if viewer <= 0 {
            return Ok(Redirect::temporary("/login").into_response());
        }
        let db = app.db().await?;
        let row=db.query_opt(r#"SELECT row_to_json(account) FROM (SELECT "userName","firstName","lastName",email,birthday,phone,about,role,"pictureUrl","emailVerifiedDateTime"
            FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL) account"#,&[&viewer]).await.map_err(db_error)?.ok_or(MISSING)?;
        let profile: Value = row.get(0);
        if uri.path() == "/signup/details" {
            let handle = esc(field(&profile, "userName").trim_start_matches('@'));
            let _ = write!(
                out,
                r#"<p class="auth-intro">Your account is ready, @{handle}. You can add your birthday and phone number now or later. Both are optional.</p>"#
            );
            out.push_str(&profile_form(&profile, "details"));
            let _ = write!(
                out,
                r#"<a class="skip-details" href="{}" data-skip-details>Skip for now</a>"#,
                esc(&next)
            );
        } else {
            out.push_str(r#"<div class="profile-grid"><div class="profile-stack"><div class="profile-panel"><h2>Profile picture</h2><div class="profile-picture">"#);
            let picture = image_url(&json!({"thumbName":profile["pictureUrl"]}));
            if let Some(url) = &picture {
                let _ = write!(
                    out,
                    r#"<img src="{}" alt="Profile picture" width="80" height="80" referrerpolicy="no-referrer">"#,
                    esc(url)
                );
            } else {
                let letter = field(&profile, "userName")
                    .trim_start_matches('@')
                    .chars()
                    .next()
                    .unwrap_or('@');
                let _ = write!(
                    out,
                    r#"<span aria-hidden="true">{}</span>"#,
                    esc(&letter.to_string())
                );
            }
            out.push_str(r#"<div><form method="post" action="/api/users/me/picture" data-method="PUT" data-request="avatar"><label>Choose a picture (up to 5 MB)<input type="file" name="picture" required accept="image/*"></label><button disabled>Update picture</button><p role="status"></p></form>"#);
            if picture.is_some() {
                out.push_str(r#"<form method="post" action="/api/users/me/picture" data-method="DELETE" data-request="avatar-delete"><button disabled>Remove picture</button><p role="status"></p></form>"#);
            }
            out.push_str("</div></div></div>");
            if profile["emailVerifiedDateTime"].is_null() && !field(&profile, "email").is_empty() {
                out.push_str(r#"<form class="profile-panel" method="post" action="/api/users/me/verification" data-request="resend"><p>Your email is unverified.</p><button disabled>Resend verification email</button><p role="status"></p></form>"#);
            }
            super::special::plans::profile(
                &mut out,
                &db,
                viewer,
                params.get("adfree").is_some_and(|v| v == "thanks"),
            )
            .await?;
            out.push_str(r#"<nav class="profile-panel profile-shortcuts" aria-label="Account"><a href="/messages">Messages</a><a href="/notifications">Notifications</a><a href="/profile/following">Following</a><a href="/search?f=watch">Watched pins</a><a href="/profile/search-alerts">Search alerts</a><a href="/listings">Listings</a><a href="/horoscope">Horoscope</a><a href="/create">Create a pin</a>"#);
            if profile["role"] == "admin" {
                out.push_str(r#"<a href="/admin/users">Administration</a>"#);
            }
            out.push_str(r#"<a href="/logout">Sign out</a></nav></div>"#);
            out.push_str(&profile_form(&profile, "profile"));
            out.push_str("</div>");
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
    let class = if q.get("status").is_some_and(|s| s == "ok") {
        "success"
    } else {
        "error"
    };
    doc(
        "Confirm your email",
        "",
        &format!(
            r#"<section class="account auth-entry auth-confirm"><h1>Confirm your email</h1><p class="{class}">{message}</p><div class="entry-actions"><a class="plan-login" href="/">Go to the timeline</a><a href="/profile">My profile</a></div></section>"#
        ),
    )
}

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
    let title = "Notifications";
    let offset = p
        .get("offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .clamp(0, 1000000);
    let kind = notices::filter(&p);
    let result =
        crate::notifications::entries(&app, viewer, zone(&headers).name(), kind, 51, offset)
            .await?;
    let unread = result["unreadCount"].as_i64().unwrap_or_default();
    let data = items(&result, "notifications");
    let total = offset + data.len() as i64;
    let values = &data[..data.len().min(50)];
    let mut html = format!(
        r#"<section class="workspace notice-page"><div class="notice-title">{}<h1>{title}</h1></div>"#,
        account::BACK_TO_MENU
    );
    let _ = write!(
        html,
        r#"<div class="notice-overview" data-notice-arrival="{}">{}<div data-premium-preview></div></div>"#,
        offset == 0 && kind.is_none(),
        navigation::forecast()
    );
    html.push_str(&notices::selector(kind));
    html.push_str(&notices::list(values, unread));
    html.push_str(&dashboard::pager(&p, uri.path(), offset, 50, total));
    html.push_str(r#"<nav class="notice-links" aria-label="Notifications"><a href="/profile">My profile</a><a href="/notifications">All notifications</a><a href="/notifications/trades">Watched trades</a><a href="/profile/notifications">Settings</a></nav>"#);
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
    let db = app.db().await?;
    let rows=db.query(r#"SELECT id,query::text,label::text,"notifyBell","notifyDigest" FROM "SearchAlert" WHERE "userId"=$1 AND "utcDeletedDateTime" IS NULL ORDER BY id DESC"#,&[&viewer]).await.map_err(db_error)?;
    let nav = super::account::tabs("/profile/search-alerts");
    let mut out = format!(
        r#"<section class="profile-page">{nav}<h1 class="profile-heading">Search alerts</h1><p class="profile-intro">Get a notification when a new pin matches a saved search.</p>{SCRIPT}<div class="profile-grid">"#
    );
    let mut form = |search: &str, label: &str, bell: bool, digest: bool, key: Option<i32>| {
        let (action, method, label_text) = match key {
            Some(id) => (format!("/api/search-alerts/{id}"), "PATCH", "Save"),
            None => ("/api/search-alerts".to_owned(), "POST", "Add alert"),
        };
        let checked = |on| if on { "checked" } else { "" };
        let _ = write!(
            out,
            r#"<div class="profile-panel"><form method="post" action="{action}" data-method="{method}" data-request="alert"><label>Search<input required name="query" value="{}" {}></label>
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
        out.push_str("</div>");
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
    out.push_str("</div></section>");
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
        assert!(html.contains(r#"href="/terms""#));
        assert!(html.contains(r#"href="/privacy""#));
        assert!(html.find(r#"name="phone""#).unwrap() < html.find(r#"name="email""#).unwrap());
    }
    #[test]
    fn signup_details_still_requests_only_optional_fields() {
        let html = profile_form(&Value::Null, "details");
        assert!(html.contains(r#"data-method="PATCH" data-request="details""#));
        assert!(html.contains(r#"name="birthday""#));
        assert!(html.contains(r#"name="phone""#));
        assert_eq!(html.matches("<input ").count(), 2);
        assert!(!html.contains("profile-pair") && !html.contains("textarea"));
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
