use super::*;
use std::collections::{HashMap, HashSet};

pub(super) const SUMMARY: &str = concat!(
    r#"(SELECT jsonb_agg(to_jsonb(entry) ORDER BY entry.start,entry.id) FROM (
    SELECT t.id,t.start,t.subthread, p.title, p."allDay",t."parentId",p."userId",u."userName",p."dateConfidence",
    p."episodeCount",p."episodeStatus",
    (SELECT jsonb_agg(jsonb_build_object('source',r.source,'score',r.score,'scoreMax',r."scoreMax") ORDER BY r.id)
      FROM "PinRating" r WHERE r."pinId"=t.id) AS ratings,
    CASE WHEN coalesce((SELECT "showCardStockPrices" FROM "User" WHERE id=$2),true)
      THEN (SELECT price.price::float8 FROM "PinTicker" ticker
        LEFT JOIN "PinTickerPrice" price ON price."pinTickerId"=ticker.id AND price.kind='start'
          AND price."utcStartDateTime"=t.start
        WHERE ticker."pinId"=t.id AND ticker.relation='company' AND ticker."utcRemovedDateTime" IS NULL
        ORDER BY ticker.id LIMIT 1) END AS "startPrice",
    ST_Y(p.location::geometry) AS latitude,ST_X(p.location::geometry) AS longitude,
    EXISTS(SELECT 1 FROM "ThreadWatch" w WHERE w."pinId"=t.id AND w."userId"=$2) AS watching
    FROM ("#,
    include_str!("../extra/thread.sql"),
    r#") t JOIN "Pin" p ON p.id=t.id
    LEFT JOIN "User" u ON u.id=p."userId" AND u."utcDeletedDateTime" IS NULL
    WHERE NOT EXISTS (SELECT 1 FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=p."companyId")
      AND NOT EXISTS (SELECT 1 FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,p."userId"),(p."userId",$2)))
) AS entry)"#
);
// SUMMARY returns siblings oldest first. Walk the visible tree parent first.
// A split restarts the numbering. A single main-line response keeps counting
// even if one or more side threads branch off the same pin.
fn reading_order(pins: &[Value]) -> Vec<(&Value, usize, usize)> {
    let ids: HashSet<_> = pins.iter().map(id).collect();
    let mut children: HashMap<i64, Vec<&Value>> = HashMap::new();
    let mut roots = Vec::new();
    for pin in pins {
        if let Some(parent) = pin["parentId"]
            .as_i64()
            .filter(|parent| ids.contains(parent))
        {
            children.entry(parent).or_default().push(pin);
        } else {
            roots.push(pin);
        }
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(pins.len());
    // Fall back to the original order for disconnected cycles.
    for root in roots.into_iter().chain(pins) {
        if seen.contains(&id(root)) {
            continue;
        }
        let mut stack = vec![(root, 0, 1)];
        while let Some((pin, level, number)) = stack.pop() {
            if !seen.insert(id(pin)) {
                continue;
            }
            rows.push((pin, level, number));
            if let Some(replies) = children.get(&id(pin)) {
                let fork = replies.iter().filter(|r| r["subthread"] != true).count() > 1;
                for &reply in replies.iter().rev() {
                    let branch = fork || reply["subthread"] == true;
                    stack.push((
                        reply,
                        level + usize::from(branch),
                        if branch { 1 } else { number + 1 },
                    ));
                }
            }
        }
    }
    rows
}

fn metadata(out: &mut String, pin: &Value) {
    if let Some(price) = pin["startPrice"].as_f64() {
        let _ = write!(
            out,
            r#"<span class="thread-price">start was ${price:.2}</span>"#
        );
    }
    let mut scores = items(pin, "ratings").iter().filter_map(|rating| {
        let score = rating["score"].as_f64()?;
        let max = rating["scoreMax"].as_f64()?;
        let name = field(rating, "source").to_ascii_lowercase();
        (max > 0. && !name.ends_with("forecast")).then_some((score, max, name))
    });
    if let Some((score, max, name)) = scores.next() {
        let (sum, count) = scores.fold((score / max, 1usize), |(sum, count), (score, max, _)| {
            (sum + score / max, count + 1)
        });
        let label = if count > 1 {
            format!("{}%", (100. * sum / count as f64).round())
        } else if max == 100. && matches!(name.as_str(), "rotten tomatoes" | "anilist" | "steam") {
            format!("{}%", score.round())
        } else {
            format!("{score}/{max}")
        };
        let _ = write!(
            out,
            r#"<span class="thread-rating"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="m12 2 3 6.5 7 1-5 5 1 7-6-3.5-6 3.5 1-7-5-5 7-1Z"/></svg>{label}</span>"#
        );
    }
    if let Some(n) = pin["episodeCount"].as_u64().filter(|n| *n > 0) {
        let word = if n == 1 { "episode" } else { "episodes" };
        let status = match field(pin, "episodeStatus") {
            "planned" => " planned",
            "ongoing" => " so far",
            _ => "",
        };
        let _ = write!(
            out,
            r#"<span class="thread-chip"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 4l14 8-14 8Z"/></svg>{n} {word}{status}</span>"#
        );
    }
}

pub(super) fn render(signals: &Value, current: i32, tz: Tz, origin: &str) -> String {
    let pins = items(signals, "thread");
    if pins.is_empty() {
        return String::new();
    }
    let watching = pins.iter().any(|n| n["watching"] == true);
    let watch_label = if watching {
        "Stop watching this thread"
    } else {
        "Watch this thread"
    };
    let mut out = format!(
        r#"<section class="insight thread" aria-labelledby="thread-heading"><div class="thread-head"><div><h2 id="thread-heading">Thread</h2><span class="thread-watch"><button type="button" aria-pressed="{watching}" data-toggle="/api/pins/{current}/thread-watch" title="{watch_label}">{watch_label}</button><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/></svg></span>{}</div>
        <a href="/respond/{current}">Respond to this Pin</a></div>"#,
        calendar::menu(origin, &format!("/thread/{current}")),
    );
    if signals["manageThread"] == true
        && let Some(pin) = pins.iter().find(|item| item["id"] == current)
    {
        let _ = write!(
            out,
            r#"<div class="thread-editor" data-manage-thread="{current}" hidden>"#
        );
        if pin["parentId"].is_number() {
            let (next, label) = if pin["subthread"] == true {
                (false, "Put back on the main thread")
            } else {
                (true, "Make this a subthread")
            };
            let _ = write!(
                out,
                r#"<button type="button" data-subthread="{next}">{label}</button><p>Subthreads are indented under the pin they answer and have their own numbering.</p>"#
            );
        }
        out.push_str(r#"<p role="alert" hidden></p></div>"#);
    }
    out.push_str(r#"<ol tabindex="0" aria-label="Thread pins">"#);
    let mut previous = None;
    for (p, level, number) in reading_order(pins) {
        let Ok(n) = i32::try_from(id(p)) else {
            continue;
        };
        let selected = if n == current {
            r#" aria-current="page""#
        } else {
            ""
        };
        let level = level.min(4);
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
            r#"<li data-thread-row="{number}"{coords} style="padding-inline-start:{}px">"#,
            level * 16
        );
        for i in 0..level {
            let _ = write!(
                out,
                r#"<i aria-hidden="true" style="inset-inline-start:{}px"></i>"#,
                i * 16 + 8
            );
        }
        let _ = write!(
            out,
            r#"<a href="{}"{selected}><span>{number}</span><span><span dir="auto">{}</span><span class="thread-meta">"#,
            esc(&href(p)),
            esc(field(p, "title"))
        );
        metadata(&mut out, p);
        if p["dateConfidence"] == "cancelled" {
            out.push_str(r#"<span class="thread-cancelled">Cancelled</span>"#);
        } else if !date.is_empty() {
            let _ = write!(
                out,
                r#"<time datetime="{}" data-all-day="{}" title="{date}">{date}</time>"#,
                esc(field(p, "start")),
                p["allDay"] == true
            );
        }
        let user = p["userId"].as_i64();
        if user.is_some() && previous.is_some_and(|prior| prior != user) {
            let name = p["userName"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or("Author changed");
            let _ = write!(out, r#"<span class="thread-chip">{}</span>"#, esc(name));
        }
        previous = Some(user);
        out.push_str("</span></span></a></li>");
    }
    out.push_str("</ol></section>");
    out
}
#[test]
fn a_pin_without_replies_still_offers_the_first_response() {
    let single = json!({"thread":[{"id":12,"title":"First post"}]});
    let html = render(&single, 12, chrono_tz::UTC, "https://example.org");
    assert_eq!(html.matches("data-thread-row").count(), 1);
    assert!(html.contains(r#"href="/respond/12""#));
    assert!(html.contains("/api/pins/12/thread-watch"));
    assert!(html.contains("/api/calendar/thread/12.ics"));
    assert!(html.contains(r#"aria-current="page""#));
    assert!(
        render(
            &json!({"thread":[]}),
            12,
            chrono_tz::UTC,
            "https://example.org"
        )
        .is_empty()
    );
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

#[test]
fn branches_restart_but_a_single_main_reply_keeps_counting() {
    let pins = json!([
        {"id":2,"parentId":1,"subthread":true,"userId":9,"userName":"<Bob>","startPrice":74.26},
        {"id":1,"userId":7},
        {"id":3,"parentId":1,"ratings":[{"score":8,"scoreMax":10,"source":"IMDb"}]},
        {"id":4,"parentId":2,"episodeCount":2,"episodeStatus":"ongoing"},
        {"id":5,"parentId":3,"dateConfidence":"cancelled"},
        {"id":6,"parentId":3}
    ]);
    let order = reading_order(pins.as_array().unwrap())
        .into_iter()
        .map(|(pin, level, number)| (id(pin), level, number))
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        [
            (1, 0, 1),
            (2, 1, 1),
            (4, 1, 2),
            (3, 0, 2),
            (5, 1, 1),
            (6, 1, 1)
        ]
    );
    let html = render(
        &json!({"thread":pins}),
        3,
        chrono_tz::UTC,
        "https://example.org",
    );
    for expected in [
        "&lt;Bob&gt;",
        "start was $74.26",
        "8/10",
        "2 episodes so far",
        "Cancelled",
        "Respond to this Pin",
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    assert!(!html.contains("<Bob>"));
}

#[test]
fn branch_markers_match_the_list_and_only_editors_get_controls() {
    let mut signals = json!({"thread":[
        {"id":1,"title":"Start"},
        {"id":2,"title":"Reply","parentId":1,"latitude":12,"longitude":20},
        {"id":3,"title":"Branch","parentId":2,"subthread":true,"latitude":22,"longitude":21}
    ]});
    let render_pin =
        |signals: &Value, pin| render(signals, pin, chrono_tz::UTC, "https://example.org");
    let guest = render_pin(&signals, 3);
    assert!(guest.contains(r#"data-thread-row="2" data-stop="2""#));
    assert!(guest.contains(r#"data-thread-row="1" data-stop="3""#));
    assert!(!guest.contains("data-manage-thread"));
    signals["manageThread"] = json!(true);
    assert!(render_pin(&signals, 3).contains(r#"data-subthread="false""#));
    assert!(render_pin(&signals, 2).contains(r#"data-subthread="true""#));
    assert!(!render_pin(&signals, 1).contains("data-subthread"));
}

#[test]
fn cycles_and_filtered_parents_do_not_duplicate_or_lose_rows() {
    let pins = json!([{"id":1,"parentId":2},{"id":2,"parentId":1},{"id":3,"parentId":88}]);
    assert_eq!(reading_order(pins.as_array().unwrap()).len(), 3);
}
