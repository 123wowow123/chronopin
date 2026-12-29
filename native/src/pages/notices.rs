use super::*;

const TYPES: &[(&str, &str)] = &[
    ("follow", "New follower"),
    ("comment", "New comment"),
    ("reply", "New reply"),
    ("reference", "New source"),
    ("pin", "New pin"),
    ("company", "Company news"),
    ("companyUpdate", "Company updates"),
    ("today", "Today"),
    ("soon", "Starting soon"),
    ("start", "Starting now"),
    ("update", "Pin updated"),
    ("thread", "Thread activity"),
    ("search", "Search alerts"),
    ("ticker", "Stock alert"),
    ("move", "Price change"),
    ("trade", "Watched trades"),
];

pub(super) fn filter(p: &Params) -> Option<&'static str> {
    let k = p.get("type")?;
    TYPES.iter().find(|(key, _)| key == k).map(|x| x.0)
}
pub(super) fn selector(kind: Option<&str>) -> String {
    let mut out = String::from(
        r#"<form method="get" class="notice-filter"><select name="type" aria-label="Notifications"><option value="">All notifications</option>"#,
    );
    for &(k, name) in TYPES {
        let selected = if Some(k) == kind { " selected" } else { "" };
        let _ = write!(out, r#"<option value="{k}"{selected}>{name}</option>"#);
    }
    out.push_str("</select><button>Filter</button></form>");
    out
}

pub(super) fn bell(credentials: bool) -> &'static str {
    if !credentials {
        return "";
    }
    r#"<details id="inbox"><summary aria-label="Notifications"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20a2 2 0 0 0 4 0"/></svg><span hidden></span></summary><div class="inbox-panel"><nav><a href="/notifications">All notifications</a><a href="/profile/notifications">Settings</a></nav><div id="inbox-items" aria-live="polite"></div></div></details>"#
}
pub(super) async fn preview(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &h).await?;
    if viewer <= 0 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let result = crate::notifications::entries(&app, viewer, zone(&h).name(), None, 8, 0).await?;
    let html = list(
        items(&result, "notifications"),
        result["unreadCount"].as_i64().unwrap_or_default(),
    );
    Ok((
        [("cache-control", "private, no-store")],
        locale::render(html),
    )
        .into_response())
}

pub(super) fn list(data: &[Value], unread: i64) -> String {
    let mut out = format!(r#"<div class="notices" data-unread="{unread}">"#);
    if unread > 0 {
        out.push_str(r#"<button type="button" data-read-all>Mark all as read</button><span role="status"></span>"#);
    }
    if data.is_empty() {
        out.push_str("<p>No notifications.</p>");
    }
    let mut day = "";
    for n in data {
        let date = field(n, "groupDay");
        if day != date {
            day = date;
            let _ = write!(out, "<h2><time>{}</time></h2>", esc(day));
        }
        let kind = field(n, "type");
        let event = TYPES
            .iter()
            .find(|x| x.0 == kind)
            .map(|x| x.1)
            .unwrap_or("Notifications");
        let new = if n["read"] == false {
            "<strong data-new>New</strong> "
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<article class="notice">{new}<span class="notice-type">{event}</span>"#
        );
        let actor = &n["actor"];
        let user = field(actor, "userName");
        let company = field(n, "companyName");
        let name = field(n, "personName");
        let subject = match kind {
            "company" | "companyUpdate" if !company.is_empty() => Some((
                format!("/company/{}", component(&topic_slug(company))),
                company,
            )),
            "trade" if !name.is_empty() => Some(("/notifications/trades".to_owned(), name)),
            "search" => Some((
                format!("/search?q={}", component(field(n, "searchQuery"))),
                field(n, "searchName"),
            )),
            "ticker" | "move" if !field(n, "ticker").is_empty() => Some((
                format!(
                    "/search?q={}",
                    component(&format!("ticker:{}", field(n, "ticker")))
                ),
                field(n, "ticker"),
            )),
            "pin" | "reference" | "follow" | "reply" | "comment" | "thread" if !user.is_empty() => {
                Some((
                    format!("/search?q={}", component(&format!("user:{user}"))),
                    user,
                ))
            }
            _ => None,
        };
        if let Some((url, text)) = subject {
            let _ = write!(out, r#" · <a href="{url}">{}</a>"#, esc(text));
        }
        if kind == "follow" && n["followingBack"] == false && id(actor) > 0 {
            let _ = write!(
                out,
                r#"<div class="relation"><button data-relation="/api/users/{}/follow" data-method="POST">Follow back</button><span role="status"></span></div>"#,
                id(actor)
            );
        }
        if let (Some(from), Some(to)) = (n["move"]["from"].as_f64(), n["move"]["to"].as_f64()) {
            let _ = write!(
                out,
                "<p>{} · {from} → {to}</p>",
                esc(field(&n["move"], "kind"))
            );
        }
        if kind == "trade" {
            for (label, keys) in [
                ("Purchases", ["tradeBuyTickers", "tradeBuyAssets"]),
                ("Sales", ["tradeSellTickers", "tradeSellAssets"]),
            ] {
                let values = keys
                    .iter()
                    .flat_map(|key| items(n, key))
                    .filter_map(Value::as_str)
                    .map(esc)
                    .collect::<Vec<_>>();
                if !values.is_empty() {
                    let _ = write!(
                        out,
                        "<p><span class=\"notice-type\">{label}</span> · {}</p>",
                        values.join(", ")
                    );
                }
            }
            let conflicts = items(n, "tradeConflicts");
            if !conflicts.is_empty() {
                out.push_str("<details><summary>Committee overlaps</summary>");
                for row in conflicts {
                    let _ = write!(
                        out,
                        "<p>{} · {} · {}</p>",
                        esc(field(row, "ticker")),
                        esc(field(row, "committee")),
                        esc(field(row, "sector"))
                    );
                }
                out.push_str("</details>");
            }
        }
        let anchor = n["commentId"]
            .as_i64()
            .map(|i| format!("#comment-{i}"))
            .unwrap_or_default();
        let group = n["groupCount"].as_i64().unwrap_or(1);
        let pins = items(n, "pinIds")
            .iter()
            .filter_map(Value::as_i64)
            .collect::<Vec<_>>();
        if let Some(pin) = n["pinId"].as_i64() {
            let _ = write!(
                out,
                r#"<p><a href="/pin/{pin}{anchor}">{}</a></p>"#,
                esc(field(n, "pinTitle"))
            );
        }
        if group > 1 && pins.len() > 1 {
            for (pin, title) in pins.iter().zip(items(n, "pinTitles")).skip(1).take(2) {
                let _ = write!(
                    out,
                    r#"<p><a href="/pin/{pin}">{}</a></p>"#,
                    esc(title.as_str().unwrap_or(""))
                );
            }
            let ids = pins
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let _ = write!(
                out,
                r#"<a href="/search?q=pin%3A{ids}"><span class="notice-type">View pins</span> ({})</a>"#,
                pins.len()
            );
        }
        if let Some(comment) = n["commentText"].as_str() {
            let _ = write!(out, "<blockquote>{}</blockquote>", esc(comment));
        }
        out.push_str("</article>");
    }
    out.push_str("</div>");
    out
}

#[test]
fn notices_escape_and_group() {
    let data = json!([{"type":"comment","groupDay":"2026-03-03","read":false,"pinTitle":"<script>","pinId":3,"commentId":27,"commentText":"<img>","actor":{"userName":"@reader"}},{"type":"pin","groupDay":"2026-03-03","pinTitle":"News","pinId":3,"groupCount":2,"pinIds":[3,4],"pinTitles":["News","More news"]},{"type":"follow","actor":{"id":8,"userName":"@reader"},"followingBack":false},{"type":"trade","tradeBuyTickers":["ABC"],"tradeConflicts":[{"committee":"<Senate>","sector":"Utilities"}]}]);
    let html = list(data.as_array().unwrap(), 3);
    assert_eq!(html.matches("2026-03-03").count(), 1);
    for s in [
        "data-read-all",
        "/pin/3#comment-27",
        "&lt;script&gt;",
        "&lt;img&gt;",
        "/pin/4",
        "pin%3A3,4",
        "/api/users/8/follow",
        "ABC",
        "&lt;Senate&gt;",
    ] {
        assert!(html.contains(s), "{s}");
    }
    assert!(!list(&[], 0).contains("data-read-all"));
}
