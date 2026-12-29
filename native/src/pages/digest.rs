// Delivery is disabled unless explicitly enabled for an HTTPS production
// origin. Claims are unique per user and UTC week, including across replicas.
use super::*;
use crate::{author::rights, db_error, social::actor};
use chrono::Datelike;
use jsonwebtoken::{EncodingKey, Header, encode};
use std::time::Duration;
const OFF: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const PINS: &str = r#"WITH feed AS (
 SELECT f."pinId" AS id,1 AS rank,NULL::text AS label FROM "Favorite" f WHERE f."userId"=$1 AND f."utcDeletedDateTime" IS NULL
 UNION ALL SELECT p.id,2,c.name::text FROM "CompanyFollow" f JOIN "Company" c ON c.id=f."companyId" JOIN "Pin" p ON p."companyId"=c.id WHERE f."userId"=$1 AND f."utcDeletedDateTime" IS NULL
 UNION ALL SELECT p.id,3,u."userName"::text FROM "Follow" f JOIN "User" u ON u.id=f."followeeId" JOIN "Pin" p ON p."userId"=u.id WHERE f."followerId"=$1 AND f."utcDeletedDateTime" IS NULL AND u."utcDeletedDateTime" IS NULL
 ), first AS (SELECT DISTINCT ON (p.id) p.id,p.title,p."utcStartDateTime" AS start,p."allDay",r.rank,r.label
 FROM feed r JOIN "Pin" p ON p.id=r.id WHERE p."utcDeletedDateTime" IS NULL AND p."dateConfidence" IS DISTINCT FROM 'cancelled' AND p."utcStartDateTime"<now()+interval '7 days'
 AND p."utcStartDateTime">=CASE WHEN p."allDay" THEN date_trunc('day',now(),'UTC') ELSE now() END
 AND NOT EXISTS(SELECT FROM "CompanyBlock" b WHERE b."userId"=$1 AND b."companyId"=p."companyId")
 AND NOT EXISTS(SELECT FROM "UserBlock" b WHERE (b."blockerId"=$1 AND b."blockedId"=p."userId") OR (b."blockedId"=$1 AND b."blockerId"=p."userId"))
 ORDER BY p.id,r.rank)
 SELECT row_to_json(x) FROM (SELECT *,row_number() OVER(PARTITION BY rank ORDER BY start,id) AS n FROM first) x WHERE n<=8 ORDER BY start,rank,id LIMIT 20"#;
const SEARCH: &str = r#"SELECT row_to_json(x) FROM (SELECT coalesce(nullif(btrim(s.label),''),s.query) AS name,s.query,m.total,m.pins FROM "SearchAlert" s
 JOIN LATERAL (SELECT count(*) AS total,json_agg(match.title ORDER BY match.n) FILTER(WHERE match.n<=5) AS pins FROM (
 SELECT p.title,row_number() OVER(ORDER BY a."utcCreatedDateTime" DESC) AS n FROM "SearchAlertMatch" a JOIN "Pin" p ON p.id=a."pinId"
 WHERE a."searchAlertId"=s.id AND p."utcDeletedDateTime" IS NULL AND a."utcCreatedDateTime">=now()-interval '7 days'
 AND NOT EXISTS(SELECT FROM "CompanyBlock" b WHERE b."userId"=$1 AND b."companyId"=p."companyId")
 AND NOT EXISTS(SELECT FROM "UserBlock" b WHERE (b."blockerId"=$1 AND b."blockedId"=p."userId") OR (b."blockedId"=$1 AND b."blockerId"=p."userId"))
 ) match) m ON m.total>0 WHERE s."userId"=$1 AND s."utcDeletedDateTime" IS NULL AND s."notifyDigest" ORDER BY m.total DESC,s.id) x"#;
const ENABLED: &str = r#"SELECT EXISTS(SELECT FROM "AppSetting" WHERE key='weeklyDigest' AND value->'enabled'='true'::jsonb)"#;
const RECIPIENTS: &str = r#"SELECT u.id FROM "User" u LEFT JOIN "DigestSubscription" s ON s."userId"=u.id WHERE coalesce(s.enabled,true)
 AND u."utcDeletedDateTime" IS NULL AND u.email IS NOT NULL AND u."emailVerifiedDateTime" IS NOT NULL
 AND NOT EXISTS(SELECT FROM "DigestSend" d WHERE d."userId"=u.id AND d."weekStart"=$1) ORDER BY u.id LIMIT 40"#;
fn configured(app: &App) -> bool {
    std::env::var("CHRONOPIN_SEND_DIGEST").as_deref() == Ok("1")
        && std::env::var("CHRONOPIN_ENV").as_deref() == Ok("production")
        && std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
        && std::env::var("RESEND_API_KEY").is_ok_and(|s| !s.is_empty())
        && app.origin.starts_with("https://")
        && app.secret.is_some()
}
fn week(now: DateTime<Utc>) -> Option<NaiveDate> {
    let monday = now.date_naive().checked_sub_days(chrono::Days::new(
        now.weekday().num_days_from_monday() as u64,
    ))?;
    let slot = monday.and_hms_opt(13, 0, 0)?.and_utc();
    (now >= slot && now - slot < chrono::Duration::days(1)).then_some(monday)
}
#[derive(Default)]
struct Counts {
    reasons: [i32; 3],
    total: i32,
}
fn compose(
    origin: &str,
    name: &str,
    unsubscribe: &str,
    send: Option<i32>,
    pins: &[Value],
    matches: &[Value],
) -> (String, String, Counts) {
    let mut counts = Counts::default();
    let mut html = format!("<h1>Your week on Chronopin</h1><p>Hello {},</p>", esc(name));
    let mut text = format!("Your week on Chronopin\n\nHello {name},\n");
    let link = |path: &str| {
        if let Some(id) = send {
            format!("{origin}/api/digest/{id}/click?to={}", component(path))
        } else {
            format!("{origin}{path}")
        }
    };
    for (i, title) in [
        "Pins you watch",
        "From companies you follow",
        "From people you follow",
    ]
    .iter()
    .enumerate()
    {
        for p in pins
            .iter()
            .filter(|p| p["rank"].as_u64() == Some(i as u64 + 1))
        {
            if counts.reasons[i] == 0 {
                let _ = write!(html, "<h2>{title}</h2>");
                let _ = writeln!(text, "\n{title}");
            }
            counts.reasons[i] += 1;
            counts.total += 1;
            let at = DateTime::parse_from_rfc3339(field(p, "start"))
                .ok()
                .map(|t| {
                    t.to_utc()
                        .format(if p["allDay"] == true {
                            "%a, %b %-d"
                        } else {
                            "%a, %b %-d, %H:%M UTC"
                        })
                        .to_string()
                })
                .unwrap_or_default();
            let title = field(p, "title");
            let url = link(&pin_path(id(p) as i32, title));
            let label = field(p, "label");
            let _ = write!(
                html,
                r#"<p>{at} {}<br><a href="{}">{}</a></p>"#,
                esc(label),
                esc(&url),
                esc(title)
            );
            let _ = writeln!(text, "- {at} {label} {title}\n  {url}");
        }
    }
    if !matches.is_empty() {
        html.push_str("<h2>New matches for your saved searches</h2>");
        text.push_str("\nNew matches for your saved searches\n");
        for m in matches {
            let titles = items(m, "pins")
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            counts.total += titles.len() as i32;
            let url = link(&format!("/search?q={}", component(field(m, "query"))));
            let title = format!("{} · {} new", field(m, "name"), m["total"]);
            let _ = write!(
                html,
                r#"<p><a href="{}">{}</a><br>{}</p>"#,
                esc(&url),
                esc(&title),
                esc(&titles.join(" · "))
            );
            let _ = writeln!(text, "- {title} · {}\n  {url}", titles.join(" · "));
        }
    }
    let _ = write!(
        html,
        r#"<hr><a href="{origin}/profile/notifications">Manage preferences</a> · <a href="{}">Unsubscribe</a>"#,
        esc(unsubscribe)
    );
    let _ = writeln!(
        text,
        "\nManage preferences {origin}/profile/notifications\nUnsubscribe {unsubscribe}"
    );
    if let Some(id) = send {
        let _ = write!(
            html,
            r#"<img src="{origin}/api/digest/{id}/open" width="1" height="1" alt="">"#
        );
    }
    (text, html, counts)
}
async fn deliver(app: &App, user: i32, send: Option<i32>) -> Result<(Counts, String)> {
    let db = app.pool.get().await.map_err(db_error)?;
    let row=db.query_opt(r#"SELECT email::text,coalesce(nullif("firstName",''),ltrim("userName"::text,'@'),'there')
 FROM "User" WHERE id=$1 AND "utcDeletedDateTime" IS NULL AND email IS NOT NULL AND
 ($2::boolean OR ("emailVerifiedDateTime" IS NOT NULL AND NOT EXISTS(SELECT FROM "DigestSubscription" WHERE "userId"=$1 AND NOT enabled)))"#,&[&user,&send.is_none()]).await.map_err(db_error)?.ok_or(BAD)?;
    let email: String = row.get(0);
    let name: String = row.get(1);
    let pins = db
        .query(PINS, &[&user])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get(0))
        .collect::<Vec<Value>>();
    let matches = db
        .query(SEARCH, &[&user])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get(0))
        .collect::<Vec<Value>>();
    drop(db);
    if pins.is_empty() && matches.is_empty() {
        return Ok((Counts::default(), email));
    }
    if !configured(app) {
        return Err(OFF);
    }
    let token = encode(
        &Header::default(),
        &json!({"purpose":"digest-unsubscribe","id":user,"iat":Utc::now().timestamp()}),
        &EncodingKey::from_secret(app.secret.as_deref().ok_or(OFF)?.as_bytes()),
    )
    .map_err(|_| OFF)?;
    let unsubscribe = format!("{}/auth/digest-unsubscribe?token={token}", app.origin);
    let (text, html, counts) = compose(&app.origin, &name, &unsubscribe, send, &pins, &matches);
    let from =
        std::env::var("EMAIL_FROM").unwrap_or_else(|_| "Chronopin <noreply@chronopin.com>".into());
    let payload = json!({"from":from,"to":[email],"subject":"Your week on Chronopin","html":html,"text":text,"headers":{"List-Unsubscribe":format!("<{unsubscribe}>"),"List-Unsubscribe-Post":"List-Unsubscribe=One-Click"}});
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| OFF)?;
    let result = client
        .post("https://api.resend.com/emails")
        .bearer_auth(std::env::var("RESEND_API_KEY").map_err(|_| OFF)?)
        .json(&payload)
        .send()
        .await
        .map_err(|_| OFF)?;
    if !result.status().is_success() {
        return Err(OFF);
    }
    Ok((counts, email))
}
pub(super) async fn test(State(app): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let user = actor(&app, &h, true).await?;
    let mut db = app.pool.get().await.map_err(db_error)?;
    let tx = db.transaction().await.map_err(db_error)?;
    if !rights(&tx, user, false).await? {
        return Err(StatusCode::FORBIDDEN);
    }
    tx.commit().await.map_err(db_error)?;
    drop(db);
    let (counts, email) = deliver(&app, user, None).await?;
    let pins = counts.total;
    let message = if pins > 0 {
        format!("Sent {pins} pins to {email}.")
    } else {
        "Nothing is coming up from what you watch or follow in the next 7 days, so nothing was sent.".into()
    };
    Ok(Json(json!({"pins":pins,"message":message})))
}
async fn tick(app: &App, week: NaiveDate) -> Result<()> {
    let db = app.pool.get().await.map_err(db_error)?;
    if !db
        .query_one(ENABLED, &[])
        .await
        .map_err(db_error)?
        .get::<_, bool>(0)
    {
        return Ok(());
    }
    db.execute(r#"UPDATE "DigestSend" SET status='failed',error='Abandoned while building' WHERE status='pending' AND "utcCreatedDateTime"<now()-interval '1 hour'"#,&[]).await.map_err(db_error)?;
    let recipients = db.query(RECIPIENTS, &[&week]).await.map_err(db_error)?;
    drop(db);
    for user in recipients {
        let id: i32 = user.get(0);
        let db = app.pool.get().await.map_err(db_error)?;
        if !db
            .query_one(ENABLED, &[])
            .await
            .map_err(db_error)?
            .get::<_, bool>(0)
        {
            break;
        }
        let Some(claim)=db.query_opt(r#"INSERT INTO "DigestSend"("userId","weekStart") VALUES ($1,$2) ON CONFLICT("userId","weekStart") DO NOTHING RETURNING id"#,&[&id,&week]).await.map_err(db_error)? else{continue};
        let send: i32 = claim.get(0);
        drop(db);
        let (counts, status, error) = match deliver(app, id, Some(send)).await {
            Ok((counts, _)) => {
                let status = if counts.total > 0 { "sent" } else { "skipped" };
                (counts, status, None)
            }
            Err(e) => (
                Counts::default(),
                "failed",
                Some(format!("Digest delivery failed ({e})")),
            ),
        };
        let db = app.pool.get().await.map_err(db_error)?;
        db.execute(r#"UPDATE "DigestSend" SET status=$2::varchar,"watchedCount"=$3,"companyCount"=$4,"followedCount"=$5,"pinCount"=$6,error=$7,"utcSentDateTime"=CASE WHEN $2='sent' THEN now() END WHERE id=$1"#,&[&send,&status,&counts.reasons[0],&counts.reasons[1],&counts.reasons[2],&counts.total,&error]).await.map_err(db_error)?;
        drop(db);
        if status != "skipped" {
            tokio::time::sleep(Duration::from_millis(600)).await
        }
    }
    Ok(())
}
pub(crate) fn start_digest(app: App) {
    if !configured(&app) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            if let Some(key) = week(Utc::now())
                && let Err(e) = tick(&app, key).await
            {
                eprintln!("Weekly digest unavailable ({e})")
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delivery_window() {
        let first = "2026-01-05T13:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert!(week(first - chrono::Duration::seconds(1)).is_none());
        assert_eq!(week(first), week(first + chrono::Duration::hours(23)));
        assert!(week(first + chrono::Duration::hours(24)).is_none());
    }
    #[test]
    fn digest_escapes_html_and_test_mail_is_untracked() {
        let pins = [
            json!({"id":21,"title":"<script>alert()</script>","rank":1,"start":"2026-01-02T00:00:00Z","allDay":true}),
        ];
        for id in [Some(4), None] {
            let (_, html, c) = compose(
                "https://example.invalid",
                "Member",
                "https://example.invalid/off",
                id,
                &pins,
                &[],
            );
            assert_eq!(c.total, 1);
            assert!(!html.contains("<script>"));
            assert_eq!(html.contains("/api/digest/4/click"), id.is_some());
            assert_eq!(html.contains("/api/digest/4/open"), id.is_some());
        }
    }
}
