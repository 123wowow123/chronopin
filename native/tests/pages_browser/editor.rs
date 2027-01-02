use super::pin_form;
use crate::pages::{account, analytics, notices, threads};
use std::{fs, process::Command};

#[test]
#[ignore = "requires a local Chrome binary, set CHROME_BIN"]
fn edit_and_preview() {
    let p = serde_json::json!({"id":123,"title":"Map pin","utcStartDateTime":"2026-05-01T00:00:00Z","description":"<b>First</b>","longFormSummary":r#"<p>Notes <cite data-ref="https://example.invalid/reference"></cite></p><table><caption>Results</caption><tbody><tr><th colspan="2" scope="row">Score</th></tr></tbody></table><iframe title="Media" src="https://media.invalid/clip"></iframe><ol start="4"><li><a href="/pin/123" title="Back">Back</a></li></ol>"#});
    let form = pin_form(&p, chrono_tz::UTC, None);
    let dir = std::env::temp_dir().join(format!("chronopin-browser-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("test.html");
    let mut doc = String::from(
        r#"<!doctype html><html><head><meta charset=utf-8><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline';"><style>.edit-map,.map-viewport{width:500px;height:300px}</style></head><body><output id="result"></output>"#,
    );
    doc.push_str(&form.replace("<script defer src=", "<script type='text/plain' data-src="));
    doc.push_str(r#"<details class="pin-map" data-lat="45" data-lon="0" data-track="null" data-shape="true" data-pin="123"><summary>Map</summary><div class="map-viewport"></div><div data-map-tools></div></details>"#);
    doc.push_str(&notices::bell(true));
    let preview = notices::list(
        &[serde_json::json!({"type":"pin","pinId":12,"pinTitle":"Example","read":false})],
        1,
    );
    doc.push_str(&format!(
        r#"<template id="notice-fixture">{preview}</template>"#
    ));
    // Historical series appear beneath the pin title. Model comparisons
    // and the shared chart script are in the sidebar.
    let sample = serde_json::json!({"id":123,"series":[{}]});
    let signals = serde_json::json!({"analytics":{"comparison":[
        {"name":"Sample","pinId":123,"date":"2025-01-02","params":7,"days":2},
        {"name":"Peer","pinId":124,"date":"2026-01-02","params":21,"days":10}
    ]}});
    doc.push_str(&analytics::after_title(&sample, &signals));
    doc.push_str(
        &analytics::render(&sample, &signals)
            .replace("<script defer src=", "<script type='text/plain' data-src="),
    );
    doc.push_str(&threads::render(&serde_json::json!({"thread":[{"id":123,"latitude":45,"longitude":0,"title":"Start"},{"id":124,"latitude":46,"longitude":1,"title":"Finish"}]}),123,chrono_tz::UTC,"https://www.chronopin.com"));
    doc.push_str(
        &account::notification_controls(123, true, false)
            .replace("<script defer src=", "<script type='text/plain' data-src="),
    );
    doc.push_str(r#"<div data-stock-alerts="123"><details data-price="QRS"><summary>QRS <span data-quote="QRS"></span></summary><div data-move-list="QRS"></div><div data-prices><button>Load</button><span role=status></span></div></details></div>"#);
    doc.push_str(&analytics::market_panels(
        &serde_json::json!({"id":123,"sourceUrl":"https://polymarket.com/event/example"}),
        true,
    ));
    for script in [
        include_str!("../../static/vendor/leaflet.js"),
        include_str!("mock.js"),
        include_str!("../../static/timeline.js"),
        include_str!("../../static/notices.js"),
        include_str!("../../static/series.js"),
        include_str!("../../static/alerts.js"),
        include_str!("../../static/forms.js"),
        include_str!("../../static/map-tools.js"),
        include_str!("../../static/pin-editor.js"),
        include_str!("editor.js"),
    ] {
        doc.push_str("<script>");
        doc.push_str(&script.replace("</script>", r"<\/script>"));
        doc.push_str("\n</script>");
    }
    fs::write(&file, doc).unwrap();
    let output =
        Command::new(std::env::var("CHROME_BIN").unwrap_or_else(|_| "google-chrome".into()))
            .args([
                "--headless",
                // Ephemeral profiles must not request the owner's macOS login keychain.
                #[cfg(target_os = "macos")]
                "--use-mock-keychain",
                "--disable-extensions",
                "--disable-background-networking",
                "--disable-component-update",
                "--no-first-run",
                "--disable-sync",
                "--disable-default-apps",
                "--virtual-time-budget=5000",
                "--dump-dom",
            ])
            .arg(format!("--user-data-dir={}", dir.join("profile").display()))
            .arg(url::Url::from_file_path(file).unwrap().as_str())
            .output()
            .unwrap();
    fs::remove_dir_all(dir).unwrap();
    let dom = String::from_utf8_lossy(&output.stdout);
    let result = dom
        .split_once("<output id=\"result\">")
        .and_then(|(_, t)| t.split_once("</output>"))
        .map(|(s, _)| s)
        .unwrap_or("page did not load");
    assert_eq!(
        result,
        "PASS",
        "{}",
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(500)
            .collect::<String>()
    );
}

#[test]
#[ignore = "requires a local Chrome binary, set CHROME_BIN"]
fn chat_inbox_and_conversations() {
    let dir = std::env::temp_dir().join(format!("chronopin-chat-browser-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut url = url::Url::from_file_path(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages_browser/chat.html"),
    )
    .unwrap();
    for query in [None, Some("inbox"), Some("before=4")] {
        url.set_query(query);
        let output =
            Command::new(std::env::var("CHROME_BIN").unwrap_or_else(|_| "google-chrome".into()))
                .args([
                    "--headless",
                    // Ephemeral profiles must not request the owner's macOS login keychain.
                    #[cfg(target_os = "macos")]
                    "--use-mock-keychain",
                    "--disable-extensions",
                    "--disable-background-networking",
                    "--disable-component-update",
                    "--no-first-run",
                    "--disable-sync",
                    "--disable-default-apps",
                    "--virtual-time-budget=5000",
                    "--dump-dom",
                ])
                .arg(format!("--user-data-dir={}", dir.display()))
                .arg(url.as_str())
                .output()
                .unwrap();
        let dom = String::from_utf8_lossy(&output.stdout);
        let result = dom
            .split_once("<title>")
            .and_then(|(_, t)| t.split_once("</title>"))
            .map(|(s, _)| s)
            .unwrap_or("page did not load");
        if !output.status.success() || result != "PASS" {
            let _ = fs::remove_dir_all(&dir);
            panic!("Chat {query:?}: {result}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
