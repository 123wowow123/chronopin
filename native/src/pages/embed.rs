use super::*;
use crate::db_error;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/embed", get(docs))
        .route("/embed/pin/{id}", get(widget))
        .route(
            "/embed/widget.js",
            get(|| async {
                let mut res = asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/widget.js"),
                );
                res.headers_mut().insert(
                    header::ACCESS_CONTROL_ALLOW_ORIGIN,
                    header::HeaderValue::from_static("*"),
                );
                res
            }),
        )
        .route(
            "/assets/countdown.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/countdown.js"),
                )
            }),
        )
}

fn options(p: &Params) -> (&'static str, &'static str, i32) {
    let (view, height) = if p.get("view").is_some_and(|s| s == "thread") {
        ("thread", 420)
    } else {
        ("countdown", 190)
    };
    let theme = match p.get("theme").map(String::as_str) {
        Some("dark") => "dark",
        Some("light") => "light",
        _ => "auto",
    };
    (view, theme, height)
}

async fn docs(State(app): State<App>, Query(p): Query<Params>) -> Result<Html<String>> {
    let (view, theme, height) = options(&p);
    let n = match p.get("pin") {
        Some(raw) => raw.parse::<i32>().ok().filter(|n| *n > 0).ok_or(BAD)?,
        None => {
            let db = app.db().await?;
            db.query_opt(r#"SELECT id FROM "Pin" WHERE "utcDeletedDateTime" IS NULL ORDER BY "utcStartDateTime">now() DESC,abs(extract(epoch FROM ("utcStartDateTime"-now()))),id LIMIT 1"#,&[]).await.map_err(db_error)?.map(|r|r.get(0)).unwrap_or(1)
        }
    };
    let base = app.origin.trim_end_matches('/');
    let url = format!("{base}/embed/pin/{n}?view={view}&amp;theme={theme}");
    let frame = format!(
        r#"<iframe src="{url}" width="100%" height="{height}" style="border:0;max-width:520px" loading="lazy" title="Chronopin"></iframe>"#
    );
    let script = format!(
        r#"<div class="chronopin-embed" data-pin="{n}" data-view="{view}" data-theme="{theme}"><a href="{base}/pin/{n}">View on Chronopin</a></div>
<script async src="{base}/embed/widget.js"></script>"#
    );
    let mut out = format!(
        r#"<section class="prose document embed-doc"><h1>Embed widget</h1>
        <p>Put a live countdown to any pin, or the whole thread it belongs to, on your blog, newsletter archive or news site. The widget updates itself and links back to the pin page, where you can check the sources and how certain the date is.</p>
        <h2>Quick start</h2><ul><li>Open a pin and find its number. For example, <code>chronopin.com/pin/<b>123</b>/title</code> is pin 123.</li>
        <li>Preview your pin below. Copy either snippet into your website where you want the widget to appear.</li></ul>
        <p>Live example for <a href="/pin/{n}">pin {n}</a></p>"#
    );
    let _ = write!(
        out,
        r#"<iframe src="/embed/pin/{n}?view={view}&amp;theme={theme}" width="100%" height="{height}" title="Widget preview"></iframe>
        <div class="account"><h2>Customize the widget</h2><form><label>Pin ID<input type="number" name="pin" min="1" required value="{n}"></label>"#
    );
    for (key, selected, values) in [
        ("view", view, "countdown thread"),
        ("theme", theme, "auto dark light"),
    ] {
        let _ = write!(out, r#"<label>{key}<select name="{key}">"#);
        for v in values.split_whitespace() {
            let _ = write!(
                out,
                "<option{}>{v}</option>",
                if v == selected { " selected" } else { "" }
            );
        }
        out.push_str("</select></label>");
    }
    let _ = write!(
        out,
        r#"<button>Preview</button></form></div><h2 id="script-snippet">Script snippet (recommended)</h2><p>The script keeps the widget at the right height as its contents change.</p><textarea aria-labelledby="script-snippet" readonly rows="6">{}</textarea><h2 id="iframe-snippet">HTML iframe</h2><p>Use this version on sites that accept HTML but block external scripts.</p><textarea aria-labelledby="iframe-snippet" readonly rows="5">{}</textarea></section>"#,
        esc(&script),
        esc(&frame)
    );
    Ok(doc("Embed widget", "", &out))
}

fn widget_link(p: &Value) -> String {
    let at = field(p, "utcStartDateTime");
    format!(
        r#"<a href="{}?utm_source=embed&amp;utm_medium=widget" target="_blank" rel="noopener noreferrer">{}</a><time>{}</time>"#,
        href(p),
        esc(field(p, "title")),
        esc(&at.replace('T', " ").replace(".000Z", " UTC"))
    )
}

async fn widget(
    State(app): State<App>,
    Path(n): Path<i32>,
    Query(p): Query<Params>,
) -> Result<Response> {
    let (view, theme, _) = options(&p);
    let lang = p.get("lang").map(String::as_str);
    let mut html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Chronopin</title>
    <style>body{{margin:0;padding:16px;font:14px/1.4 system-ui;background:#141820;color:#e8edf7}}a{{color:inherit;text-decoration:none;font-size:17px;font-weight:600}}a:hover{{text-decoration:underline}}time{{display:block;font-size:13px;opacity:.8;margin:4px 0 10px}}strong{{font-size:26px;font-variant-numeric:tabular-nums}}footer{{margin-top:10px}}footer a{{font-size:14px;color:#6ca4f0}}.light{{background:white;color:#152336}}@media(prefers-color-scheme:light){{.auto{{background:white;color:#152336}}}}</style>
    <script defer src="/assets/countdown.js"></script></head><body class="{theme}">"#
    );
    let status = match timeline::detail_for(&app, n, 0, lang).await {
        Ok(pin) => {
            if view == "thread" {
                let db = app.db().await?;
                let sql = format!(
                    r#"SELECT id FROM ({}) pins ORDER BY start,id LIMIT 8"#,
                    include_str!("../extra/thread.sql")
                );
                let ids = db
                    .query(&sql, &[&n])
                    .await
                    .map_err(db_error)?
                    .into_iter()
                    .map(|r| r.get::<_, i32>(0))
                    .collect::<Vec<_>>();
                drop(db);
                for item in search::cards(&app, &ids, 0, lang).await? {
                    html.push_str(&widget_link(&item));
                }
            } else {
                html.push_str(&widget_link(&pin));
                let _ = write!(
                    html,
                    r#"<strong data-countdown="{}"></strong>"#,
                    esc(field(&pin, "utcStartDateTime"))
                );
            }
            StatusCode::OK
        }
        Err(MISSING) => {
            html.push_str("<p>This pin is unavailable.</p>");
            MISSING
        }
        Err(e) => return Err(e),
    };
    html.push_str(r#"<footer><a target="_blank" rel="noopener noreferrer" href="/">Chronopin</a></footer></body></html>"#);
    Ok((
        status,
        [
            ("content-security-policy", "frame-ancestors *"),
            ("referrer-policy", "strict-origin-when-cross-origin"),
            ("cache-control", "public, max-age=300"),
        ],
        Html(html),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widgets_use_only_known_options() {
        let p = Params::from([
            ("view".into(), "thread".into()),
            ("theme".into(), "bad".into()),
        ]);
        assert_eq!(options(&p), ("thread", "auto", 420));
        let html = widget_link(&json!({"id":8,"title":"<script>"}));
        assert!(!html.contains("<script>"));
        assert!(html.contains("utm_source=embed"));
    }
}
