// Shared by the HTTP catalog importer and the standalone activities job.
use serde_json::Value;
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
use chrono::{Datelike, NaiveDate, Utc};
use std::{collections::BTreeSet, sync::LazyLock};
use tokio_postgres::Transaction;
pub(super) static CITIES: LazyLock<BTreeMap<String, (String, String)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../bin/jobs/activity_cities.json")).unwrap()
});
pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn category(key: &str) -> Result<(&'static str, Option<&'static str>)> {
    Ok(match key {
        "outdoor" => ("Outdoors", None),
        "family" => ("Family", None),
        "festival" => ("Festivals", Some("Festival")),
        "sports" => ("Sports", Some("Sports")),
        "arts" => ("Arts & culture", Some("Art")),
        "food" => ("Food & drink", Some("Food")),
        "wellness" => ("Wellness", None),
        "holiday" => ("Holidays", None),
        _ => return Err(format!("Unknown activity category {key}").into()),
    })
}
pub(super) fn window(v: &Value, today: NaiveDate) -> Result<(NaiveDate, NaiveDate)> {
    let month = |k: &str| {
        v[k].as_u64()
            .filter(|m| (1..=12).contains(m))
            .map(|m| m as u32)
            .ok_or("Invalid month")
    };
    let (a, b, m) = (month("startMonth")?, month("endMonth")?, today.month());
    if !v["startDate"].is_null() || !v["endDate"].is_null() {
        let exact = |k: &str| NaiveDate::parse_from_str(field(v, k), "%Y-%m-%d");
        let (first, last) = (exact("startDate")?, exact("endDate")?);
        if last < first {
            return Err("Invalid activity date range".into());
        }
        if last >= today {
            return Ok((first, last));
        }
    }
    let active = if a <= b {
        (a..=b).contains(&m)
    } else {
        m >= a || m <= b
    };
    let year = today.year()
        + if active {
            -i32::from(m < a)
        } else {
            i32::from(m >= a)
        };
    let end = year + i32::from(a > b);
    Ok((
        NaiveDate::from_ymd_opt(year, a, 1).ok_or("Invalid start")?,
        NaiveDate::from_ymd_opt(end + i32::from(b == 12), b % 12 + 1, 1)
            .and_then(|d| d.pred_opt())
            .ok_or("Invalid end")?,
    ))
}
pub(super) fn validate(v: &Value) -> Result<()> {
    let slug = field(v, "slug");
    if !CITIES.contains_key(field(v, "citySlug"))
        || slug.split('-').any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    {
        return Err("Invalid activity location or slug".into());
    }
    if ["name", "venue", "description"]
        .iter()
        .any(|k| field(v, k).trim().is_empty())
        || reqwest::Url::parse(field(v, "sourceUrl"))?.scheme() != "https"
    {
        return Err("Missing activity evidence".into());
    }
    for (k, max) in [("latitude", 90.), ("longitude", 180.)] {
        if !v[k].as_f64().is_some_and(|x| x.abs() <= max) {
            return Err("Invalid coordinates".into());
        }
    }
    if !v["seasons"].as_array().is_some_and(|a| {
        !a.is_empty()
            && a.iter()
                .all(|s| matches!(s.as_str(), Some("spring" | "summer" | "fall" | "winter")))
    }) {
        return Err("Invalid seasons".into());
    }
    if !v["tripDays"].is_null() {
        let days = v["tripDays"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or("Missing trip days")?;
        let mut seen = BTreeSet::new();
        for d in days {
            let key = match d.as_i64() {
                Some(1) => "day",
                Some(2) => "overnight",
                _ => return Err("Invalid trip length".into()),
            };
            if !seen.insert(key) || field(&v["tripPlan"], key).trim().is_empty() {
                return Err("Missing or repeated trip plan".into());
            }
        }
    }
    if !matches!(field(v, "dateConfidence"), "confirmed" | "estimated") {
        return Err("Invalid date confidence".into());
    }
    category(field(v, "category"))?;
    window(v, Utc::now().date_naive())?;
    Ok(())
}
pub(super) fn summary(v: &Value, city: &str) -> String {
    let escape = |s: &str| html_escape::encode_double_quoted_attribute(s).replace('\'', "&#39;");
    let cost = field(v, "costNote");
    let extra = if cost.is_empty() {
        String::new()
    } else {
        format!(" {}.", escape(cost))
    };
    format!(
        "<p>{}<cite data-ref=\"{}\"></cite></p><p>{}, {}, {}.{extra}</p>",
        escape(field(v, "description")),
        escape(field(v, "sourceUrl")),
        escape(field(v, "venue")),
        escape(field(v, "neighborhood")),
        escape(city)
    )
}
pub(super) fn identity(v: &Value, times: usize) -> String {
    let raw = field(v, "sourceUrl");
    if times > 1 {
        format!("{}#{}", raw.split('#').next().unwrap(), field(v, "slug"))
    } else {
        raw.to_owned()
    }
}
pub(super) async fn insert(tx: &Transaction<'_>, user: i32, v: &Value, url: &str) -> Result<i32> {
    let (city, zone) = &CITIES[field(v, "citySlug")];
    let (a, b) = window(
        v,
        Utc::now()
            .with_timezone(&zone.parse::<chrono_tz::Tz>()?)
            .date_naive(),
    )?;
    let end = (b > a).then_some(b);
    let title = format!("{} — {city} seasonal activity", field(v, "name"));
    let company:i32=tx.query_one(r#"INSERT INTO "Company" (name) VALUES($1::text) ON CONFLICT (name) DO UPDATE SET name="Company".name RETURNING id"#,&[&field(v,"venue")]).await?.get(0);
    let pin:i32=tx.query_one(r#"INSERT INTO "Pin" (title,description,"sourceUrl","longFormSummary",address,location,"companyId","productName","dateConfidence","dateConfidenceReasoning","utcStartDateTime","utcEndDateTime","allDay","userId")
 VALUES($1,$2,$3,$4,$5,ST_SetSRID(ST_MakePoint($7::float8,$6::float8),4326)::geography,$8,$9,$10,$11,$12::date,$13::date,true,$14) RETURNING id"#,
 &[&title,&field(v,"description"),&url,&summary(v,city),&field(v,"address"),&v["latitude"].as_f64(),&v["longitude"].as_f64(),&company,&field(v,"name"),&field(v,"dateConfidence"),&v["dateReasoning"].as_str(),&a,&end,&user]).await?.get(0);
    let (label, extra) = category(field(v, "category"))?;
    let mut tags = vec![city.as_str(), "Seasonal", "Activities"];
    for s in v["seasons"].as_array().unwrap() {
        tags.push(match s.as_str().unwrap() {
            "spring" => "Spring",
            "summer" => "Summer",
            "fall" => "Fall",
            _ => "Winter",
        })
    }
    tags.extend([label, field(v, "neighborhood"), "Travel"]);
    tags.extend(extra);
    let mut seen = BTreeSet::new();
    tags.retain(|s| !s.is_empty() && seen.insert(s.to_lowercase()));
    let categories = std::iter::once("Travel").chain(extra).collect::<Vec<_>>();
    tx.execute(r#"INSERT INTO "PinTag" ("pinId",name,kind,source) SELECT $1,n,CASE WHEN n=ANY($3::text[]) THEN 'category' ELSE 'topic' END,'user' FROM unnest($2::text[]) n"#,&[&pin,&tags,&categories]).await?;
    tx.execute(r#"INSERT INTO "PinReference" ("pinId",url,title,confidence,reasoning) VALUES($1,$2,$3,85,$4)"#,&[&pin,&field(v,"sourceUrl"),&format!("{} official information",field(v,"name")),&v["dateReasoning"].as_str()]).await?;
    Ok(pin)
}
pub(super) async fn photo(tx: &Transaction<'_>, id: i32, v: &Value) -> Result<u64> {
    Ok(tx.execute(r#"WITH m AS (
 INSERT INTO "Medium" ("type","thumbName","thumbWidth","thumbHeight","originalUrl","originalWidth","originalHeight","authorName","authorUrl")
 SELECT '1',$2,$3,$4,$2,$3,$4,$5,$6 WHERE NOT EXISTS(SELECT 1 FROM "PinMedium" WHERE "pinId"=$1 AND "utcDeletedDateTime" IS NULL) RETURNING id)
 INSERT INTO "PinMedium"("pinId","mediumId") SELECT $1,id FROM m"#,&[&id,&field(v,"image"),&i32::try_from(v["width"].as_i64().ok_or("Missing photo width")?)?,&i32::try_from(v["height"].as_i64().ok_or("Missing photo height")?)?,&field(v,"credit"),&field(v,"sourceUrl")]).await?)
}
