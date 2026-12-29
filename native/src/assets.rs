//! Serve the fixed public asset set. Never derive a disk path from request input.
use crate::App;
use axum::{
    Router,
    http::{StatusCode, Uri},
    response::Redirect,
    routing::{any, get},
};
use std::path::PathBuf;
const ASSETS: &[&str] = &[
    "ads.txt",
    "ads/abracadabra.png",
    "ads/example-bagels.png",
    "ads/marshall.png",
    "apple-touch-icon.png",
    "apps/pachi-dodgeball/index.html",
    "apps/pachi-dodgeball/privacy.html",
    "apps/rescue-veggies/icon.png",
    "apps/rescue-veggies/privacy.html",
    "apps/rescue-veggies/site.css",
    "apps/rescue-veggies/support.html",
    "icons/badge-96.png",
    "icons/icon-192.png",
    "icons/icon-512.png",
    "icons/icon-maskable-512.png",
    "jinsei/board.js",
    "jinsei/dawn.png",
    "jinsei/flight.js",
    "jinsei/index.html",
    "jinsei/physics.mjs",
    "platforms/switch.svg",
    "platforms/windows.svg",
    "platforms/xbox.svg",
    "privacy.html",
    "sw.js",
    "termsofservice.html",
];
// Match the previously published extensionless URLs without accepting arbitrary files.
fn aliases(name: &str) -> &'static [&'static str] {
    match name {
        "jinsei/index.html" => &["/jinsei", "/jinsei/"],
        "apps/pachi-dodgeball/index.html" => &["/apps/pachi-dodgeball", "/apps/pachi-dodgeball/"],
        "apps/pachi-dodgeball/privacy.html" => &["/apps/pachi-dodgeball/privacy"],
        _ => &[],
    }
}

const OLD_PAGES: &[(&str, &str)] = &[
    ("/watch", "/"),
    ("/following", "/profile/following"),
    ("/preferences", "/profile/preferences"),
    ("/settings", "/profile/password"),
];

fn permanent(path: &str, uri: &Uri) -> Redirect {
    match uri.query() {
        Some(query) => Redirect::permanent(&format!("{path}?{query}")),
        None => Redirect::permanent(path),
    }
}

async fn legacy_app(uri: Uri) -> Result<Redirect, StatusCode> {
    // The authority is never copied. Validate the decoded path for traversal,
    // then use the original path to retain legitimate escapes.
    let decoded = percent_encoding::percent_decode_str(uri.path())
        .decode_utf8()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if decoded.contains('\\')
        || decoded.chars().any(char::is_control)
        || decoded.split('/').any(|part| matches!(part, "." | ".."))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(permanent(&format!("/apps{}", uri.path()), &uri))
}

pub fn routes() -> Router<App> {
    let mut r = Router::new();
    for &name in ASSETS {
        let mime = match name.rsplit('.').next().unwrap_or_default() {
            "png" => "image/png",
            "svg" => "image/svg+xml",
            "html" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" | "mjs" => "text/javascript; charset=utf-8",
            "txt" => "text/plain; charset=utf-8",
            _ => continue,
        };
        let handler = move || async move {
            let path = std::env::var_os("CHRONOPIN_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join("public")
                .join(name);
            let bytes = tokio::fs::read(path)
                .await
                .map_err(|_| StatusCode::NOT_FOUND)?;
            Ok::<_, StatusCode>((
                [
                    ("content-type", mime),
                    ("x-content-type-options", "nosniff"),
                ],
                bytes,
            ))
        };
        r = r.route(&format!("/{name}"), get(handler));
        for &alias in aliases(name) {
            r = r.route(alias, get(handler));
        }
    }
    for &(old, new) in OLD_PAGES {
        r = r.route(
            old,
            any(move |uri: Uri| async move { permanent(new, &uri) }),
        );
    }
    for prefix in ["/pachi-dodgeball", "/rescue-veggies"] {
        r = r
            .route(prefix, any(legacy_app))
            .route(&format!("{prefix}/"), any(legacy_app))
            .route(&format!("{prefix}/{{*tail}}"), any(legacy_app));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::header, response::IntoResponse};

    fn check(redirect: Redirect, expected: &str) {
        let response = redirect.into_response();
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], expected);
    }

    #[test]
    fn asset_aliases_are_fixed() {
        let _router = routes();
        for (url, file) in [
            ("/jinsei", "jinsei/index.html"),
            ("/jinsei/", "jinsei/index.html"),
            ("/apps/pachi-dodgeball", "apps/pachi-dodgeball/index.html"),
            ("/apps/pachi-dodgeball/", "apps/pachi-dodgeball/index.html"),
            (
                "/apps/pachi-dodgeball/privacy",
                "apps/pachi-dodgeball/privacy.html",
            ),
        ] {
            assert!(ASSETS.contains(&file) && aliases(file).contains(&url));
        }
        assert!(aliases("unknown/index.html").is_empty());
    }

    #[tokio::test]
    async fn legacy_urls_keep_paths_and_queries_local() {
        for (old, new) in [
            ("/pachi-dodgeball", "/apps/pachi-dodgeball"),
            (
                "/pachi-dodgeball/privacy?from=app%20store",
                "/apps/pachi-dodgeball/privacy?from=app%20store",
            ),
            (
                "/rescue-veggies/support.html",
                "/apps/rescue-veggies/support.html",
            ),
            (
                "https://example.invalid/rescue-veggies/privacy.html?next=//other.test",
                "/apps/rescue-veggies/privacy.html?next=//other.test",
            ),
        ] {
            check(legacy_app(old.parse().unwrap()).await.unwrap(), new);
        }
        for bad in [
            "/pachi-dodgeball/%2e%2e/login",
            "/rescue-veggies/%5c%5cother.test",
            "/rescue-veggies/%0aother",
        ] {
            assert!(legacy_app(bad.parse().unwrap()).await.is_err());
        }
        for &(old, new) in OLD_PAGES {
            check(
                permanent(new, &format!("{old}?q=1").parse().unwrap()),
                &format!("{new}?q=1"),
            );
        }
    }
}
