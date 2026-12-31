use super::*;

pub(super) const SUMMARY: &str = concat!(
    r#"(SELECT jsonb_agg(to_jsonb(entry) ORDER BY entry.start,entry.id) FROM (
    SELECT t.id,t.start,t.subthread, p.title, p."allDay",t."parentId",
    ST_Y(p.location::geometry) AS latitude,ST_X(p.location::geometry) AS longitude,
    EXISTS(SELECT 1 FROM "ThreadWatch" w WHERE w."pinId"=t.id AND w."userId"=$2) AS watching
    FROM ("#,
    include_str!("../extra/thread.sql"),
    r#") t JOIN "Pin" p ON p.id=t.id
    WHERE NOT EXISTS (SELECT 1 FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=p."companyId")
      AND NOT EXISTS (SELECT 1 FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,p."userId"),(p."userId",$2)))
    ORDER BY (t.id=$1) DESC, t.start,t.id LIMIT 250
) AS entry)"#
);
pub(super) fn render(signals: &Value, current: i32, tz: Tz, origin: &str) -> String {
    let pins = items(signals, "thread");
    if pins.len() < 2 {
        return String::new();
    }
    let watching = pins.iter().any(|n| n["watching"] == true);
    let mut out = format!(
        r#"<section class="insight thread" aria-labelledby="thread-heading"><div class="thread-head"><h2 id="thread-heading">Thread</h2><button type="button" aria-pressed="{watching}" data-toggle="/api/pins/{current}/thread-watch">Watch this thread</button> {}
        <a href="/respond/{current}">Respond</a></div><ol tabindex="0" aria-label="Thread pins">"#,
        calendar::menu(origin, &format!("/thread/{current}")),
    );
    for (index, p) in pins.iter().enumerate() {
        let Ok(n) = i32::try_from(id(p)) else {
            continue;
        };
        let selected = if n == current {
            r#" aria-current="page""#
        } else {
            ""
        };
        let indent = if p["subthread"] == true {
            r#" class="branch""#
        } else {
            ""
        };
        let coords = if p["latitude"].is_number() && p["longitude"].is_number() {
            format!(
                r#" data-stop="{n}" data-lat="{}" data-lon="{}""#,
                p["latitude"], p["longitude"]
            )
        } else {
            String::new()
        };
        let zone = if p["allDay"] == true {
            chrono_tz::UTC
        } else {
            tz
        };
        let date = DateTime::parse_from_rfc3339(field(p, "start"))
            .map(|d| d.with_timezone(&zone).format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        let _ = write!(
            out,
            r#"<li{coords}{indent}><a href="{}"{selected}><span>{}</span><span dir="auto">{}<time>{date}</time></span></a></li>"#,
            esc(&href(p)),
            index + 1,
            esc(field(p, "title"))
        );
    }
    out.push_str("</ol></section>");
    out
}
#[test]
fn show_only_located_stops() {
    let signals = json!({"thread":[{"id":12,"latitude":10,"longitude":30,"title":"<one>"},{"id":13,"title":"two","watching":true}]});
    let html = render(&signals, 12, chrono_tz::UTC, "https://example.org");
    assert!(html.contains("/api/calendar/thread/12.ics"));
    assert!(html.contains(r#"data-stop="12""#));
    assert!(html.contains(r#"aria-current="page""#) && html.contains("&lt;one&gt;"));
    assert!(!html.contains("View pins"));
    assert!(html.contains(r#"aria-pressed="true""#));
    assert!(!html.contains(r#"data-stop="13""#));
    assert!(render(&Value::Null, 12, chrono_tz::UTC, "https://example.org").is_empty());
}
