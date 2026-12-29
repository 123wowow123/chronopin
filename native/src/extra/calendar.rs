use super::*;
use chrono::Duration;
use std::sync::LazyLock;
const SELECT: &str = r#"SELECT p.id,p.title,p.description,p."utcStartDateTime",p."utcEndDateTime",p."utcUpdatedDateTime",p."allDay",p."dateConfidence",p.address,ST_Y(p.location::geometry) AS lat,ST_X(p.location::geometry) AS lon
 FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL AND coalesce(p."utcEndDateTime",p."utcStartDateTime") >= $1"#;
const BAR: &str = r#"AND p."utcStartDateTime">=$1 AND ($3::integer IS NULL OR coalesce((SELECT score FROM "PinConfidence" WHERE "pinId"=p.id),$3)>=$3 OR EXISTS(SELECT 1 FROM "PinTagView" t WHERE t."pinId"=p.id AND (t.name='Predicted'::citext OR (p."dateConfidence"='estimated' AND t.name='Prediction Market'::citext))))"#;
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\n")
        .replace(['\r', '\n'], "\\n")
}
fn fold(lines: &[String]) -> String {
    let mut result = String::new();
    for line in lines {
        let mut size = 0;
        for c in line.chars() {
            if size + c.len_utf8() > 75 {
                result.push_str("\r\n ");
                size = 1
            }
            result.push(c);
            size += c.len_utf8();
        }
        result.push_str("\r\n")
    }
    result
}
fn event(lines: &mut Vec<String>, p: &V, now: DateTime<Utc>, base: &str) -> Result<()> {
    let id = p["id"].as_i64().ok_or(MISSING)? as i32;
    let date = |k: &str| p[k].as_str().and_then(|s| pins::instant(s).ok());
    let stamp = |t: DateTime<Utc>| t.format("%Y%m%dT%H%M%SZ").to_string();
    let start = date("utcStartDateTime").ok_or(MISSING)?;
    let end = date("utcEndDateTime").filter(|&d| d > start);
    let title = p["title"].as_str().unwrap_or_default();
    let url = format!("{base}{}", crate::pages::pin_path(id, title));
    let confidence = p["dateConfidence"].as_str().unwrap_or_default();
    let status = match confidence {
        "confirmed" | "scheduled" => "CONFIRMED",
        "cancelled" => "CANCELLED",
        _ => "TENTATIVE",
    };
    lines.extend([
        "BEGIN:VEVENT".into(),
        format!("UID:pin-{id}@chronopin.com"),
        format!(
            "DTSTAMP:{}",
            stamp(date("utcUpdatedDateTime").unwrap_or(now))
        ),
    ]);
    if p["allDay"] == true {
        let finish = end
            .or_else(|| start.checked_add_signed(Duration::days(1)))
            .ok_or(MISSING)?;
        lines.push(format!("DTSTART;VALUE=DATE:{}", start.format("%Y%m%d")));
        lines.push(format!("DTEND;VALUE=DATE:{}", finish.format("%Y%m%d")));
    } else {
        lines.push(format!("DTSTART:{}", stamp(start)));
        if let Some(t) = end {
            lines.push(format!("DTEND:{}", stamp(t)))
        }
    }
    static TAGS: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new("<[^>]+>").unwrap());
    let description = TAGS
        .replace_all(p["description"].as_str().unwrap_or_default(), " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut info = vec![];
    if !description.is_empty() {
        info.push(description.chars().take(500).collect())
    }
    if !confidence.is_empty() {
        info.push(format!("Date: {confidence}."))
    }
    info.push(url.clone());
    lines.extend([
        format!("SUMMARY:{}", escape(title)),
        format!("DESCRIPTION:{}", escape(&info.join("\n\n"))),
        format!("URL:{url}"),
        format!("STATUS:{status}"),
    ]);
    if let Some(address) = p["address"].as_str().filter(|s| !s.is_empty()) {
        lines.push(format!("LOCATION:{}", escape(address)))
    }
    if let (Some(a), Some(b)) = (p["lat"].as_f64(), p["lon"].as_f64()) {
        lines.push(format!("GEO:{a};{b}"))
    }
    lines.push("END:VEVENT".into());
    Ok(())
}
pub(super) async fn handler(
    State(app): State<App>,
    Path((kind, slug)): Path<(String, String)>,
) -> Result<Response> {
    let key = slug
        .strip_suffix(".ics")
        .filter(|s| !s.is_empty() && s.len() <= 300)
        .ok_or(MISSING)?;
    let now = Utc::now();
    let from = now - Duration::days(30);
    let order = r#"ORDER BY p."utcStartDateTime",p.id LIMIT 500"#;
    let component = |s: &str| {
        url::form_urlencoded::byte_serialize(s.as_bytes())
            .collect::<String>()
            .replace('+', "%20")
    };
    let (name, path, pins) = match kind.as_str() {
        "tag" | "company" => {
            let slug = crate::pages::topic_slug(key);
            let name = crate::pages::topic_name(&app, &kind, &slug).await?;
            let filter = if kind == "tag" {
                r#"EXISTS (SELECT 1 FROM "PinTagView" t WHERE t."pinId"=p.id AND t.name=$2::text::citext)"#
            } else {
                r#"p."companyId" IN (SELECT id FROM "Company" WHERE name=$2::text)"#
            };
            let sql = format!("{SELECT} AND {filter} {BAR} {order}");
            let min = crate::api::counts::confidence(&app).await?;
            let data = rows(&app, &sql, &[&from, &name, &min]).await?;
            (name, format!("/{kind}/{}", component(&slug)), data)
        }
        "person" => {
            let row = rows(
                &app,
                r#"SELECT id,name FROM "Person" WHERE slug=$1"#,
                &[&key],
            )
            .await?
            .pop()
            .ok_or(MISSING)?;
            let sql = format!(
                r#"{SELECT} AND p.id IN (SELECT pp."pinId" FROM "PinPerson" pp JOIN "Pin" x ON x.id=pp."pinId" WHERE pp."personId"=$2 AND x."utcDeletedDateTime" IS NULL ORDER BY x."utcStartDateTime" DESC,x.id DESC LIMIT 1000) {order}"#
            );
            let id = row["id"].as_i64().ok_or(MISSING)? as i32;
            (
                row["name"].as_str().unwrap_or(key).to_owned(),
                format!("/person/{}", component(key)),
                rows(&app, &sql, &[&from, &id]).await?,
            )
        }
        "thread" => {
            let id = key.parse::<i32>().ok().filter(|&i| i > 0).ok_or(MISSING)?;
            let ids = pins::thread_order(&app, id)
                .await?
                .into_iter()
                .map(|n| n.0)
                .collect::<Vec<_>>();
            let top = ids.first().ok_or(MISSING)?;
            let name = rows(
                &app,
                r#"SELECT title FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,
                &[top],
            )
            .await?
            .pop()
            .ok_or(MISSING)?["title"]
                .as_str()
                .ok_or(MISSING)?
                .to_string();
            (
                name,
                format!("/pin/{id}"),
                rows(
                    &app,
                    &format!("{SELECT} AND p.id=ANY($2::int[]) {order}"),
                    &[&from, &ids],
                )
                .await?,
            )
        }
        _ => return Err(MISSING),
    };
    let base = app.origin.trim_end_matches('/');
    let mut lines = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//Chronopin//Calendar feed//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        format!("X-WR-CALNAME:{} · Chronopin", escape(&name)),
        format!(
            "X-WR-CALDESC:Upcoming dates for {} from Chronopin: {base}{path}",
            escape(&name)
        ),
        "REFRESH-INTERVAL;VALUE=DURATION:PT12H".into(),
        "X-PUBLISHED-TTL:PT12H".into(),
    ];
    for p in pins {
        event(&mut lines, &p, now, base)?
    }
    lines.push("END:VCALENDAR".into());
    let safe = key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect::<String>();
    let file = if safe.is_empty() { "calendar" } else { &safe };
    let disposition = format!("inline; filename=\"{kind}-{file}.ics\"");
    Ok((
        [
            ("content-disposition", disposition.as_str()),
            ("cache-control", "public, max-age=3600"),
            ("content-type", "text/calendar; charset=utf-8"),
        ],
        fold(&lines),
    )
        .into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_folding_and_exclusive_day() {
        let mut lines = vec![];
        event(&mut lines,&json!({"id":3,"title":"カ".repeat(80),"allDay":true,"utcStartDateTime":"2024-02-29T00:00:00Z","dateConfidence":"cancelled","address":"Area; A, B\r\nSTATUS:BAD"}),Utc::now(),"https://example.invalid").unwrap();
        let body = fold(&lines);
        assert!(body.lines().all(|s| s.len() <= 75));
        assert!(body.contains("DTEND;VALUE=DATE:20240301"));
        assert!(body.contains("STATUS:CANCELLED"));
        assert!(!body.contains("\r\nSTATUS:BAD"));
    }
}
