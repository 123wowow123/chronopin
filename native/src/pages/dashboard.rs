// Reports use only explicit column projections. The role check and report query
// share a read-only snapshot. No request parameter supplies a SQL identifier.
use super::*;
use crate::db_error;
use tokio_postgres::IsolationLevel;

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
        source: r#"SELECT u.id,u."userName" AS handle,u.role,u.provider,u."utcCreatedDateTime"::date AS joined,
        u."emailVerifiedDateTime" IS NOT NULL AS verified,coalesce(p.n,0) AS pins,p.latest
        FROM "User" u LEFT JOIN (SELECT "userId",count(*) n,max("utcCreatedDateTime")::date latest FROM "Pin" WHERE "utcDeletedDateTime" IS NULL GROUP BY 1) p ON p."userId"=u.id WHERE u."utcDeletedDateTime" IS NULL"#,
        order: "id DESC",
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
        FROM "PinView" v JOIN "Pin" p ON p.id=v."pinId" WHERE v.day>=current_date-($1-1) GROUP BY v."pinId",p.title"#,
        order: "views DESC,pin DESC",
    },
    Report {
        path: "bots",
        title: "Crawler visits",
        source: r#"SELECT day,bot,kind,sum(hits) AS hits,count(DISTINCT path) AS paths,max("utcLastDateTime") AS latest
        FROM "BotVisit" WHERE day>=current_date-($1-1) GROUP BY day,bot,kind"#,
        order: "day DESC,hits DESC,bot,kind",
    },
    Report {
        path: "landing",
        title: "Landing pages",
        source: r#"SELECT v.path,v.hits,v.sources,coalesce(c.clicks,0) AS clicks,v.latest FROM
        (SELECT path,sum(hits) AS hits,count(DISTINCT source) AS sources,max(day) AS latest FROM "LandingVisit" WHERE day>=current_date-($1-1) GROUP BY path) v
        LEFT JOIN (SELECT "fromPath",sum(hits) clicks FROM "LandingClick" WHERE day>=current_date-($1-1) GROUP BY 1) c ON c."fromPath"=v.path"#,
        order: "hits DESC,path",
    },
    Report {
        path: "clicks",
        title: "Shop clicks",
        source: r#"SELECT s.store,s."pinId" AS pin,p.title,count(*) AS clicks,max(s."utcCreatedDateTime") AS latest
        FROM "ShopClick" s LEFT JOIN "Pin" p ON p.id=s."pinId" WHERE s."utcCreatedDateTime">=current_date-($1-1) GROUP BY 1,2,3"#,
        order: "clicks DESC,store,pin",
    },
    Report {
        path: "ads",
        title: "Ad placements",
        source: r#"SELECT a.id,a.program,a.kind,a.store,a.active,a.weight,a."rewardUsd" AS reward_usd,
        coalesce(c.clicks,0) AS clicks FROM "Ad" a LEFT JOIN
        (SELECT program,count(*) AS clicks FROM "AdClick" WHERE "utcCreatedDateTime">=current_date-($1-1) GROUP BY program) c ON c.program=a.program"#,
        order: "active DESC,id DESC",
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
        source: r#"SELECT 'Comment' AS kind,"commentId" AS item,reason::text,count(*) AS reports,max("utcCreatedDateTime") AS latest
        FROM "CommentReport" WHERE "utcDismissedDateTime" IS NULL GROUP BY 2,3 UNION ALL
        SELECT 'Message',"messageId",reason::text,count(*),max("utcCreatedDateTime") FROM "MessageReport" WHERE "utcDismissedDateTime" IS NULL GROUP BY 2,3 UNION ALL
        SELECT 'Photo',"photoId",reason::text,count(*),max("utcCreatedDateTime") FROM "PinPhotoFlag" WHERE "utcResolvedDateTime" IS NULL GROUP BY 2,3"#,
        order: "reports DESC,latest DESC,kind,item",
    },
    Report {
        path: "listings",
        title: "Marketplace listings",
        source: r#"SELECT l.id,l.title,l."pinId" AS pin,u."userName" AS seller,l.kind,l.status,l.price,l.currency,l."utcUpdatedDateTime" AS updated
        FROM "Listing" l JOIN "User" u ON u.id=l."userId" WHERE l."utcDeletedDateTime" IS NULL"#,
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
const SETTINGS: &[(&str, &str)] = &[
    ("timeline-confidence", "Timeline confidence"),
    ("timeline-video", "Timeline video"),
    (
        "slider-typing",
        "Exact values and presets on filter sliders",
    ),
    ("auto-translate", "Automatic translation"),
    ("multilingual", "Languages"),
    ("personal-bag", "Personal bag"),
    ("hide-thin-pins", "Hide thin pins"),
    ("weekly-digest", "Weekly digest"),
    ("ad-placements", "Ad placements"),
    ("adsense-slots", "AdSense slots"),
    ("site-verification", "Site verification"),
];

pub(super) fn routes() -> Router<App> {
    let mut r = Router::new()
        .route(
            "/admin",
            get(|| async { Redirect::temporary("/admin/users") }),
        )
        .route(
            "/admin/lint",
            get(|Query(q): Query<Params>| async move {
                Redirect::temporary(&format!("/admin/jobs/lint?{}", query(&q)))
            }),
        )
        .route(
            "/assets/dashboard.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../static/dashboard.js"),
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
        WHERE $1::integer>0 AND ($2::text='' OR strpos(lower(row_to_json(item.*)::text),lower($2))>0)
        ORDER BY {} LIMIT 50 OFFSET $3"#,
        report.source, report.order
    )
}

fn settings() -> String {
    let mut out = String::from(r#"<div class="setting-grid">"#);
    for (key, title) in SETTINGS {
        let _ = write!(
            out,
            r#"<form data-setting="{key}" method="post"><fieldset disabled><legend>{title}</legend><div></div><button>Save</button></fieldset><p role="status">Loading…</p></form>"#
        );
    }
    out.push_str(
        r#"</div><script defer src="/assets/dashboard.js"></script><h2>Recent changes</h2>"#,
    );
    out
}

fn cell(key: &str, value: &Value) -> String {
    if key == "source"
        && let Some(url) = value.as_str().filter(|s| safe_url(s))
    {
        return format!(r#"<a href="{}" rel="noreferrer">Source</a>"#, esc(url));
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
    render_table(rows, false)
}
fn render_table(rows: &[Value], moderate: bool) -> String {
    let Some(first) = rows.first().and_then(Value::as_object) else {
        return "<p>No matching records.</p>".into();
    };
    let mut out = String::from(r#"<div class="scrolltable" tabindex="0"><table><thead><tr>"#);
    for k in first.keys() {
        let _ = write!(out, "<th scope=\"col\">{}</th>", esc(&k.replace('_', " ")));
    }
    if moderate {
        out.push_str("<th>Resolve</th>");
    }
    out.push_str("</tr></thead><tbody>");
    for row in rows {
        out.push_str("<tr>");
        for k in first.keys() {
            let _ = write!(out, "<td>{}</td>", cell(k, &row[k]));
        }
        if moderate {
            let kind = field(row, "kind").to_ascii_lowercase();
            let id = row["item"].as_i64().unwrap_or(0);
            let action = if kind == "photo" {
                "Dismiss all and restore photo"
            } else {
                "Dismiss all"
            };
            let _ = write!(
                out,
                r#"<td><form method="post" action="/api/admin/{kind}-reports/{id}" data-request="dismiss" data-method="DELETE"><button disabled>{action}</button><span role="status"></span></form></td>"#
            );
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
    let days = param("days").parse::<i32>().unwrap_or(30).clamp(1, 365);
    let offset = param("offset")
        .parse::<i64>()
        .unwrap_or(0)
        .clamp(0, 1000000);
    let (filter, rule, severity) = (param("q"), param("check"), param("severity"));
    let mut args: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = vec![&days, &filter, &offset];
    if report.path == "jobs/lint" {
        args.push(&rule);
        args.push(&severity);
    }
    let rows = tx.query(&sql(report), &args).await.map_err(db_error)?;
    // The preview must not depend on the 50 pins on the current report page.
    let mut distribution = Vec::new();
    if report.path == "pins" {
        let scores=tx.query(r#"SELECT c.score::int,count(*) FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id WHERE p."utcDeletedDateTime" IS NULL GROUP BY c.score"#,&[]).await.map_err(db_error)?;
        for row in scores {
            distribution.push((row.get::<_, Option<i32>>(0), row.get::<_, i64>(1)));
        }
    }
    tx.commit().await.map_err(db_error)?;
    let total = rows.first().map(|r| r.get::<_, i64>(1)).unwrap_or(0);
    let values = rows
        .into_iter()
        .map(|r| r.get::<_, Value>(0))
        .collect::<Vec<_>>();
    let mut out = String::from(r#"<section class="workspace"><nav aria-label="Administration">"#);
    for r in REPORTS {
        let current = if r.path == report.path {
            r#" aria-current="page""#
        } else {
            ""
        };
        let _ = write!(
            out,
            r#"<a href="/admin/{}"{current}>{}</a>"#,
            r.path, r.title
        );
    }
    out.push_str(r#"<a href="/admin/restaurants">Restaurants</a>"#);
    let _ = write!(out, "</nav><h1>{}</h1>", report.title);
    if report.path == "pins" {
        let distribution = esc(&json!(distribution).to_string());
        let _ = write!(
            out,
            r#"<div class="setting-grid"><form data-setting="timeline-confidence" data-scores="{distribution}" method="post">
        <fieldset disabled><legend>Timeline confidence filter</legend>
        <p>This setting affects the home timeline and the default pins map. Search and watched lists are unchanged. Pins without a score remain eligible.</p>
        <div></div><button disabled>Save</button></fieldset><p role="status">Loading…</p>
        </form></div><script defer src="/assets/dashboard.js"></script>"#
        );
    }
    if report.path == "sponsored" {
        out.push_str(&ads::controls(true));
    }
    if report.path == "settings/translations" {
        out.push_str(&translations::controls());
    }
    if report.path == "digest" {
        out.push_str(operations::DIGEST);
    }
    if report.path == "settings" {
        out.push_str(operations::IMPORTS);
        out.push_str(&settings());
    }
    let _ = write!(
        out,
        r#"<form class="filters"><label>Filter results<input type="search" name="q" value="{}"></label>"#,
        esc(filter)
    );
    if report.source.contains("$1") {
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
        r#"<button>Apply</button><a href="{}">Reset</a></form><p>{total} records</p>"#,
        esc(uri.path())
    );
    out.push_str(&render_table(&values, report.path == "comments"));
    if report.path == "comments" {
        out.push_str(r#"<script defer src="/assets/forms.js"></script>"#);
    }
    out.push_str(&pager(&q, uri.path(), offset, 50, total));
    out.push_str("</section>");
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
