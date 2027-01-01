// Reports use only explicit column projections. The role check and report query
// share a read-only snapshot. No request parameter supplies a SQL identifier.
use super::*;
use crate::db_error;
use tokio_postgres::IsolationLevel;
mod inventory;
mod moderation;
mod places;
mod traffic;
mod users;

struct Report {
    path: &'static str,
    title: &'static str,
    source: &'static str,
    order: &'static str,
}

const REPORTS: &[Report] = &[
    Report {
        path: "users",
        title: "Users",
        source: users::SOURCE,
        order: users::NEWEST,
    },
    Report {
        path: "pins",
        title: "Pin confidence",
        source: r#"SELECT p.id AS pin,p.title,c.score,p."dateConfidence" AS confidence,p."utcStartDateTime"::date AS starts
        FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL"#,
        order: "score ASC NULLS LAST,pin DESC",
    },
    Report {
        path: "search",
        title: "Search quality",
        source: r#"WITH active AS (
        SELECT id,title,count(*) OVER(PARTITION BY lower(title::text)) AS copies FROM "Pin" WHERE "utcDeletedDateTime" IS NULL)
        SELECT p.id AS pin,p.title,q."textLength" AS characters,q."sourceCount" AS sources,p.copies,
        NOT EXISTS(SELECT FROM "PinMedium" m WHERE m."pinId"=p.id AND m."utcDeletedDateTime" IS NULL) AS missing_image
        FROM active p LEFT JOIN "PinSearchQuality" q ON q."pinId"=p.id
        WHERE coalesce(q."textLength",0)<900 OR coalesce(q."sourceCount",0)<3 OR p.copies>1 OR length(p.title::text)>100
        OR NOT EXISTS(SELECT FROM "PinMedium" m WHERE m."pinId"=p.id AND m."utcDeletedDateTime" IS NULL)"#,
        order: "sources ASC NULLS FIRST,characters ASC,pin DESC",
    },
    Report {
        path: "views",
        title: "Pin views",
        source: r#"SELECT v."pinId" AS pin,p.title,count(*) AS views,count(DISTINCT v.viewer) AS viewers,max(v.day) AS latest
        FROM "PinView" v JOIN "Pin" p ON p.id=v."pinId" WHERE ($1::integer=0 OR v.day>=(now() AT TIME ZONE 'UTC')::date-($1-1)) GROUP BY v."pinId",p.title"#,
        order: "views DESC,pin DESC",
    },
    Report {
        path: "bots",
        title: "Crawler visits",
        source: r#"SELECT day,bot,kind,sum(hits) AS hits,count(DISTINCT path) AS paths,max("utcLastDateTime") AS latest
        FROM "BotVisit" WHERE ($1::integer=0 OR day>=(now() AT TIME ZONE 'UTC')::date-($1-1)) GROUP BY day,bot,kind"#,
        order: "day DESC,hits DESC,bot,kind",
    },
    Report {
        path: "landing",
        title: "Landing pages",
        source: r#"SELECT v.path,v.hits,v.sources,coalesce(c.clicks,0) AS clicks,v.latest FROM
        (SELECT path,sum(hits) AS hits,count(DISTINCT source) AS sources,max(day) AS latest FROM "LandingVisit" WHERE ($1::integer=0 OR day>=(now() AT TIME ZONE 'UTC')::date-($1-1)) GROUP BY path) v
        LEFT JOIN (SELECT "fromPath",sum(hits) clicks FROM "LandingClick" WHERE ($1::integer=0 OR day>=(now() AT TIME ZONE 'UTC')::date-($1-1)) GROUP BY 1) c ON c."fromPath"=v.path"#,
        order: "hits DESC,path",
    },
    Report {
        path: "clicks",
        title: "Shop clicks",
        source: r#"SELECT s.store,s."pinId" AS pin,p.title,count(*) AS clicks,max(s."utcCreatedDateTime") AS latest
        FROM "ShopClick" s LEFT JOIN "Pin" p ON p.id=s."pinId" WHERE ($1::integer=0 OR s."utcCreatedDateTime">=(((now() AT TIME ZONE 'UTC')::date-($1-1))::timestamp AT TIME ZONE 'UTC')) GROUP BY 1,2,3"#,
        order: "clicks DESC,store,pin",
    },
    Report {
        path: "ads",
        title: "Ad placements",
        source: r#"SELECT a.id,coalesce(c."adKey",'ad:'||a.id) AS placement,
        coalesce(a.program,c.program) AS program,coalesce(a.kind,c.kind) AS kind,coalesce(a.store,c.store) AS store,
        a.active,a.weight,a."rewardUsd" AS reward_usd,coalesce(c.clicks,0) AS clicks FROM "Ad" a FULL JOIN
        (SELECT "adKey",max(program) AS program,max(kind) AS kind,max(store) AS store,count(*) AS clicks
         FROM "AdClick" WHERE ($1::integer=0 OR "utcCreatedDateTime">=(((now() AT TIME ZONE 'UTC')::date-($1-1))::timestamp AT TIME ZONE 'UTC'))
         GROUP BY "adKey") c ON c."adKey"='ad:'||a.id"#,
        order: "active DESC NULLS LAST,id DESC,placement",
    },
    Report {
        path: "sponsored",
        title: "Sponsored campaigns",
        source: r#"SELECT id,title,status,plan,"impressionsBought" AS purchased,"impressionsServed" AS served,
        "needsRefund" AS refund,"utcCreatedDateTime" AS created FROM "SponsoredAd""#,
        order: "id DESC",
    },
    Report {
        path: "comments",
        title: "Moderation reports",
        source: moderation::SOURCE,
        order: "hidden DESC,reports DESC,latest DESC,kind,item",
    },
    Report {
        path: "listings",
        title: "Marketplace listings",
        source: r#"SELECT * FROM (
            SELECT l.id,l.title,l."pinId" AS pin,u."userName" AS seller,l.kind,
                CASE WHEN l."utcDeletedDateTime" IS NOT NULL THEN 'removed'
                WHEN l.status='sold' THEN 'closed' WHEN l.status='pending' THEN 'pending' ELSE 'open' END AS status,
                l.price,l.currency,l."utcUpdatedDateTime" AS updated
            FROM "Listing" l JOIN "User" u ON u.id=l."userId") listings
            WHERE ($4::text='all' OR status=$4) AND ($5::text='all' OR kind=$5)"#,
        order: "updated DESC,id DESC",
    },
    Report {
        path: "digest",
        title: "Weekly digest",
        source: r#"SELECT "weekStart" AS week,status,count(*) AS deliveries,sum("openCount") AS opens,sum("clickCount") AS clicks,
        sum("pinCount") AS pins FROM "DigestSend" GROUP BY 1,2"#,
        order: "week DESC,status",
    },
    Report {
        path: "jobs",
        title: "Job history",
        source: r#"SELECT id,"jobId" AS job,trigger,status,driver,"utcStartedDateTime" AS started,"utcFinishedDateTime" AS finished
        FROM "JobRun""#,
        order: "started DESC,id DESC",
    },
    Report {
        path: "jobs/lint",
        title: "Lint findings",
        source: r#"SELECT id,"check" AS rule,severity,"pinId" AS pin,path,message,"utcCreatedDateTime" AS found FROM "OkfLintFinding"
        WHERE ($4::text='' OR "check"::text=$4) AND ($5::text='' OR severity::text=$5)"#,
        order: "id DESC",
    },
    Report {
        path: "settings/translations",
        title: "Translation coverage",
        source: r#"SELECT t.locale,count(*) AS pins,count(t.description) AS descriptions,
        count(t."longFormSummary") AS summaries,max(t."utcUpdatedDateTime") AS latest
        FROM "PinTranslation" t JOIN "Pin" p ON p.id=t."pinId" WHERE p."utcDeletedDateTime" IS NULL GROUP BY 1"#,
        order: "pins DESC,locale",
    },
    Report {
        path: "settings",
        title: "Site settings",
        source: r#"SELECT key AS setting,"utcUpdatedDateTime" AS updated,"userId" AS editor FROM "AppSetting""#,
        order: "updated DESC,setting",
    },
];
type SettingGroup = (&'static str, &'static [(&'static str, &'static str)]);
const SETTINGS: &[SettingGroup] = &[
    (
        "Timeline",
        &[
            ("timeline-confidence", "Timeline confidence"),
            ("timeline-video", "Timeline video"),
            (
                "slider-typing",
                "Exact values and presets on filter sliders",
            ),
            ("hide-thin-pins", "Hide thin pins"),
        ],
    ),
    (
        "Features and delivery",
        &[
            ("personal-bag", "Personal bag"),
            ("weekly-digest", "Weekly digest"),
            ("auto-translate", "Automatic translation"),
            ("site-verification", "Site verification"),
        ],
    ),
    ("Languages", &[("multilingual", "Enabled languages")]),
    (
        "Advertising",
        &[
            ("ad-placements", "Ad placements"),
            ("adsense-slots", "AdSense slots"),
        ],
    ),
];

pub(super) fn routes() -> Router<App> {
    let mut r = Router::new()
        .route(
            "/admin",
            get(|| async { Redirect::temporary("/admin/views") }),
        )
        .route(
            "/admin/lint",
            get(|Query(q): Query<Params>| async move {
                Redirect::temporary(&format!("/admin/jobs/lint?{}", query(&q)))
            }),
        )
        .route(
            "/assets/land-110m.svg",
            get(|| async { asset("image/svg+xml", include_str!("../../static/land-110m.svg")) }),
        )
        .route(
            "/assets/dashboard.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    concat!(
                        include_str!("../../static/amazon-tags.js"),
                        include_str!("../../static/dashboard.js"),
                    ),
                )
            }),
        );
    for report in REPORTS {
        r = r.route(&format!("/admin/{}", report.path), get(page));
    }
    r
}

fn sql(report: &Report) -> String {
    format!(
        r#"SELECT row_to_json(item.*),count(*) OVER() FROM ({}) item
        WHERE $1::integer>=0 AND ($2::text='' OR strpos(lower(row_to_json(item.*)::text),lower($2))>0)
        ORDER BY {} LIMIT 50 OFFSET $3"#,
        report.source, report.order
    )
}

fn settings() -> String {
    let mut out = String::new();
    for &(heading, group) in SETTINGS {
        let _ = write!(
            out,
            r#"<h2>{heading}</h2><div class="setting-grid site-settings">"#
        );
        for &(key, title) in group {
            let _ = write!(
                out,
                r#"<form data-setting="{key}" method="post"><fieldset disabled><legend>{title}</legend><div></div><button>Save</button></fieldset><p role="status">Loading…</p></form>"#
            );
        }
        out.push_str("</div>");
    }
    out.push_str(r#"<script defer src="/assets/dashboard.js"></script><h2>Data tools</h2><div class="admin-tools">"#);
    out.push_str(operations::IMPORTS);
    out.push_str("</div><h2>Recent changes</h2>");
    out
}

fn cell(key: &str, value: &Value) -> String {
    if key == "source"
        && let Some(url) = value.as_str().filter(|s| safe_url(s))
    {
        return format!(
            r#"<a href="{}" target="_blank" rel="noopener noreferrer">Source</a>"#,
            esc(url)
        );
    }
    if key == "pin"
        && let Some(n) = value.as_i64()
    {
        return format!(r#"<a href="/pin/{n}">{n}</a>"#);
    }
    if value.is_null() {
        return "—".into();
    }
    if let Some(s) = value.as_str() {
        if s.chars().count() > 130 {
            return format!(
                "<details><summary>{}…</summary>{}</details>",
                esc(&s.chars().take(90).collect::<String>()),
                esc(s)
            );
        }
        return esc(s);
    }
    esc(&value.to_string())
}

pub(super) fn table(rows: &[Value]) -> String {
    let Some(first) = rows.first().and_then(Value::as_object) else {
        return "<p>No matching records.</p>".into();
    };
    let mut out = String::from(r#"<div class="scrolltable" tabindex="0"><table><thead><tr>"#);
    for k in first.keys() {
        let _ = write!(out, "<th scope=\"col\">{}</th>", esc(&k.replace('_', " ")));
    }
    out.push_str("</tr></thead><tbody>");
    for row in rows {
        out.push_str("<tr>");
        for k in first.keys() {
            let _ = write!(out, "<td>{}</td>", cell(k, &row[k]));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
    out
}

pub(super) fn pager(p: &Params, path: &str, offset: i64, size: i64, total: i64) -> String {
    let mut out = String::from("<nav>");
    for (label, next) in [("← Previous", offset - size), ("Next →", offset + size)] {
        if next < 0 || next >= total && next > offset {
            continue;
        }
        let mut q = p.clone();
        q.insert("offset".into(), next.to_string());
        let _ = write!(
            out,
            r#"<a href="{}?{}">{label}</a>"#,
            esc(path),
            esc(&query(&q))
        );
    }
    out.push_str("</nav>");
    out
}

pub(super) fn navigation(path: &str) -> String {
    let sections: &[(&str, &[(&str, &str)])] = &[
        (
            "Analytics",
            &[
                ("views", "Pin views"),
                ("landing", "Landing pages"),
                ("clicks", "Shop clicks"),
                ("bots", "Crawler visits"),
            ],
        ),
        (
            "Community",
            &[
                ("users", "Users"),
                ("comments", "Moderation"),
                ("listings", "Listings"),
                ("digest", "Weekly digest"),
            ],
        ),
        (
            "Content",
            &[
                ("pins", "Pin confidence"),
                ("search", "Search quality"),
                ("restaurants", "Restaurants"),
                ("settings/translations", "Translations"),
            ],
        ),
        (
            "Advertising",
            &[("ads", "Ad placements"), ("sponsored", "Campaigns")],
        ),
        (
            "System",
            &[
                ("jobs", "Job history"),
                ("jobs/lint", "Lint findings"),
                ("settings", "Site settings"),
            ],
        ),
    ];
    let mut links = String::new();
    let mut current = "";
    for &(group, routes) in sections {
        let _ = write!(
            links,
            r#"<div class="admin-group"><strong>{group}</strong>"#
        );
        for &(route, label) in routes {
            let selected = if route == path {
                current = label;
                r#" aria-current="page""#
            } else {
                ""
            };
            let _ = write!(links, r#"<a href="/admin/{route}"{selected}>{label}</a>"#);
        }
        links.push_str("</div>");
    }
    format!(
        r#"<nav class="admin-nav" aria-label="Administration">
        <div class="admin-nav-head">{}<b>Administration</b>
        <button type="button" hidden aria-controls="admin-sections" aria-expanded="false">Admin <span>{current}</span><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></button></div>
        <div id="admin-sections">{links}</div></nav>"#,
        account::BACK_TO_MENU
    )
}

async fn page(
    State(app): State<App>,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
    Query(q): Query<Params>,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    if viewer <= 0 {
        return Ok(Redirect::temporary("/login").into_response());
    }
    let report = REPORTS
        .iter()
        .find(|r| uri.path().strip_prefix("/admin/") == Some(r.path))
        .ok_or(MISSING)?;
    let mut db = app.db().await?;
    let tx = db
        .build_transaction()
        .read_only(true)
        .isolation_level(IsolationLevel::RepeatableRead)
        .start()
        .await
        .map_err(db_error)?;
    if tx
        .query_opt(
            r#"SELECT 1 FROM "User" WHERE id=$1 AND role='admin' AND "utcDeletedDateTime" IS NULL"#,
            &[&viewer],
        )
        .await
        .map_err(db_error)?
        .is_none()
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let param = |key: &str| q.get(key).map(String::as_str).unwrap_or("").trim();
    let days = match param("days") {
        "all" => 0,
        value => value.parse::<i32>().unwrap_or(30).clamp(1, 365),
    };
    let period = if days == 0 {
        "all".to_owned()
    } else {
        days.to_string()
    };
    let mut out = String::from(r#"<section class="workspace admin-workspace">"#);
    out.push_str(&navigation(report.path));
    let _ = write!(
        out,
        r#"<div class="admin-content"><h1>{}</h1>"#,
        report.title
    );
    if matches!(report.path, "users" | "comments") {
        out.push_str(r#"<link rel="stylesheet" href="/assets/admin-review.css"><script defer src="/assets/admin-review.js"></script>"#);
    }
    if report.path == "users" {
        users::report(&mut out, &tx, report, &q, viewer).await?;
        tx.commit().await.map_err(db_error)?;
        out.push_str("</div></section>");
        return Ok((
            [(header::CACHE_CONTROL, "private, no-store")],
            doc(report.title, "", &out),
        )
            .into_response());
    }
    // Only run the more expensive paginated search on explicit requests.
    let records = param("records") == "1" || q.contains_key("q") || q.contains_key("offset");
    if !records && let Some(charts) = traffic::report(&tx, report.path, days).await? {
        out.push_str(&charts);
        if report.path == "ads" {
            out.push_str(&ads::tracking(&tx).await?);
        }
        tx.commit().await.map_err(db_error)?;
        let _ = write!(
            out,
            r#"<a href="?days={period}&amp;records=1">Browse and filter records</a></div></section>"#
        );
        return Ok((
            [(header::CACHE_CONTROL, "private, no-store")],
            doc(report.title, "", &out),
        )
            .into_response());
    }
    let offset = param("offset")
        .parse::<i64>()
        .unwrap_or(0)
        .clamp(0, 1000000);
    let (filter, rule, severity) = (param("q"), param("check"), param("severity"));
    let listing_status = match param("status") {
        value @ ("all" | "pending" | "closed" | "removed" | "open") => value,
        _ if !filter.is_empty() => "all",
        _ => "open",
    };
    let listing_kind = match param("kind") {
        value @ ("item" | "vehicle" | "home" | "job") => value,
        _ => "all",
    };
    let record_days = traffic::record_days(Utc::now().date_naive(), days);
    let mut args: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
        vec![&record_days, &filter, &offset];
    if report.path == "jobs/lint" {
        args.push(&rule);
        args.push(&severity);
    } else if report.path == "listings" {
        args.push(&listing_status);
        args.push(&listing_kind);
    }
    let rows = tx.query(&sql(report), &args).await.map_err(db_error)?;
    if matches!(report.path, "pins" | "listings") {
        out.push_str(&inventory::report(&tx, report.path == "pins", days).await?);
    }
    tx.commit().await.map_err(db_error)?;
    let total = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or(0);
    let values = rows
        .into_iter()
        .map(|r| r.get::<_, Value>(0))
        .collect::<Vec<_>>();
    if report.source.contains("$1") {
        let _ = write!(out, r#"<a href="?days={period}">Back to report</a>"#);
    }
    if report.path == "sponsored" {
        out.push_str(&ads::controls(true));
        let open = if records { " open" } else { "" };
        let _ = write!(
            out,
            r#"<details{open}><summary>Search all campaign records</summary>"#
        );
    }
    if report.path == "settings/translations" {
        out.push_str(&translations::controls());
    }
    if report.path == "digest" {
        out.push_str(operations::DIGEST);
    }
    if report.path == "settings" {
        out.push_str(&settings());
    }
    let _ = write!(
        out,
        r#"<form class="filters"><label>Filter results<input type="search" name="q" value="{}"></label>"#,
        esc(filter)
    );
    if matches!(report.path, "pins" | "listings") {
        let _ = write!(out, r#"<input type="hidden" name="days" value="{period}">"#);
    }
    if report.path == "listings" {
        inventory::filters(&mut out, listing_status, listing_kind);
    }
    if report.source.contains("$1") && days == 0 {
        out.push_str(r#"<input type="hidden" name="days" value="all">"#);
    } else if report.source.contains("$1") {
        let _ = write!(
            out,
            r#"<label>Past days<input type="number" min="1" max="365" name="days" value="{days}"></label>"#
        );
    }
    if report.path == "jobs/lint" {
        let _ = write!(
            out,
            r#"<label>Check<input name="check" value="{}"></label><label>Severity<input name="severity" value="{}"></label>"#,
            esc(rule),
            esc(severity)
        );
    }
    let _ = write!(
        out,
        r#"<button>Apply</button><a href="{}">Reset</a></form>"#,
        esc(uri.path())
    );
    if total > 0 {
        let _ = write!(
            out,
            "<p>{}–{} of {total} records</p>",
            offset + 1,
            offset + values.len() as i64
        );
    }
    if report.path == "comments" {
        moderation::render(&mut out, &values);
    } else {
        out.push_str(&table(&values));
    }
    out.push_str(&pager(&q, uri.path(), offset, 50, total));
    if report.path == "sponsored" {
        out.push_str("</details>");
    }
    out.push_str("</div></section>");
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        doc(report.title, "", &out),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_links_to_every_report_and_marks_only_the_current_one() {
        for report in REPORTS {
            let html = navigation(report.path);
            assert!(html.contains(&format!(
                r#"href="/admin/{}" aria-current="page""#,
                report.path
            )));
            assert_eq!(html.matches(r#"aria-current="page""#).count(), 1);
            assert_eq!(html.matches(r#"href="/admin/"#).count(), REPORTS.len() + 1);
        }
        assert!(navigation("settings").contains(r#"href="/admin/restaurants""#));
    }

    #[test]
    fn registered_reports_have_unique_routes_and_no_account_secrets() {
        let mut seen = std::collections::HashSet::new();
        for r in REPORTS {
            assert!(seen.insert(r.path));
            assert!(!r.source.contains("password") && !r.source.contains("salt"));
            assert!(sql(r).contains("LIMIT 50 OFFSET $3"));
        }
        assert_eq!(seen.len(), 16);
    }
    #[test]
    fn untrusted_cells_and_filters_are_escaped() {
        let html = table(&[json!({"pin":4,"title":"<script>alert(1)</script>"})]);
        assert!(html.contains("/pin/4"));
        assert!(!html.contains("<script>"));
        let p = Params::from([("q".into(), "x&z=\"wow\"".into())]);
        assert!(pager(&p, "/admin/users", 0, 50, 51).contains("x%26z%3D%22wow%22"));
    }
}
