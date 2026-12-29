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
pub(super) fn providers(body: &mut String) {
    for provider in crate::auth::providers() {
        let name = match provider {
            "google" => "Google",
            "apple" => "Apple",
            "facebook" => "Facebook",
            "alibaba" => "Alibaba",
            "alibabacn" => "Alibaba China",
            _ => continue,
        };
        let _ = write!(
            body,
            r#"<p><a class="oauth" href="/auth/{provider}">Continue with {name}</a></p>"#
        );
    }
}
pub(super) async fn login(Query(params): Query<Params>) -> Html<String> {
    let next = destination(&params);
    let mut body = format!(
        r#"<section class="prose account" data-landing="{}"><h1>Welcome back</h1><p><a href="{}">Create an account</a></p>"#,
        esc(&next),
        link("/signup", &next)
    );
    if params.get("limited").is_some_and(|v| v == "1") {
        body.push_str(r#"<p role="status">Sign in to keep browsing pins.</p>"#);
    }
    if params.contains_key("oauth") {
        body.push_str(r#"<p role="alert">Provider sign-in was unavailable. Try again or sign in with email.</p>"#);
    }
    body.push_str(r#"<form id="login" method="post" action="/auth/local"><label>Email<input type="email" name="email" maxlength="254" autocomplete="username" required></label><label>Password<input type="password" name="password" autocomplete="current-password" required></label><button disabled>Sign in</button><p role="alert"></p></form><noscript>Enable JavaScript to sign in.</noscript>"#);
    providers(&mut body);
    body.push_str("</section>");
    doc("Sign in", "", &body)
}
#[cfg(test)]
mod tests {
    use super::*;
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
