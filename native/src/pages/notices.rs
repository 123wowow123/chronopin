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
    match p.get("type")?.as_str() {
        "unread" => Some("unread"),
        "watching" => Some("watching"),
        k => TYPES.iter().find(|(key, _)| *key == k).map(|x| x.0),
    }
}
fn selector(kind: Option<&str>) -> String {
    let mut out = String::from(r#"<nav class="notice-filter" aria-label="Notifications">"#);
    for (key, text) in [
        ("", "All"),
        ("unread", "Unread"),
        ("watching", "Watching"),
        ("search", "Search alerts"),
    ] {
        let current = if kind.unwrap_or_default() == key {
            r#" aria-current="page""#
        } else {
            ""
        };
        let href = if key.is_empty() {
            String::from("/notifications")
        } else {
            format!("/notifications?type={key}")
        };
        let _ = write!(out, r#"<a href="{href}"{current}>{}</a>"#, label(text));
    }
    out.push_str(r#"<form method="get"><select name="type" aria-label="Filter notifications"><option value="">All notifications</option>"#);
    for &(k, name) in TYPES {
        let selected = if Some(k) == kind { " selected" } else { "" };
        let _ = write!(
            out,
            r#"<option value="{k}"{selected}>{}</option>"#,
            label(name)
        );
    }
    out.push_str("</select><button>Filter</button></form></nav>");
    out
}

pub(super) fn bell(credentials: bool) -> String {
    if !credentials {
        return String::new();
    }
    format!(
        r#"<details id="inbox" data-member><summary aria-label="Notifications" title="Notifications"><span data-weather-peek></span><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20a2 2 0 0 0 4 0"/></svg><span data-unread-badge hidden></span></summary><div class="inbox-panel">{}<div data-premium-preview></div><a class="inbox-heading" href="/notifications">Notifications<span aria-hidden="true">→</span></a><div id="inbox-items" aria-live="polite"></div></div></details>"#,
        navigation::forecast()
    )
}
pub(super) fn messages(icon: &str) -> String {
    let avatar_base = std::env::var("NEXT_PUBLIC_THUMB_URL_PREFIX")
        .unwrap_or_else(|_| "https://img.chronopin.com/thumb/".into());
    let prefix = if safe_url(&avatar_base) {
        esc(&avatar_base)
    } else {
        String::new()
    };
    format!(
        r#"<details id="messages-menu" data-member>
<summary class="nav-messages" aria-label="Chats" title="Chats" aria-expanded="false" aria-controls="chat-preview-panel">{icon}<span data-unread-badge hidden></span></summary>
<div class="inbox-panel" id="chat-preview-panel" data-avatars="{prefix}">
<div class="chat-preview-head"><h2>Chats</h2><a class="inbox-heading" href="/messages" aria-label="See all in Messages" title="See all in Messages"><svg class="nav-icon" aria-hidden="true" viewBox="0 0 24 24"><path d="M14 3h7v7M21 3l-8 8M10 21H3v-7m0 7 8-8"/></svg></a></div>
<div class="chat-preview-tools"><label><svg class="nav-icon" aria-hidden="true" viewBox="0 0 24 24"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></svg><input type="search" aria-label="Search people" placeholder="Search people" autocomplete="off" maxlength="80"></label>
<div role="tablist" aria-label="Chats">
<button type="button" role="tab" id="chats-user" data-chat-filter="user" aria-selected="true" aria-controls="chat-preview-results">People</button>
<button type="button" role="tab" id="chats-marketplace" data-chat-filter="marketplace" aria-selected="false" tabindex="-1" aria-controls="chat-preview-results">Marketplace</button>
<button type="button" role="tab" id="chats-unread" data-chat-filter="unread" aria-selected="false" tabindex="-1" aria-controls="chat-preview-results">Unread</button>
</div></div>
<div data-message-preview role="tabpanel" id="chat-preview-results" aria-labelledby="chats-user" aria-live="polite"></div>
</div></details>"#
    )
}
pub(super) async fn preview(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &h).await?;
    if viewer <= 0 {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let tz = zone(&h);
    let day = Utc::now().with_timezone(&tz).date_naive() - chrono::Days::new(1);
    let (result, filings) = tokio::join!(
        crate::notifications::entries(&app, viewer, tz.name(), None, 30, 0),
        special::trades::day_filings(&app, viewer, day)
    );
    let result = result?;
    let data = items(&result, "notifications");
    let summary = match filings {
        Ok(rows) if !rows.is_empty() || data.iter().any(|n| n["type"] == "trade") => {
            trade_summary(&rows, day, true)
        }
        _ => String::new(),
    };
    let html = list_inner(
        data,
        result["unreadCount"].as_i64().unwrap_or_default(),
        Some(&summary),
    );
    Ok((
        [("cache-control", "private, no-store")],
        locale::render(html),
    )
        .into_response())
}

pub(super) async fn guest_trades(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    let day = Utc::now().with_timezone(&zone(&h)).date_naive() - chrono::Days::new(1);
    let rows = special::trades::day_filings(&app, 0, day).await?;
    Ok((
        [("cache-control", "private, no-store")],
        locale::render(trade_summary(&rows, day, false)),
    )
        .into_response())
}

fn trade_summary(rows: &[Value], day: NaiveDate, watched: bool) -> String {
    let href = if watched {
        "/notifications/trades"
    } else {
        "/trades"
    };
    let mut out = format!(
        r#"<div class="notice-trades"><div class="notice-trade-title"><strong>{}</strong><a href="{href}">See more</a></div>
        <a class="notice-yesterday" href="{href}?day={day}#trades-{day}"><time data-day datetime="{day}">{}</time><span class="notice-totals">"#,
        label("Notable trades"),
        label("Yesterday")
    );
    for (side, name) in special::trades::totals(rows)
        .into_iter()
        .zip(["Buys", "Sells"])
    {
        trade_total(&mut out, name, side, 12);
    }
    out.push_str("</span></a></div>");
    out
}

fn trade_label(name: &str, count: usize) -> String {
    // Existing non-English labels are localized category names.
    if count == 1 && locale::current().unwrap_or("en") == "en" {
        label(name.trim_end_matches('s'))
    } else {
        label(name)
    }
}

fn trade_total(out: &mut String, name: &str, side: special::trades::DaySide<'_>, limit: usize) {
    let _ = write!(
        out,
        r#"<span class="notice-{name}"><span><b>{}</b> {}</span>"#,
        side.count,
        trade_label(name, side.count)
    );
    // Unlisted assets such as bonds use their published name instead of a ticker.
    let total = side.tickers.len() + side.assets.len();
    if total > 0 {
        let class = if side.assets.is_empty() {
            ""
        } else {
            r#" class="with-assets""#
        };
        let names = side
            .tickers
            .into_iter()
            .chain(side.assets)
            .take(limit)
            .map(esc)
            .collect::<Vec<_>>()
            .join(" · ");
        let _ = write!(out, "<small{class}>{names}");
        if total > limit {
            let _ = write!(out, " +{}", total - limit);
        }
        out.push_str("</small>");
    }
    out.push_str("</span>");
}

fn label(key: &str) -> String {
    esc(locale::label(locale::current().unwrap_or("en"), key))
}

fn section(kind: &str) -> &'static str {
    match kind {
        "today" | "start" | "soon" | "update" | "thread" | "trade" | "move" | "search"
        | "ticker" => "From pins & people you watch",
        "comment" | "reply" | "reference" => "On your posts",
        _ => "Following",
    }
}

fn pin_ids(n: &Value) -> impl Iterator<Item = i64> + '_ {
    n["pinId"]
        .as_i64()
        .into_iter()
        .chain(items(n, "pinIds").iter().filter_map(Value::as_i64))
}

fn pin_query(rows: &[&Value]) -> String {
    let mut ids = vec![];
    for id in rows.iter().flat_map(|n| pin_ids(n)) {
        if id > 0 && !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() == 200 {
            break;
        }
    }
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn controls(unread: i64) -> String {
    let mut out = String::new();
    if unread > 0 {
        let _ = write!(
            out,
            r#"<div class="notice-controls"><button type="button" data-read-all aria-label="Mark all as read" title="{}"><svg class="nav-icon" aria-hidden="true" viewBox="0 0 24 24"><path d="m2 12 5 5L17 7m-5 9 2 1 9-10"/></svg><span>Mark all as read</span><span class="notice-short">Read all</span></button><span role="status"></span></div>"#,
            label("Mark all as read")
        );
    }
    out
}

#[cfg(test)]
pub(super) fn list(data: &[Value], unread: i64) -> String {
    list_inner(data, unread, None)
}

// Bell previews group alerts by topic and link directly to yesterday's trades.
fn list_inner(data: &[Value], unread: i64, summary: Option<&str>) -> String {
    let mut out = format!(
        r#"<div class="notices" data-unread="{unread}">{}"#,
        controls(unread)
    );
    if let Some(html) = summary {
        out.push_str(html);
    }
    if data.is_empty() && summary.is_none_or(str::is_empty) {
        let _ = write!(
            out,
            r#"<p class="notice-empty">{}</p>"#,
            label("No notifications.")
        );
    }
    // The first entry in the server's newest-first order sets the section order.
    let mut sections: Vec<(&str, Vec<&Value>)> = Vec::new();
    for n in data {
        if summary.is_some() && n["type"] == "trade" {
            continue;
        }
        let heading = section(field(n, "type"));
        if let Some((_, rows)) = sections.iter_mut().find(|(title, _)| *title == heading) {
            rows.push(n)
        } else {
            sections.push((heading, vec![n]))
        }
    }
    for (title, rows) in sections {
        let _ = write!(
            out,
            r#"<section class="notice-section"><h3>{}<span>"#,
            label(title)
        );
        let query = pin_query(&rows);
        if !query.is_empty() {
            let _ = write!(out, r#"<a href="/search?q=pin%3A{query}">See more</a>"#);
        }
        let _ = write!(
            out,
            r#"{}</span></h3><div class="notice-rows">"#,
            rows.len()
        );
        for &n in &rows {
            row(&mut out, n, false);
        }
        out.push_str("</div></section>");
    }
    out.push_str("</div>");
    out
}

// Use complete watched filing days, independent of the page, category and
// notification delivery time. Match the date window of /notifications/trades.
pub(super) async fn recent_trades(app: &App, viewer: i32, today: NaiveDate) -> Result<Vec<Value>> {
    let db = app.db().await?;
    let rows = db.query(r#"
        WITH watched AS (
            SELECT "filedDate", "personId", "filingId", "txType", ticker, asset
            FROM "PersonTrade" t
            WHERE "filedDate" BETWEEN greatest(current_date, $2::date) - 27 AND least(current_date, $2::date)
              AND (EXISTS (SELECT FROM "PersonTradeWatch" w WHERE w."userId"=$1 AND w."personId"=t."personId" AND w."utcDeletedDateTime" IS NULL)
                OR EXISTS (SELECT FROM "PersonTradeWatchAll" w WHERE w."userId"=$1 AND w."utcDeletedDateTime" IS NULL))
              AND "txType" IN ('purchase','sale','partial')
        )
        SELECT json_build_object('filed',"filedDate",'lines',json_agg(json_build_object('kind',"txType",'ticker',ticker,'asset',asset)))
        FROM watched WHERE "filedDate" IN (SELECT DISTINCT "filedDate" FROM watched ORDER BY 1 DESC LIMIT 4)
        GROUP BY "filedDate","personId","filingId" ORDER BY "filedDate" DESC
    "#,&[&viewer,&today]).await.map_err(crate::db_error)?;
    Ok(rows.into_iter().map(|r| r.get(0)).collect())
}

fn trades(out: &mut String, filings: &[Value]) {
    out.push_str(r#"<section class="notice-trades"><div class="notice-trade-title"><svg aria-hidden="true" viewBox="0 0 24 24"><path d="m2 18 7-7 4 4 8-9m-7 0h7v7"/></svg>"#);
    let _ = write!(
        out,
        r#"<h2>{}</h2><a href="/notifications/trades">See all →</a></div>"#,
        label("Notable trades")
    );
    for rows in filings.chunk_by(|a, b| a["filed"] == b["filed"]).take(4) {
        let Ok(date) = field(&rows[0], "filed").parse::<NaiveDate>() else {
            continue;
        };
        let _ = write!(
            out,
            r#"<a class="notice-day" href="/notifications/trades?day={date}#trades-{date}"><time data-day datetime="{date}">{}</time><span class="notice-totals">"#,
            date.format("%b %-d")
        );
        for (side, name) in special::trades::totals(rows)
            .into_iter()
            .zip(["Buys", "Sells"])
        {
            if side.count > 0 {
                trade_total(out, name, side, 5);
            }
        }
        out.push_str("</span></a>");
    }
    if filings.is_empty() {
        out.push_str(r#"<a class="notice-empty" href="/trades">Explore notable trades →</a>"#);
    }
    out.push_str("</section>");
}

pub(super) fn history(
    data: &[Value],
    unread: i64,
    kind: Option<&str>,
    pager: &str,
    filings: &[Value],
) -> String {
    let mut out = format!(
        r#"<section class="workspace notice-page"><div class="notices" data-unread="{unread}">
        <div class="notice-heading"><h1>Notifications</h1>"#
    );
    if unread > 0 {
        let _ = write!(
            out,
            r#"<span class="notice-count">{unread}<span> unread</span></span>"#
        );
    }
    let _ = write!(
        out,
        r#"{}<a class="notice-settings" href="/profile/notifications" aria-label="Notification settings" title="Notification settings"><svg aria-hidden="true" viewBox="0 0 24 24"><path d="M4 6h5m4 0h7M4 12h10m4 0h2M4 18h3m4 0h9M9 4v4h4V4zM14 10v4h4v-4zM7 16v4h4v-4z"/></svg></a></div>
        <div class="notice-columns"><aside class="notice-overview">{}"#,
        controls(unread),
        navigation::forecast()
    );
    trades(&mut out, filings);
    let _ = write!(
        out,
        r#"</aside><div class="notice-feed" data-filter="{}">{}"#,
        kind.unwrap_or_default(),
        selector(kind)
    );
    for rows in data.chunk_by(|a, b| a["groupDay"] == b["groupDay"]) {
        let date = esc(field(&rows[0], "groupDay"));
        let _ = write!(
            out,
            r#"<section class="notice-section"><h3><time data-day datetime="{date}">{date}</time></h3><div class="notice-rows">"#
        );
        for n in rows {
            row(&mut out, n, true);
        }
        out.push_str("</div></section>");
    }
    if data.is_empty() {
        let _ = write!(
            out,
            r#"<p class="notice-empty">{}</p>"#,
            label("No notifications.")
        );
    }
    let _ = write!(
        out,
        r#"{pager}</div><div data-premium-preview></div></div></div>
        <nav class="notice-links" aria-label="Account"><a href="/profile">My profile</a><a href="/profile/notifications">Settings</a><a href="/notifications/trades">Watched trades</a><a href="/profile/search-alerts">Search alerts</a></nav></section>"#
    );
    out
}

// Only insert pre-escaped links for known placeholders. User content never
// becomes part of a template, even if it looks like another placeholder.
fn message(key: &str, parts: &[(&str, &str)]) -> String {
    let mut result = String::new();
    let mut rest = locale::label(locale::current().unwrap_or("en"), key);
    while let Some((text, tail)) = rest.split_once('{') {
        result.push_str(&esc(text));
        let Some((name, tail)) = tail.split_once('}') else {
            break;
        };
        if let Some((_, value)) = parts.iter().find(|(k, _)| *k == name) {
            result.push_str(value)
        }
        rest = tail;
    }
    result.push_str(&esc(rest));
    result
}

fn alert_message(n: &Value) -> Option<String> {
    if n["type"] == "ticker" {
        let ticker = &n["ticker"];
        let symbol = ticker["symbol"].as_str().filter(|s| !s.is_empty())?;
        let change = ticker["change"].as_f64()?;
        let multiple = ticker["multiple"].as_f64()?;
        let day = ticker["day"]
            .as_str()?
            .get(..10)?
            .parse::<NaiveDate>()
            .ok()?;
        let key = if change > 0.0 {
            "{symbol} closed up {change} on {multiple}× its average volume ({day})"
        } else {
            "{symbol} closed down {change} on {multiple}× its average volume ({day})"
        };
        let percent = format!("{:.1}", change.abs() * 100.);
        return Some(message(
            key,
            &[
                ("symbol", &esc(symbol)),
                ("change", &format!("{}%", percent.trim_end_matches(".0"))),
                ("multiple", &format!("{multiple:.1}")),
                ("day", &day.format("%b %-d").to_string()),
            ],
        ));
    }
    if n["type"] != "move" {
        return None;
    }
    let alert = &n["move"];
    let (from, to) = (alert["from"].as_f64()?, alert["to"].as_f64()?);
    let format_price = |v: f64| {
        if alert["kind"] == "stock" {
            format!("${v:.2}")
        } else {
            format!("{}%", v.round())
        }
    };
    let key = if to > from {
        "{label} rose from {from} to {to}"
    } else {
        "{label} fell from {from} to {to}"
    };
    let label = [field(alert, "outcome"), field(alert, "label")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    if label.is_empty() {
        return None;
    }
    Some(message(
        key,
        &[
            ("label", &esc(&label)),
            ("from", &format_price(from)),
            ("to", &format_price(to)),
        ],
    ))
}

fn notice_icon(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "today" | "start" | "soon" => ("blue", "M4 6h16v15H4zM4 10h16M8 3v5M16 3v5M9 15l2 2 4-4"),
        "trade" | "ticker" | "move" => ("mint", "M2 18l7-7 4 4 8-9M14 6h7v7"),
        "search" => ("mint", "M18 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M16 16l5 5"),
        "company" | "companyUpdate" => (
            "gold",
            "M6 3h15v15q0 3-3 3H5q-3 0-3-3V8h4v10M10 7h7M10 11h7m-7 4h4",
        ),
        "thread" | "update" | "pin" => (
            "lilac",
            "M2 12Q12 -3 22 12Q12 27 2 12ZM15 12a3 3 0 1 0-6 0 3 3 0 1 0 6 0",
        ),
        _ => return None,
    })
}

fn row(out: &mut String, n: &Value, history: bool) {
    let kind = field(n, "type");
    let actor = &n["actor"];
    let user = field(actor, "userName");
    let company = field(n, "companyName");
    let name = field(n, "personName");
    let ticker = n["ticker"]["symbol"]
        .as_str()
        .unwrap_or_else(|| field(n, "ticker"));
    let group = n["groupCount"].as_i64().unwrap_or(1);
    let (subject, href, photo) = match kind {
        "company" | "companyUpdate" => (
            company,
            format!("/company/{}", component(&topic_slug(company))),
            field(n, "companyLogoUrl"),
        ),
        "trade" => (
            name,
            format!("/person/{}#trades", component(&topic_slug(name))),
            field(n, "personPhotoUrl"),
        ),
        "search" => (
            field(n, "searchName"),
            format!("/search?q={}", component(field(n, "searchQuery"))),
            "",
        ),
        "ticker" => (ticker, "/trades".into(), ""),
        "move" => (
            field(&n["move"], "label"),
            n["pinId"]
                .as_i64()
                .map_or_else(|| "/".into(), |id| format!("/pin/{id}")),
            "",
        ),
        _ => (
            user,
            format!(
                "/search?q=user%3A{}",
                component(user.trim_start_matches('@'))
            ),
            field(actor, "pictureUrl"),
        ),
    };
    let _ = write!(out, r#"<div class="notice">"#);
    if n["read"] == false {
        out.push_str(r#"<strong data-new class="sr">New</strong>"#)
    }
    let subject_link = if subject.is_empty() {
        String::new()
    } else {
        format!(
            r#"<a class="notice-subject" href="{href}">{}</a>"#,
            esc(subject)
        )
    };
    let shape = if matches!(kind, "company" | "companyUpdate") {
        " company-face"
    } else {
        ""
    };
    if !subject.is_empty() {
        let _ = write!(
            out,
            r#"<a href="{href}" class="notice-face-link" aria-label="{}" tabindex="-1">"#,
            esc(subject)
        );
    }
    let _ = write!(
        out,
        r#"<span class="notice-face{shape}" aria-hidden="true">"#
    );
    if history && let Some((tone, path)) = notice_icon(kind) {
        let _ = write!(
            out,
            r#"<svg class="{tone}" viewBox="0 0 24 24"><path d="{path}"/></svg>"#
        );
    } else {
        let initial = subject
            .trim_start_matches('@')
            .chars()
            .next()
            .unwrap_or('•');
        out.push_str(&esc(&initial.to_string()));
    }
    if !photo.is_empty()
        && (safe_url(photo)
            || (photo.starts_with('/') && !photo.starts_with("//") && !photo.contains('\\'))
            || (!photo.contains("..")
                && photo
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-./".contains(&c))))
        && let Some(photo) = image_url(&json!({"thumbName":photo}))
    {
        let _ = write!(
            out,
            r#"<img src="{}" alt="" loading="lazy" referrerpolicy="no-referrer">"#,
            esc(&photo)
        );
    }
    if group > 1 {
        let _ = write!(out, "<b>{group}</b>");
    }
    out.push_str("</span>");
    if !subject.is_empty() {
        out.push_str("</a>");
    }
    out.push_str(r#"<div class="notice-body">"#);
    let update_anchor = if matches!(kind, "update" | "companyUpdate") {
        "#updates"
    } else {
        ""
    };
    let mut pin = String::new();
    if let Some(id) = n["pinId"].as_i64() {
        let anchor = n["commentId"]
            .as_i64()
            .map(|i| format!("#comment-{i}"))
            .unwrap_or_else(|| update_anchor.to_owned());
        let title = field(n, "pinTitle");
        let text = if title.is_empty() || title.eq_ignore_ascii_case(subject) {
            label("View pin")
        } else {
            esc(title)
        };
        pin = format!(r#"<a href="/pin/{id}{anchor}">{text}</a>"#);
    }
    let template = match kind {
        "company" | "pin" if group > 1 => "{actor} has {count} new pins",
        "companyUpdate" if group > 1 => "{actor} has {count} updated pins",
        "company" | "pin" => "{actor} has a new pin: {pin}",
        "companyUpdate" => "{actor} has an updated pin: {pin}",
        "follow" => "{actor} started following you",
        "reply" => "{actor} replied to your comment on {pin}",
        "comment" => "{actor} commented on {pin}",
        "reference" => "{actor} added references to {pin}",
        "today" => "{pin} is today",
        "soon" => "{pin} · Starting soon",
        "start" => "{pin} is starting now",
        "update" => "{pin} was updated",
        "thread" => "{pin} was added to a thread you watch",
        "trade" => "{actor}",
        "search" if group > 1 => "{count} new pins match “{actor}”",
        "search" => "{pin} matches your saved search “{actor}”",
        "move" => "{actor} · Price change {pin}",
        "ticker" => "{actor} · Stock alert {pin}",
        _ => "{actor} {pin}",
    };
    let parts = [
        ("actor", subject_link.as_str()),
        ("pin", pin.as_str()),
        ("count", &group.to_string()),
    ];
    let alert = alert_message(n);
    if let Some(text) = &alert {
        let _ = write!(out, r#"<a class="notice-alert" href="{href}">{text}</a>"#);
    } else if subject_link.is_empty() && !pin.is_empty() && template.contains("{actor}") {
        out.push_str(&pin);
    } else {
        out.push_str(&message(template, &parts));
    }
    if group > 1 {
        let query = pin_query(&[n]);
        for (id, title) in items(n, "pinIds").iter().zip(items(n, "pinTitles")).take(3) {
            if let (Some(id), Some(title)) = (id.as_i64(), title.as_str()) {
                let _ = write!(
                    out,
                    r#"<a class="notice-title" href="/pin/{id}{update_anchor}">{}</a>"#,
                    esc(title)
                );
            }
        }
        if !query.is_empty() {
            let _ = write!(
                out,
                r#"<a class="notice-more" href="/search?q=pin%3A{query}">View pins</a>"#
            );
        }
    }
    if alert.is_none()
        && let (Some(from), Some(to)) = (n["move"]["from"].as_f64(), n["move"]["to"].as_f64())
    {
        let _ = write!(
            out,
            "<p>{} · {from} → {to}</p>",
            esc(field(&n["move"], "kind"))
        );
    }
    if kind == "trade" {
        trade_detail(out, n);
    }
    if let Some(comment) = n["commentText"].as_str() {
        let _ = write!(out, "<blockquote>{}</blockquote>", esc(comment));
    }
    let reason = match kind {
        "company" | "companyUpdate" | "pin" if !subject.is_empty() => "You follow {actor}",
        "trade" => "You watch {actor}’s trades",
        "comment" | "reference" => "Your pin",
        "reply" => "Your comment",
        "thread" => "A thread you watch",
        "search" => "You saved this search",
        "ticker" => "On your ticker list",
        "move" => "Your price alert",
        "today" | "start" | "soon" | "update" => "A pin you watch",
        _ => "",
    };
    let reason = message(reason, &[("actor", &esc(subject))]);
    out.push_str(r#"<small class="notice-reason">"#);
    if !reason.is_empty()
        && matches!(
            kind,
            "ticker" | "search" | "company" | "companyUpdate" | "pin" | "trade"
        )
    {
        let _ = write!(out, r#"<a href="{href}">{reason}</a>"#);
    } else {
        out.push_str(&reason);
    }
    out.push_str("</small>");
    if history {
        out.push_str("</div>");
    }
    if let Some(date) = n["utcCreatedDateTime"].as_str() {
        let _ = write!(out, r#"<time data-ago datetime="{}"></time>"#, esc(date));
    }
    if !history {
        out.push_str("</div>");
    }
    if kind == "follow" && n["followingBack"] == false && id(actor) > 0 {
        let _ = write!(
            out,
            r#"<div class="relation"><button data-relation="/api/users/{}/follow" data-method="POST">Follow back</button><span role="status"></span></div>"#,
            id(actor)
        );
    }
    out.push_str("</div>");
}

const TRADE_SIDES: [(&str, &str, &str, &str); 2] = [
    ("Buys", "tradeBuys", "tradeBuyTickers", "tradeBuyAssets"),
    ("Sells", "tradeSells", "tradeSellTickers", "tradeSellAssets"),
];

fn trade_names<'a>(n: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    items(n, key)
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn trade_detail(out: &mut String, n: &Value) {
    for (name, key, tickers, assets) in TRADE_SIDES {
        let mut values = trade_names(n, tickers)
            .map(|s| {
                format!(
                    r#"<a href="/search?q=ticker%3A{}">{}</a>"#,
                    component(s),
                    esc(s)
                )
            })
            .collect::<Vec<_>>();
        values.extend(trade_names(n, assets).map(esc));
        let count = n[key].as_u64().map_or(values.len(), |v| v as usize);
        if !values.is_empty() {
            let _ = write!(
                out,
                r#"<p class="notice-{name}"><b>{}</b> {}</p>"#,
                trade_label(name, count),
                values.join(", ")
            );
        }
    }
    if !items(n, "tradeConflicts").is_empty() {
        out.push_str("<div><strong>Committee overlaps</strong>");
        for entry in items(n, "tradeConflicts") {
            let _ = write!(
                out,
                "<p>{} · {} · {}</p>",
                esc(field(entry, "ticker")),
                esc(field(entry, "committee")),
                esc(field(entry, "sector"))
            );
        }
        out.push_str("</div>");
    }
}

#[test]
fn bell_links_to_one_complete_local_day_and_keeps_history_separate() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let filings = [
        json!({"lines":[
            {"kind":"purchase","ticker":"AAA"},{"kind":"purchase","ticker":"AAA"},
            {"kind":"partial","asset":"<Bond>"},{"kind":"sale","ticker":"BBB"}
        ]}),
        json!({"lines":[{"kind":"purchase","ticker":"AAA"}]}),
    ];
    let summary = trade_summary(&filings, day, true);
    let notes = [
        json!({"type":"trade","tradeFiledDate":"2026-12-22","tradeBuyTickers":["OLD"]}),
        json!({"type":"pin","pinId":17,"pinTitle":"News"}),
    ];
    let html = list_inner(&notes, 1, Some(&summary));
    assert!(html.contains("/notifications/trades?day=2026-12-30#trades-2026-12-30"));
    assert!(html.contains("<b>2</b> Buys</span><small>AAA</small>"));
    assert!(
        html.contains(
            "<b>2</b> Sells</span><small class=\"with-assets\">BBB · &lt;Bond&gt;</small>"
        )
    );
    assert!(!html.contains("OLD") && !html.contains("notice-day") && html.contains("News"));
    assert!(list(&notes, 1).contains("OLD"));
    let single = trade_summary(
        &[json!({"lines":[{"kind":"sale","asset":"City Bond"}]})],
        day,
        true,
    );
    assert!(single.contains(r#"<b>1</b> Sell</span><small class="with-assets">City Bond</small>"#));
    assert!(single.contains("<b>0</b> Buys</span></span>"));
    let quiet = trade_summary(&[], day, false);
    assert!(quiet.contains(r#"href="/trades?day=2026-12-30#trades-2026-12-30""#));
    assert_eq!(quiet.matches("<b>0</b>").count(), 2);
}

#[test]
fn notices_keep_titles_safe_and_in_the_right_section() {
    let data = json!([
        {"type":"company","companyName":"SpaceX","groupDay":"2026-03-08","pinTitle":"SpaceX","companyLogoUrl":"javascript:unsafe","pinId":7},
        {"type":"trade","groupDay":"2026-03-07","tradeFiledDate":"2026-03-07","tradeBuys":1,"tradeBuyTickers":["QQQ"],"read":false},
        {"type":"trade","groupDay":"2026-03-07","tradeFiledDate":"2026-03-07","tradeSells":2,"tradeSellAssets":["<b>unsafe</b>"]},
        {"type":"company","groupDay":"2026-03-07","companyName":"<test>{pin}","pinId":42,"pinTitle":"A & B"},
    ]);
    let filings = [
        json!({"filed":"2026-03-07","lines":[{"kind":"purchase","ticker":"QQQ"},{"kind":"sale","asset":"<b>unsafe</b>"}]}),
        json!({"filed":"2026-03-07","lines":[{"kind":"sale","asset":"<b>unsafe</b>"}]}),
        json!({"filed":"2026-03-05","lines":[{"kind":"sale","ticker":"ABC"}]}),
    ];
    let html = history(data.as_array().unwrap(), 1, Some("unread"), "", &filings);
    assert_eq!(html.matches("class=\"notice-section\"").count(), 2);
    assert_eq!(html.matches("class=\"notice-day\"").count(), 2);
    assert!(!html.contains("<details") && !html.contains("<summary"));
    assert!(html.contains(r#"href="/notifications?type=unread" aria-current="page""#));
    assert!(html.contains(r#"href="/notifications/trades?day=2026-03-07#trades-2026-03-07""#));
    assert!(html.contains(r#"href="/notifications/trades?day=2026-03-05#trades-2026-03-05""#));
    assert!(!html.contains("<b>0</b> Buys"));
    assert!(html.contains("<b>1</b> Buy</span><small>QQQ</small>"));
    assert!(html.contains("<b>1</b> Sell</span><small>ABC</small>"));
    assert!(html.contains(
        r#"<b>2</b> Sells</span><small class="with-assets">&lt;b&gt;unsafe&lt;/b&gt;</small>"#
    ));
    assert!(html.contains("<b>Buy</b>") && html.contains("&lt;b&gt;unsafe&lt;/b&gt;"));
    assert!(html.contains("href=\"/pin/7\">View pin"));
    assert!(html.contains("A &amp; B") && html.contains("&lt;test&gt;{pin}"));
    assert!(!html.contains("javascript:") && !html.contains("<b>unsafe"));
}
#[test]
fn notices_escape_and_group() {
    let data = json!([{"type":"comment","groupDay":"2026-03-03","read":false,"pinTitle":"<script>","pinId":3,"commentId":27,"commentText":"<img>","actor":{"userName":"@reader"}},{"type":"pin","groupDay":"2026-03-03","pinTitle":"News","pinId":3,"groupCount":2,"pinIds":[3,4],"pinTitles":["News","More news"]},{"type":"follow","actor":{"id":8,"userName":"@reader"},"followingBack":false},{"type":"trade","tradeBuyTickers":["ABC"],"tradeConflicts":[{"committee":"<Senate>","sector":"Utilities"}]}]);
    let html = list(data.as_array().unwrap(), 3);
    assert_eq!(html.matches("notice-section").count(), 3);
    assert!(!html.contains("2026-03-03"));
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

#[test]
fn ticker_and_price_alerts_show_the_claim_and_destination() {
    let data = json!([
        {"type":"ticker","ticker":{"symbol":"A&B","change":-0.074,"multiple":2.31,"day":"2026-12-20"}},
        {"type":"move","pinId":12,"move":{"kind":"stock","label":"XYZ","from":4.5,"to":6.38}},
        {"type":"move","pinId":14,"move":{"kind":"market","label":"<b>","outcome":"Yes","from":62,"to":48}},
    ]);
    let html = list(data.as_array().unwrap(), 0);
    assert!(html.contains(
        r#"href="/trades">A&amp;B closed down 7.4% on 2.3× its average volume (Dec 20)"#
    ));
    assert!(html.contains(r#"href="/trades">On your ticker list"#));
    assert!(html.contains(r#"href="/pin/12">XYZ rose from $4.50 to $6.38"#));
    assert!(html.contains(r#"href="/pin/14">Yes · &lt;b&gt; fell from 62% to 48%"#));
    assert!(!html.contains("ticker%3A"));
}

#[test]
fn pin_update_notifications_jump_to_history() {
    let alerts = json!([
        {"type":"update","pinId":9,"pinTitle":"Changed"},
        {"type":"companyUpdate","companyName":"Example","groupCount":2,"pinIds":[10,11],"pinTitles":["News","Other"]},
        {"type":"reply","pinId":12,"commentId":14,"actor":{"userName":"@sam"}}
    ]);
    let html = list(alerts.as_array().unwrap(), 0);
    for path in [
        "/pin/9#updates",
        "/pin/10#updates",
        "/pin/11#updates",
        "/pin/12#comment-14",
    ] {
        assert!(html.contains(path), "{path}: {html}");
    }
}
