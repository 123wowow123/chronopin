use super::*;
use crate::media::import::{address, bounded};
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::LazyLock;
use url::Url;
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/youtube/transcript", get(youtube))
        .route("/api/podcasts/transcript", get(podcast))
}
include!("../bin/jobs/sources/captions.rs");
async fn youtube(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    auth::limit(format!("transcript:{uid}"), 60, 60)?;
    Ok(private(
        video(
            q.get("url").ok_or(BAD)?,
            q.get("lang").filter(|s| !s.is_empty()).map(String::as_str),
        )
        .await?,
    ))
}
async fn podcast(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    let uid = actor(&app, &h, false).await?;
    {
        let mut db = app.pool.get().await.map_err(db_error)?;
        let tx = db.transaction().await.map_err(db_error)?;
        crate::author::rights(&tx, uid, true).await?;
    }
    auth::limit(format!("transcript:{uid}"), 60, 60)?;
    Ok(private(
        episode(
            q.get("url").ok_or(BAD)?,
            q.get("lang").filter(|s| !s.is_empty()).map(String::as_str),
        )
        .await?,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracks_and_segments() {
        assert_eq!(
            video_id("https://youtu.be/abcdef12345?t=1").as_deref(),
            Some("abcdef12345")
        );
        assert!(video_id("https://other.invalid/watch?v=abcdef12345").is_none());
        let tracks = [
            json!({"languageCode":"en","kind":"asr"}),
            json!({"languageCode":"en-US"}),
            json!({"languageCode":"en"}),
        ];
        assert_eq!(choose(&tracks, None), Some(&tracks[2]));
        assert!(choose(&tracks, Some("es")).is_none());
        let rows = timed(r#"<p t="1050" d="500"><s>one</s> &amp; two</p>"#);
        assert_eq!(rows[0]["text"], "one & two");
        assert_eq!(rows[0]["start"], 1.05);
    }
    #[test]
    fn feed_language_and_types() {
        let xml = r#"<item><guid>other</guid><title>Test</title></item><item><guid>one</guid><podcast:transcript url="https://example.invalid/es" type="text/vtt" language="es"/><podcast:transcript url="https://example.invalid/en" type="text/plain" language="en-GB"/></item>"#;
        assert_eq!(
            link(xml, &json!({"guid":"one","title":"Test"}), "en").unwrap()["language"],
            "en-GB"
        );
        assert_eq!(
            parse("WEBVTT\n\n00:00:03.000 --> 00:00:04.500\nHello", "text/vtt")[0]["duration"],
            1.5
        );
        assert_eq!(parse("Lisa: Hi", "text/plain")[0]["speaker"], "Lisa");
        assert_eq!(
            parse(
                r#"{"segments":[{"body":"one"},{"body":"two"}]}"#,
                "application/json"
            )[0]["text"],
            "one two"
        );
    }
}
