//! Serve the fixed public asset set. Never derive a disk path from request input.
use crate::App;
use axum::{Router, http::StatusCode, routing::get};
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
        if let Some(dir) = name.strip_suffix("index.html") {
            r = r.route(&format!("/{dir}"), get(handler));
        }
    }
    r
}
