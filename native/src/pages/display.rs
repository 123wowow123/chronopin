//! Public display choices only. Never serialize the settings table into HTML.
use super::*;
use axum::{extract::Request, middleware::Next};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[derive(Clone, Default)]
struct Options {
    slider: bool,
    mobile: bool,
    desktop: bool,
}

tokio::task_local! { static OPTIONS: Options; }

#[derive(Clone)]
pub(crate) struct DisplaySettings {
    app: App,
    cached: Arc<Mutex<Option<Cached>>>,
}
struct Cached {
    time: Instant,
    generation: Option<u64>,
    options: Options,
}
impl DisplaySettings {
    pub(crate) fn new(app: App) -> Self {
        Self {
            app,
            cached: Arc::default(),
        }
    }
    async fn load(&self, generation: Option<u64>) -> Result<Options> {
        // Coalesce concurrent first requests. Cache only the three booleans
        // and bound staleness when an administrator saves on another worker.
        let mut guard = self.cached.lock().await;
        // Never fill a new shared home generation with older display choices.
        if let Some(hit) = guard.as_ref()
            && hit.time.elapsed() < Duration::from_secs(5)
            && (generation.is_none() || generation == hit.generation)
        {
            return Ok(hit.options.clone());
        }
        let db = self.app.db().await?;
        let rows=db.query(r#"SELECT key,value FROM "AppSetting" WHERE key IN ('sliderTyping','timelineVideo')"#,&[]).await.map_err(crate::db_error)?;
        let mut opts = Options::default();
        for row in rows {
            let value = row.get::<_, Value>(1);
            match row.get::<_, &str>(0) {
                "sliderTyping" => opts.slider = value["enabled"] == true,
                "timelineVideo" => {
                    opts.mobile = value["mobile"] == true;
                    opts.desktop = value["desktop"] == true;
                }
                _ => {}
            }
        }
        *guard = Some(Cached {
            time: Instant::now(),
            generation,
            options: opts.clone(),
        });
        Ok(opts)
    }
}

pub(crate) async fn render(
    State(settings): State<DisplaySettings>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if req.method() == axum::http::Method::PUT
        && matches!(
            path,
            "/api/admin/timeline-video" | "/api/admin/slider-typing"
        )
    {
        let response = next.run(req).await;
        if response.status().is_success() {
            *settings.cached.lock().await = None;
        }
        return response;
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let mut page = parts.next().unwrap_or("");
    if locale::LANGUAGES.iter().any(|(lang, _)| *lang == page) {
        page = parts.next().unwrap_or("");
    }
    if req.method() != axum::http::Method::GET
        || !matches!(
            page,
            "" | "search" | "map" | "company" | "tag" | "person" | "on-this-day" | "pin"
        )
    {
        return next.run(req).await;
    }
    let generation = req
        .extensions()
        .get::<crate::home_cache::HomeGeneration>()
        .map(|g| g.0);
    let opts = settings.load(generation).await.unwrap_or_default();
    OPTIONS.scope(opts, next.run(req)).await
}
pub(super) fn attributes() -> String {
    OPTIONS
        .try_with(|options| {
            let mut attrs = String::new();
            if options.slider {
                attrs.push_str(" data-slider-typing");
            }
            if options.mobile {
                attrs.push_str(" data-video-mobile");
            }
            if options.desktop {
                attrs.push_str(" data-video-desktop");
            }
            attrs
        })
        .unwrap_or_default()
}
