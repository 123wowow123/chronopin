// Signup totals include deleted accounts; personal details are restricted to
// live accounts on the current page. UTC dates match the chart boundaries.
use super::*;
use chrono::{Days, Months};
use deadpool_postgres::Transaction;
use traffic::number;

pub(super) const SOURCE: &str = include_str!("users.sql");
pub(super) const NEWEST: &str = "joined DESC,id DESC";
const SORTS: [(&str, &str); 4] = [
    ("signup", "Sign-up date"),
    ("viewed", "Pins viewed"),
    ("created", "Pins created"),
    ("received", "Views on their pins"),
];

fn order(sort: &str, asc: bool) -> &'static str {
    match (sort, asc) {
        ("viewed", true) => "viewed ASC,joined DESC,id DESC",
        ("viewed", false) => "viewed DESC,joined DESC,id DESC",
        ("created", true) => "created ASC,joined DESC,id DESC",
        ("created", false) => "created DESC,joined DESC,id DESC",
        ("received", true) => "received ASC,joined DESC,id DESC",
        ("received", false) => "received DESC,joined DESC,id DESC",
        (_, true) => "joined ASC,id ASC",
        _ => NEWEST,
    }
}

fn edit(q: &Params, changes: &[(&str, &str)]) -> String {
    let mut params = q.clone();
    params.remove("offset");
    for &(key, value) in changes {
        if value.is_empty() {
            params.remove(key);
        } else {
            params.insert(key.into(), value.into());
        }
    }
    esc(&query(&params))
}

fn date(s: &str) -> Option<NaiveDate> {
    (s.len() == 10)
        .then(|| s.parse::<NaiveDate>().ok())
        .flatten()
        .filter(|d| d.to_string() == s && !s.starts_with("0000"))
}

fn account(out: &mut String, row: &Value, viewer: i32) {
    let id = id(row);
    let handle = field(row, "handle");
    let joined = field(row, "joined").split('T').next().unwrap_or_default();
    let count = |name: &str| number(row[name].as_u64().unwrap_or_default());
    let _ = write!(
        out,
        r#"<li data-review-row><div class="review-content"><strong>{}</strong> <a href="/search?q={}">{}</a>
        <p>{}</p><div class="review-meta">Signed up {} · {} · {} · {}<br>
        {} pins created · {} pin views · {} views on their pins"#,
        esc(field(row, "name")),
        component(&format!("user:{handle}")),
        esc(handle),
        esc(field(row, "email")),
        esc(joined),
        esc(field(row, "role")),
        esc(field(row, "provider")),
        if row["verified"] == true {
            "Verified"
        } else {
            "Unverified"
        },
        count("created"),
        count("viewed"),
        count("received")
    );
    if let Some(last) = row["latest"].as_str() {
        let _ = write!(out, " · Latest pin {}", esc(last));
    }
    out.push_str("</div></div>");
    if id > 0 && id != i64::from(viewer) && field(row, "role") != "admin" {
        let target = if handle.is_empty() {
            field(row, "email")
        } else {
            handle
        };
        moderation::action(
            out,
            &format!("/api/users/{id}"),
            "Delete",
            &format!("Delete account {target} (#{id})?"),
            true,
        );
    }
    out.push_str(r#"<span role="status"></span></li>"#);
}

fn chart(out: &mut String, q: &Params, now: NaiveDate, days: i32, data: &[(NaiveDate, u64, u64)]) {
    let earliest = data.first().map(|d| d.0).unwrap_or(now).min(now);
    let unit = traffic::unit(if days == 0 {
        (now - earliest).num_days() + 1
    } else {
        i64::from(days)
    });
    let first = traffic::start(now, days).unwrap_or_else(|| traffic::floor(earliest, unit));
    let mut buckets = BTreeMap::new();
    let (mut live, mut deleted, mut signups) = (0, 0, 0);
    for &(day, n, gone) in data {
        live += n - gone;
        deleted += gone;
        if (first..=now).contains(&day) {
            *buckets.entry(traffic::floor(day, unit)).or_insert(0_u64) += n;
            signups += n;
        }
    }
    let mut rows = Vec::new();
    let mut total = live + deleted - signups;
    let mut day = first;
    while day <= now {
        let next = match unit {
            "week" => day + Days::new(7),
            "month" => day + Months::new(1),
            _ => day + Days::new(1),
        };
        let n = buckets.get(&day).copied().unwrap_or_default();
        total += n;
        rows.push((day, (next - Days::new(1)).min(now), n, total));
        day = next;
    }
    out.push_str(r#"<p class="traffic-intro">Only administrators can list or delete users. Select a sign-up period to see its active accounts.</p><div class="traffic-report review-signups"><nav class="traffic-switch" aria-label="Time range">"#);
    for (d, label) in traffic::PERIODS {
        let current = if days == d {
            r#" aria-current="page""#
        } else {
            ""
        };
        let period = if d == 0 {
            "all".to_owned()
        } else {
            d.to_string()
        };
        let _ = write!(
            out,
            r#"<a href="?{}"{current}>{label}</a>"#,
            edit(q, &[("days", &period), ("from", ""), ("to", "")])
        );
    }
    let _ = write!(
        out,
        r#"</nav><div class="traffic-stats"><section>Total users<strong>{}</strong><small>{} deleted</small></section>
       <section>Sign-ups<strong>{}</strong><small>Selected period</small></section>
       <section>Sign-up rate<strong>{:.1}</strong><small>per {unit}</small></section></div>
       <section class="traffic-panel traffic-plot"><header><h2>Sign-ups per {unit}</h2><div><div class="traffic-switch" role="group" aria-label="Display">
       <label><input type="radio" name="signup-view" value="chart" checked>Chart</label>
       <label><input type="radio" name="signup-view" value="table">Table</label></div></div></header>
       <div class="traffic-bars signup-bars">"#,
        number(live),
        number(deleted),
        number(signups),
        signups as f64 / rows.len().max(1) as f64
    );
    let scale = buckets.values().copied().max().unwrap_or(1).max(1);
    let mut table = String::new();
    for (day, end, n, total) in rows {
        let from = day.to_string();
        let to = end.to_string();
        let selected = q.get("from") == Some(&from) && q.get("to") == Some(&to);
        let target = if selected {
            edit(q, &[("from", ""), ("to", "")])
        } else {
            edit(q, &[("from", &from), ("to", &to)])
        };
        let current = if selected {
            r#" aria-current="true""#
        } else {
            ""
        };
        let range = if end == day {
            from
        } else {
            format!("{from} – {to}")
        };
        let label = format!("{range} · {n} sign-ups · {total} accounts by then");
        let height = (n * 160 / scale).max(1);
        let y = 160 - height;
        let _ = write!(
            out,
            r##"<a href="?{target}#user-list"{current} title="{label}" aria-label="{label}"><svg viewBox="0 0 10 160" preserveAspectRatio="none" aria-hidden="true"><rect y="{y}" height="{height}" width="10"/></svg></a>"##
        );
        let _ = write!(
            table,
            r##"<tr><td><a href="?{target}#user-list"{current}>{range}</a></td><td>{n}</td><td>{total}</td></tr>"##
        );
    }
    let _ = write!(
        out,
        r#"</div><div class="signup-range"><span>{first}</span><span>{now} UTC</span></div>
       <div class="traffic-periods"><table><thead><tr><th>{unit}</th><th>Sign-ups</th><th>Accounts by then</th></tr></thead><tbody>{table}</tbody></table></div></section></div>"#
    );
}

pub(super) async fn report(
    out: &mut String,
    tx: &Transaction<'_>,
    report: &Report,
    q: &Params,
    viewer: i32,
) -> Result<()> {
    let get = |k: &str| q.get(k).map(String::as_str).unwrap_or_default().trim();
    let sort = SORTS
        .iter()
        .find(|s| s.0 == get("sort"))
        .map_or("signup", |s| s.0);
    let asc = get("dir") == "asc";
    let days = match get("days") {
        "all" => 0,
        "90" => 90,
        "365" => 365,
        _ => 30,
    };
    let period = if days == 0 {
        "all".into()
    } else {
        days.to_string()
    };
    let from = date(get("from"));
    let to = date(get("to"));
    let filter = get("q");
    let offset = get("offset")
        .parse::<i64>()
        .unwrap_or_default()
        .clamp(0, 1_000_000);
    let daily=tx.query(r#"SELECT ("utcCreatedDateTime" AT TIME ZONE 'UTC')::date,count(*),count(*) FILTER (WHERE "utcDeletedDateTime" IS NOT NULL) FROM "User" GROUP BY 1 ORDER BY 1"#,&[]).await.map_err(db_error)?
        .into_iter().map(|r|(r.get(0),r.get::<_,i64>(1) as u64,r.get::<_,i64>(2) as u64)).collect::<Vec<_>>();
    chart(out, q, Utc::now().date_naive(), days, &daily);
    let ordered = Report {
        order: order(sort, asc),
        ..*report
    };
    let rows = tx
        .query(&sql(&ordered), &[&days, &filter, &offset, &from, &to])
        .await
        .map_err(db_error)?;
    let total = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or_default();
    let _ = write!(
        out,
        r#"<form class="filters review-filter" id="user-list">
        <input type="hidden" name="days" value="{period}"><input type="hidden" name="sort" value="{sort}"><input type="hidden" name="dir" value="{}">
        <label>Filter results<input type="search" name="q" value="{}"></label><label>Signed up from<input type="date" name="from" value="{}"></label>
        <label>Through<input type="date" name="to" value="{}"></label><button>Apply</button><a href="/admin/users">Reset</a></form>
        <p>{total} active users"#,
        if asc { "asc" } else { "desc" },
        esc(filter),
        from.map(|d| d.to_string()).unwrap_or_default(),
        to.map(|d| d.to_string()).unwrap_or_default()
    );
    if from.is_some() || to.is_some() {
        let _ = write!(
            out,
            r##" · <a href="?{}#user-list">Show all dates</a>"##,
            edit(q, &[("from", ""), ("to", "")])
        );
    }
    out.push_str(r#"</p><nav class="review-sort" aria-label="Sort users">Sort"#);
    for (key, label) in SORTS {
        let active = key == sort;
        let direction = if active && !asc { "asc" } else { "desc" };
        let indicator = match (active, asc) {
            (false, _) => "",
            (true, true) => " ↑",
            (true, false) => " ↓",
        };
        let current = if active {
            r#" aria-current="true""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r##"<a href="?{}#user-list"{current}>{label}{indicator}</a>"##,
            edit(q, &[("sort", key), ("dir", direction)])
        );
    }
    out.push_str(r#"</nav><ul class="review-list">"#);
    for row in rows {
        account(out, &row.get::<_, Value>(0), viewer);
    }
    out.push_str(r#"</ul><p class="review-empty">No matching accounts.</p>"#);
    out.push_str(&pager(q, "/admin/users", offset, 50, total));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_accounts_guard_admin_and_self() {
        for (id, role, allowed) in [(3, "user", true), (4, "admin", false), (5, "user", false)] {
            let mut out = String::new();
            account(
                &mut out,
                &json!({"id":id,"handle":"@a&b","name":"<admin>","role":role,"joined":"2026-08-02T12:30","viewed":2300}),
                5,
            );
            assert!(out.contains("/search?q=user%3A%40a%26b"));
            assert!(out.contains("2,300 pin views"));
            assert!(out.contains("&lt;admin&gt;") && !out.contains("<admin>"));
            assert_eq!(
                out.contains(&format!(r#"data-admin-action="/api/users/{id}""#)),
                allowed
            );
        }
        assert_eq!(order("sql;DROP", false), NEWEST);
        assert_eq!(order("viewed", true), "viewed ASC,joined DESC,id DESC");
        assert!(date("2026-02-29").is_none() && date("2024-02-29").is_some());
        assert!(date("2026-12-2").is_none());
    }

    #[test]
    fn review_signup_drilldown_is_inclusive_and_resets_offset() {
        let now = date("2026-12-30").unwrap();
        let q = Params::from([("q".into(), "a&b".into()), ("offset".into(), "50".into())]);
        let mut html = String::new();
        chart(
            &mut html,
            &q,
            now,
            30,
            &[(date("2026-01-01").unwrap(), 3, 1), (now, 4, 1)],
        );
        for marker in [
            "Total users<strong>5</strong>",
            "2 deleted",
            "4 sign-ups · 7 accounts by then",
            "from=2026-12-30",
            "to=2026-12-30",
            "q=a%26b",
        ] {
            assert!(html.contains(marker), "{marker}");
        }
        assert!(!html.contains("offset="));
        assert_eq!(html.matches("<svg").count(), 30);
        for days in [90, 365, 0] {
            let mut out = String::new();
            chart(&mut out, &Params::default(), now, days, &[]);
            assert!(out.contains("0 sign-ups · 0 accounts by then"));
        }
    }
}
