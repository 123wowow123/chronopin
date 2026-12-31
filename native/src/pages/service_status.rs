//! Service-level uptime for product launches and current model releases.
//! A pin supplies an ID, never a host. Only the service definitions below
//! can select an outbound destination or the source link shown to readers.
use super::*;
use regex::Regex;
use std::{
    sync::LazyLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

struct Vendor {
    slug: &'static str,
    name: &'static str,
    host: &'static str,
    title: Regex,
    cache: Mutex<Option<(Instant, Option<String>)>>,
}

static SERVICES: LazyLock<Vec<Vendor>> = LazyLock::new(|| {
    [
        ("cursor", "Cursor", "status.cursor.com", r"^cursor\b"),
        (
            "anthropic",
            "Anthropic (Claude)",
            "status.claude.com",
            r"\b(claude|anthropic)\b",
        ),
        (
            "openai",
            "OpenAI",
            "status.openai.com",
            r"\b(gpt|chatgpt|openai|sora|codex|o[1-9])\b",
        ),
        (
            "mistral-ai",
            "Mistral AI",
            "status.mistral.ai",
            r"\bmistral\b",
        ),
        (
            "perplexity",
            "Perplexity",
            "status.perplexity.com",
            r"\bperplexity\b",
        ),
    ]
    .into_iter()
    .map(|(slug, name, host, re)| Vendor {
        slug,
        name,
        host,
        title: Regex::new(&format!("(?i){re}")).unwrap(),
        cache: Mutex::new(None),
    })
    .collect()
});
static PRODUCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^cursor\b").unwrap());

fn vendor(title: &str, model: bool) -> Option<&'static Vendor> {
    let title = title.trim_start();
    if !model && !PRODUCT.is_match(title) {
        return None;
    }
    SERVICES.iter().find(|v| v.title.is_match(title))
}

pub(super) fn mount(p: &Value) -> String {
    let title = p["originalTitle"]
        .as_str()
        .unwrap_or_else(|| field(p, "title"));
    let model = items(p, "tags").iter().any(|t| t["name"] == "AI Models")
        || items(p, "categories").iter().any(|c| c == "AI Models");
    if vendor(title, model).is_some() {
        format!(r#"<div data-service-status="{}" hidden></div>"#, id(p))
    } else {
        String::new()
    }
}

// Category and topic names are both persisted as PinTag rows. UNION also
// bounds the traversal in case a malformed thread points back to a parent.
const ELIGIBLE: &str = r#"WITH RECURSIVE root AS (
 SELECT p.id,p.title,EXISTS (SELECT FROM "PinTag" t WHERE t."pinId"=p.id AND name='AI Models') AS model
 FROM "Pin" p WHERE p.id=$1 AND p."utcDeletedDateTime" IS NULL
 AND NOT EXISTS(SELECT FROM "CompanyBlock" b WHERE b."userId"=$2 AND b."companyId"=p."companyId")
 AND NOT EXISTS(SELECT FROM "UserBlock" b WHERE (b."blockerId",b."blockedId") IN (($2,p."userId"),(p."userId",$2)))
), chain(id) AS (
 SELECT id FROM root WHERE model
 UNION SELECT p.id FROM "Pin" p JOIN chain ON chain.id=p."parentId" WHERE p."utcDeletedDateTime" IS NULL
), released AS (
 SELECT p.id FROM chain JOIN "Pin" p ON p.id=chain.id
 WHERE p."utcStartDateTime"<=now()
 AND p.title !~* '\m(preview|beta|experimental|retire[sd]?|deprecat\w*|shuts|shut down|predicted|announces?|announced|unveil\w*)\M'
 AND EXISTS(SELECT FROM "PinTag" WHERE "pinId"=p.id AND name='AI Models')
 AND NOT EXISTS(SELECT FROM "PinTag" WHERE "pinId"=p.id AND name IN ('Predicted','Prediction Market','Polymarket','Kalshi'))
) SELECT title,model FROM root WHERE NOT model OR (SELECT array_agg(id) FROM released)=ARRAY[$1::int]"#;

fn state(s: &str) -> Option<&'static str> {
    Some(match s {
        "up" => "Operational",
        "warning" => "Partial outage",
        "maintenance" => "Maintenance",
        "down" => "Outage",
        _ => return None,
    })
}
fn render(v: &Vendor, row: &Value) -> Option<String> {
    let status = field(row, "status");
    let label = state(status)?;
    let url = format!("https://{}", v.host);
    let checked = DateTime::parse_from_rfc3339(field(row, "checkedAt"))
        .ok()?
        .to_utc();
    if !(0..600).contains(&(Utc::now() - checked).num_seconds()) {
        return None;
    }
    let days = items(row, "days");
    let pct = row["uptimePct"].as_f64()?;
    let down = row["downMinutes"].as_u64()?;
    let warning = row["degradedMinutes"].as_u64()?;
    if !(7..=30).contains(&days.len())
        || !(0.0..=100.).contains(&pct)
        || down.max(warning) > days.len() as u64 * 1440
    {
        return None;
    }
    let mut html = format!(
        r#"<section class="service-status" data-expires="{}" aria-label="Service uptime"><h2>Service uptime</h2><div>"#,
        checked.timestamp_millis() + 600_000
    );
    if status != "up" {
        let _ = write!(
            html,
            r#"<p role="status" class="{status}">{label} · {}</p>"#,
            esc(row["headline"].as_str().unwrap_or(v.name))
        );
    }
    let _ = write!(
        html,
        r#"<strong>{pct:.2}%</strong> estimated uptime over the last {} days · {}"#,
        days.len(),
        v.name
    );
    if status == "up" {
        html.push_str(r#" <b class="up">Operational</b>"#);
    }
    html.push_str(r#"<div role="list" aria-label="Daily status, oldest first">"#);
    let mut last = None;
    for day in days {
        let date = NaiveDate::parse_from_str(field(day, "d"), "%Y-%m-%d").ok()?;
        if last.is_some_and(|prev: NaiveDate| prev.succ_opt() != Some(date)) {
            return None;
        }
        last = Some(date);
        let s = field(day, "s");
        let title = format!("{date} · {}", state(s)?);
        let _ = write!(
            html,
            r#"<span role="listitem" title="{title}" aria-label="{title}" class="{s}"></span>"#
        );
    }
    let age = Utc::now()
        .date_naive()
        .signed_duration_since(last?)
        .num_days();
    if !(0..=1).contains(&age) {
        return None;
    }
    html.push_str("</div>");
    let incidents = items(row, "incidents");
    if !incidents.is_empty() {
        html.push_str("<h3>Recent incidents</h3><ul>");
        for incident in incidents.iter().take(5) {
            let (class, label) = match field(incident, "severity") {
                "down" => ("down", "Down"),
                "maintenance" => ("maintenance", "Maintenance"),
                "warn" => ("warning", "Warn"),
                _ => continue,
            };
            let Ok(start) = DateTime::parse_from_rfc3339(field(incident, "startedAt")) else {
                continue;
            };
            let _ = write!(
                html,
                r#"<li><b class="{class}">{label}</b> {} <small>{} · {}</small></li>"#,
                esc(field(incident, "name")),
                esc(field(incident, "duration")),
                start.date_naive()
            );
        }
        html.push_str("</ul>");
    }
    let checked = checked.format("%H:%M UTC");
    let _ = write!(
        html,
        r#"<small><a href="{url}" rel="nofollow noopener" target="_blank">Vendor status page</a> · checked {checked} · {down} min down, {warning} min degraded. Uptime counts major and critical incidents across the entire service.</small></div></section>"#
    );
    Some(html)
}

// Incident windows often overlap across components. Merge before summing.
fn seconds(spans: &[(i64, i64)], from: i64, to: i64) -> i64 {
    let mut end = from;
    let mut total = 0;
    for &(a, b) in spans {
        let start = a.max(end);
        let stop = b.min(to);
        if stop > start {
            total += stop - start;
            end = stop;
        }
    }
    total
}

fn parse(summary: &Value, recent: &Value, now: DateTime<Utc>) -> Option<Value> {
    let status = match field(&summary["status"], "indicator") {
        "none" => "up",
        "minor" => "warning",
        "major" | "critical" => "down",
        "maintenance" => "maintenance",
        _ => return None,
    };
    let mut headline = vec![field(&summary["status"], "description")];
    let open = summary["incidents"].as_array()?;
    headline.extend(open.iter().filter_map(|v| v["name"].as_str()));
    let headline = headline
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let today = now.date_naive().and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    let start = today - 29 * 86400;
    let end = now.timestamp();
    let recent = recent["incidents"].as_array()?;
    let mut intervals = [Vec::new(), Vec::new(), Vec::new()];
    let mut incidents = Vec::new();
    let mut earliest = end;
    let mut active = std::collections::HashSet::new();
    for incident in recent {
        let name = incident["name"].as_str()?;
        let began = incident["started_at"]
            .as_str()
            .or_else(|| incident["created_at"].as_str())?;
        let a = DateTime::parse_from_rfc3339(began).ok()?.timestamp();
        earliest = earliest.min(a);
        let resolved = incident["resolved_at"].as_str();
        let b = if let Some(s) = resolved {
            DateTime::parse_from_rfc3339(s).ok()?.timestamp()
        } else {
            if field(incident, "status") == "resolved" {
                return None;
            }
            active.insert(name);
            end
        };
        if a > end || a > b || b < start {
            continue;
        }
        let (class, index) = match field(incident, "impact") {
            "maintenance" => ("maintenance", 2),
            "critical" | "major" => ("down", 0),
            "minor" => ("warn", 1),
            "none" => continue,
            _ => return None,
        };
        intervals[index].push((a, b));
        let mins = ((b - a + 30) / 60).max(1);
        let duration = if mins >= 60 {
            format!("{}h {}m", mins / 60, mins % 60)
        } else {
            format!("{mins}m")
        };
        incidents.push((
            a,
            json!({"severity":class,"name":name,"startedAt":began,"duration":duration}),
        ));
    }
    // Statuspage's recent list can truncate busy months or lag behind the
    // summary. Neither case is evidence of an incident-free interval.
    if (recent.len() >= 50 && earliest > start)
        || open.iter().any(|v| !active.contains(field(v, "name")))
    {
        return None;
    }
    for group in &mut intervals {
        group.sort_unstable();
    }
    incidents.sort_by_key(|(start, _)| std::cmp::Reverse(*start));
    let incidents: Vec<_> = incidents.into_iter().take(5).map(|(_, v)| v).collect();
    let mut days = Vec::new();
    for i in 0..30 {
        let day = start + i * 86400;
        let state = intervals
            .iter()
            .position(|spans| seconds(spans, day, (day + 86400).min(end)) > 0)
            .map_or("up", |i| ["down", "warning", "maintenance"][i]);
        days.push(json!({"d":DateTime::from_timestamp(day,0)?.date_naive(),"s":state}));
    }
    let down = seconds(&intervals[0], start, end);
    let warning = seconds(&intervals[1], start, end);
    let pct = 100.0 * (1.0 - down as f64 / (end - start) as f64);
    Some(
        json!({"days":days,"incidents":incidents,"status":status,"headline":headline,
        "uptimePct":pct,"downMinutes":(down+30)/60,"degradedMinutes":(warning+30)/60,"checkedAt":now}),
    )
}

async fn read(client: &reqwest::Client, v: &Vendor, file: &str) -> Option<Value> {
    let mut response = client
        .get(format!("https://{}/api/v2/{file}.json", v.host))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 2_000_000 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).ok()
}

async fn refresh(v: &Vendor) -> Option<String> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(6))
        .user_agent("ChronopinStatus/1.0")
        .build()
        .ok()?;
    let (summary, recent) =
        tokio::join!(read(&client, v, "summary"), read(&client, v, "incidents"));
    render(v, &parse(&summary?, &recent?, Utc::now())?)
}

async fn live(v: &Vendor) -> Option<String> {
    // One refresh at a time per service, independent of pin, language or viewer.
    let mut slot = v.cache.lock().await;
    if let Some((until, body)) = &*slot
        && *until > Instant::now()
    {
        return body.clone();
    }
    let started = Instant::now();
    let result = refresh(v).await;
    let ttl = if result.is_some() { 600 } else { 120 };
    *slot = Some((started + Duration::from_secs(ttl), result.clone()));
    result
}

pub(super) async fn fragment(
    State(app): State<App>,
    Path(pin): Path<i32>,
    headers: HeaderMap,
) -> Result<Response> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let db = app.db().await?;
    let row = db
        .query_opt(ELIGIBLE, &[&pin, &viewer])
        .await
        .map_err(crate::db_error)?
        .ok_or(MISSING)?;
    let v = vendor(row.get(0), row.get(1)).ok_or(MISSING)?;
    let saved = db
        .query_opt(
            r#"SELECT to_jsonb(s) FROM "ServiceStatus" s WHERE slug=$1 AND source='official'
        AND "sourceUrl"=$2 AND "checkedAt" BETWEEN now()-interval '10 minutes' AND now()"#,
            &[&v.slug, &format!("https://{}", v.host)],
        )
        .await
        .map_err(crate::db_error)?;
    drop(db);
    let mut body = saved.and_then(|s| render(v, &s.get(0)));
    if body.is_none()
        && !cfg!(test)
        && std::env::var("CHRONOPIN_OFFLINE").as_deref() != Ok("1")
        && matches!(
            &*app.origin,
            "https://www.chronopin.com" | "https://chronopin.com"
        )
    {
        body = live(v).await;
    }
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Html(body.unwrap_or_default()),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_supported_models_and_products() {
        assert!(mount(&json!({"id":4,"title":"OpenAI announces new headquarters"})).is_empty());
        assert!(
            mount(&json!({"id":5,"title":"Cursor 3.0 launches"})).contains("data-service-status")
        );
        assert!(vendor("Qwen 4", true).is_none());
        assert_eq!(
            vendor("Claude Opus 5", true).unwrap().host,
            "status.claude.com"
        );
        assert!(vendor("https://example.invalid", true).is_none());
    }

    #[test]
    fn overlapping_outages_and_degraded_minutes() {
        let now = DateTime::parse_from_rfc3339("2026-11-08T12:00:00Z")
            .unwrap()
            .to_utc();
        let summary = json!({"status":{"indicator":"major","description":"Partial outage"},"incidents":[{"name":"API down"}]});
        let recent = json!({"incidents":[
            {"name":"API down","impact":"major","created_at":"2026-11-08T10:00:00Z","resolved_at":null},
            {"name":"Other","impact":"critical","created_at":"2026-11-08T11:00:00Z","resolved_at":null},
            {"name":"Slow","impact":"minor","created_at":"2026-11-01T00:00:00Z","resolved_at":"2026-11-01T01:00:00Z"}
        ]});
        let report = parse(&summary, &recent, now).unwrap();
        assert_eq!(report["status"], "down");
        assert_eq!(report["downMinutes"], 120);
        assert_eq!(report["degradedMinutes"], 60);
        assert_eq!(items(&report, "days").len(), 30);
        assert_eq!(report["days"][29]["s"], "down");
        assert!(parse(&summary, &json!({"incidents":[]}), now).is_none());
        assert!(parse(&Value::Null, &recent, now).is_none());
    }

    #[test]
    fn stale_or_malformed_status_is_hidden() {
        let now = Utc::now();
        let v = vendor("GPT-5", true).unwrap();
        let mut report = parse(
            &json!({"status":{"indicator":"minor","description":"<script>"},"incidents":[]}),
            &json!({"incidents":[]}),
            now,
        )
        .unwrap();
        let html = render(v, &report).unwrap();
        assert!(html.contains("&lt;script&gt;") && html.contains("https://status.openai.com"));
        report["checkedAt"] = json!(now - chrono::Duration::minutes(11));
        assert!(render(v, &report).is_none());
        report["checkedAt"] = json!(now);
        report["days"][2]["s"] = json!("unknown");
        assert!(render(v, &report).is_none());
    }
}
