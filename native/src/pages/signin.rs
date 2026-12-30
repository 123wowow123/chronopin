use super::*;
use axum::{extract::Request, middleware::Next};

/// Localize a return path once. Reject URL normalization that would turn a
/// path into an authority, and routes that could immediately sign someone out.
pub(crate) fn landing(raw: &str, lang: Option<&str>) -> String {
    let fallback = || lang.map(|s| format!("/{s}")).unwrap_or_else(|| "/".into());
    if raw.len() > 1600
        || !raw.starts_with('/')
        || raw.starts_with("//")
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return fallback();
    }
    let Ok(parsed) = Url::parse(&format!("https://chronopin.invalid{raw}")) else {
        return fallback();
    };
    let mut path = parsed.path().strip_prefix('/').unwrap_or("");
    let mut localized = lang;
    let first = path.split('/').next().unwrap_or("");
    if let Some(&(language, _)) = locale::LANGUAGES.iter().find(|(code, _)| *code == first) {
        localized = Some(language);
        path = path.split_once('/').map(|(_, tail)| tail).unwrap_or("");
    }
    let prefix = localized.map(|s| format!("/{s}")).unwrap_or_default();
    let section = path.split('/').next().unwrap_or("").to_ascii_lowercase();
    if path.starts_with('/')
        || matches!(
            section.as_str(),
            "login" | "signup" | "logout" | "auth" | "api" | "assets" | "verify-email"
        )
    {
        return if prefix.is_empty() {
            "/".into()
        } else {
            prefix
        };
    }
    let suffix = &parsed[url::Position::AfterPath..];
    if path.is_empty() && !prefix.is_empty() {
        format!("{prefix}{suffix}")
    } else {
        format!("{prefix}/{path}{suffix}")
    }
}
pub(super) fn destination(p: &Params) -> String {
    landing(
        p.get("redirect").map(String::as_str).unwrap_or("/"),
        locale::current(),
    )
}
pub(super) fn link(page: &str, destination: &str) -> String {
    if destination == "/" {
        page.to_owned()
    } else {
        format!("{page}?redirect={}", component(destination))
    }
}
// A credential is only a hint to show the bell. The preview authenticates independently.
tokio::task_local! {static CREDENTIALS:bool;}
pub(super) fn has_credentials() -> bool {
    CREDENTIALS.try_with(|yes| *yes).unwrap_or(false)
}
pub(super) async fn remember(req: Request, next: Next) -> Response {
    let uri = req.uri().clone();
    let auth = req.headers().contains_key(header::AUTHORIZATION)
        || crate::cookie(req.headers(), "token").is_some();
    let mut result = CREDENTIALS.scope(auth, next.run(req)).await;
    if result.status().is_redirection()
        && result
            .headers()
            .get(header::LOCATION)
            .is_some_and(|v| v == "/login")
    {
        let raw = uri.path_and_query().map(|v| v.as_str()).unwrap_or("/");
        if let Ok(value) = link("/login", &landing(raw, None)).parse() {
            result.headers_mut().insert(header::LOCATION, value);
        }
    }
    result
}

const GOOGLE: &str = r##"<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
      <path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.4h6.5a5.5 5.5 0 0 1-2.4 3.6v3h3.9c2.2-2.1 3.5-5.1 3.5-8.7z"/>
      <path fill="#34A853" d="M12 24c3.2 0 6-1.1 7.9-2.9l-3.9-3c-1.1.7-2.4 1.2-4 1.2-3.1 0-5.7-2.1-6.7-4.9h-4v3.1A12 12 0 0 0 12 24z"/>
      <path fill="#FBBC05" d="M5.3 14.4a7.2 7.2 0 0 1 0-4.7V6.6h-4a12 12 0 0 0 0 10.8z"/>
      <path fill="#EA4335" d="M12 4.8c1.8 0 3.3.6 4.6 1.8l3.4-3.4A12 12 0 0 0 1.3 6.6l4 3.1C6.3 6.9 8.9 4.8 12 4.8z"/>
    </svg>"##;
const FACEBOOK: &str = r##"<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
      <path d="M24 12a12 12 0 1 0-13.9 11.9v-8.4h-3V12h3V9.4c0-3 1.8-4.7 4.5-4.7 1.3 0 2.7.2 2.7.2v2.9h-1.5c-1.5 0-2 .9-2 1.9V12h3.4l-.5 3.5h-2.9v8.4A12 12 0 0 0 24 12z"/>
    </svg>"##;
const APPLE: &str = r##"<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
      <path d="M17.6 12.7c0-2.4 2-3.5 2.1-3.6-1.1-1.7-2.9-1.9-3.5-1.9-1.5-.2-2.9.9-3.7.9s-1.9-.9-3.2-.8c-1.6 0-3.1.9-4 2.4-1.7 3-.4 7.4 1.2 9.8.8 1.2 1.8 2.5 3 2.4 1.2 0 1.7-.8 3.1-.8s1.9.8 3.2.7c1.3 0 2.2-1.2 3-2.4.9-1.4 1.3-2.7 1.3-2.8-.1 0-2.5-1-2.5-3.9zM15.2 5.6c.7-.8 1.1-2 1-3.1-1 0-2.2.7-2.9 1.5-.6.7-1.2 1.9-1 3 1.1.1 2.2-.6 2.9-1.4z"/>
    </svg>"##;
const ALIBABA: &str = r##"<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
      <path d="M3 8h6M3 16h6M15 8h6M15 16h6M9 8l6 8M9 16l6-8"/>
    </svg>"##;

// The provider hooks also set the requested handle and return path in timeline.js.
pub(super) fn providers(body: &mut String) {
    provider_buttons(body, &crate::auth::providers());
}

fn provider_buttons(body: &mut String, enabled: &[&str]) {
    let mut links = String::new();
    let mut count = 0;
    for (provider, name, mark) in [
        ("google", "Google", GOOGLE),
        ("facebook", "Facebook", FACEBOOK),
        ("apple", "Apple", APPLE),
        ("alibaba", "Alibaba Cloud", ALIBABA),
        ("alibabacn", "阿里云", ALIBABA),
    ] {
        if !enabled.contains(&provider) {
            continue;
        }
        count += 1;
        let _ = write!(
            links,
            r#"<a class="oauth" href="/auth/{provider}" aria-label="Continue with {name}">{mark}{name}</a>"#
        );
    }
    if count == 0 {
        return;
    }
    let columns = match count {
        1 => 1,
        2 | 4 => 2,
        _ => 3,
    };
    let or = esc(locale::label(locale::current().unwrap_or("en"), "or"));
    let _ = write!(
        body,
        r#"<div class="auth-divider">{or}</div><div class="auth-providers" data-columns="{columns}">{links}</div>"#
    );
}
pub(super) async fn login(Query(params): Query<Params>) -> Html<String> {
    let next = destination(&params);
    let lang = locale::current().unwrap_or("en");
    let intro = esc(locale::label(
        lang,
        "Log in to watch pins, follow people and post your own.",
    ));
    let new_to = esc(locale::label(lang, "New to Chronopin?"));
    let mut body = format!(
        r#"<section class="account auth-entry" data-landing="{}"><h1>Welcome back</h1>
<p class="auth-intro">{intro}</p>
<form id="login" method="post" action="/auth/local">
<label>Email<input type="email" name="email" maxlength="254" autocomplete="username" required></label>
<label>Password<input type="password" name="password" autocomplete="current-password" required></label>"#,
        esc(&next)
    );
    if params.get("limited").is_some_and(|v| v == "1") {
        body.push_str(r#"<p role="status">Sign in to keep browsing pins.</p>"#);
    }
    body.push_str(r#"<p role="alert"></p><button type="submit" disabled>Sign in</button></form><noscript>Enable JavaScript to sign in.</noscript>"#);
    if params.contains_key("oauth") {
        body.push_str(r#"<p role="alert">Provider sign-in was unavailable. Try again or sign in with email.</p>"#);
    }
    providers(&mut body);
    let _ = write!(
        body,
        r#"<p class="auth-switch">{new_to} <a href="{}">Create an account</a></p></section>"#,
        link("/signup", &next)
    );
    doc("Sign in", "", &body)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_buttons_only_render_enabled_providers() {
        let mut html = String::new();
        provider_buttons(&mut html, &[]);
        assert!(html.is_empty());
        provider_buttons(&mut html, &["apple", "google", "alibaba"]);
        assert_eq!(html.matches(r#"class="oauth""#).count(), 3);
        assert!(html.contains(r#"data-columns="3""#));
        assert!(html.contains(r#"href="/auth/apple" aria-label="Continue with Apple""#));
        assert_eq!(html.matches("<svg").count(), 3);
        assert!(!html.contains("/auth/facebook"));
    }
    #[test]
    fn only_local_page_returns() {
        for path in [
            "https://example.invalid",
            "//example.invalid",
            "/\\evil",
            "/\t/evil",
            "/a/..//evil",
            "/logout",
            "/es/../signup",
            "/api/users",
            "/auth/google",
            "/login?redirect=%2Fpin",
        ] {
            assert_eq!(landing(path, None), "/", "{path}");
        }
        assert_eq!(landing("/es//evil", None), "/es");
        assert_eq!(landing("/es/Signup/details", None), "/es");
        assert_eq!(landing("/es/profile", Some("es")), "/es/profile");
        assert_eq!(
            landing("/search?q=r%26b#day", Some("de")),
            "/de/search?q=r%26b#day"
        );
        assert_eq!(landing("/?pin=5", Some("fr")), "/fr?pin=5");
        assert_eq!(landing("/signups", None), "/signups");
    }
}
