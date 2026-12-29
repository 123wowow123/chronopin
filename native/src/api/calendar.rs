use super::*;
use chrono::{Datelike, Duration};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/main/day", get(day_count))
        .route(
            "/api/on-this-day",
            get(|| async { Ok::<_, StatusCode>(cached(data("onThisDay")?.clone())) }),
        )
        .route("/api/on-this-day/{day}", get(history))
        .route("/api/cultural-days", get(cultural))
        .route("/api/specialty-days", get(specialty))
        .route("/api/specialty-days/{monthDay}", get(names))
}

fn cached(v: Value) -> Response {
    ([(header::CACHE_CONTROL, "public, max-age=3600")], Json(v)).into_response()
}

// Only constant stems and explicitly supported locales are used for paths.
const LANGS: [&str; 15] = [
    "ar", "de", "es", "fr", "hi", "id", "it", "ja", "ko", "ms", "pt", "ru", "th", "vi", "zh",
];
fn locale(p: &Params) -> &str {
    p.get("lang")
        .map(String::as_str)
        .filter(|s| LANGS.contains(s))
        .unwrap_or("en")
}
pub(crate) fn data(stem: &str) -> Result<&'static Value> {
    static FILES: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
        let root = std::env::var("CHRONOPIN_ROOT").unwrap_or_else(|_| ".".into());
        let base = [
            "onThisDay",
            "specialtyDays",
            "specialtyTraditions",
            "specialtyTraditions.labels",
        ];
        base.into_iter()
            .map(String::from)
            .chain(
                LANGS
                    .into_iter()
                    .flat_map(|l| [format!("specialtyDays.{l}"), format!("culturalDays.{l}")]),
            )
            .filter_map(|name| {
                let v = serde_json::from_slice(
                    &std::fs::read(format!("{root}/src/server/data/{name}.json")).ok()?,
                )
                .ok()?;
                Some((name, v))
            })
            .collect()
    });
    FILES.get(stem).ok_or(UNAVAILABLE)
}
fn month_day(s: &str) -> Result<NaiveDate> {
    let date = NaiveDate::parse_from_str(&format!("2024-{s}"), "%Y-%m-%d").map_err(|_| BAD)?;
    if s.len() != 5 {
        return Err(BAD);
    }
    Ok(date)
}
async fn names(Path(day): Path<String>) -> Result<Response> {
    month_day(&day)?;
    Ok(cached(
        json!({"monthDay":day,"names":data("specialtyDays")?.get(&day).cloned().unwrap_or(json!([]))}),
    ))
}
fn named(name: &str, label: &Value) -> Value {
    json!({"name":name,"label":label.as_str().filter(|s|!s.is_empty()).unwrap_or(name)})
}
fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
async fn specialty(Query(p): Query<Params>) -> Result<Response> {
    let lang = locale(&p);
    let labels = if lang == "en" {
        &Value::Null
    } else {
        data(&format!("specialtyDays.{lang}"))?
    };
    let traditions = data("specialtyTraditions")?;
    let words = data("specialtyTraditions.labels")?;
    let mut all = json!({});
    for (key, list) in data("specialtyDays")?.as_object().ok_or(UNAVAILABLE)? {
        let mut events: Vec<Value> = strings(list)
            .map(|n| {
                let mut event = named(n, &labels[n]);
                if traditions[n].is_array() {
                    event["traditions"] = strings(&traditions[n])
                        .map(|t| named(t, &words[t][lang]))
                        .collect();
                }
                event
            })
            .collect();
        events.sort_by_key(|e| e["traditions"].is_null());
        all[key] = events.into();
    }
    Ok(cached(all))
}

// Finite date catalog exported from Chronopin's holiday definitions and
// date-holidays for all supported years. Entries preserve observance order,
// including multi-day holidays crossing into the following year.
pub(crate) static HOLIDAYS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("holidays.json")).expect("holiday catalog"));
async fn cultural(Query(p): Query<Params>) -> Result<Response> {
    let lang = locale(&p);
    let labels = if lang == "en" {
        &Value::Null
    } else {
        data(&format!("culturalDays.{lang}"))?
    };
    let year = p.get("year").ok_or(BAD)?;
    let days = HOLIDAYS["days"][year].as_object().ok_or(BAD)?;
    let mut result = json!({});
    for (key, list) in days {
        let mut events = Vec::new();
        for item in list.as_array().ok_or(UNAVAILABLE)? {
            let id = item[0].as_str().ok_or(UNAVAILABLE)?;
            let def = &HOLIDAYS["defs"][id];
            let name = def["name"].as_str().ok_or(UNAVAILABLE)?;
            let mut row = named(name, &labels[name]);
            row["id"] = id.into();
            row["day"] = item[1].clone();
            row["traditions"] = strings(&def["traditions"])
                .map(|t| named(t, &labels[t]))
                .collect();
            events.push(row);
        }
        result[format!("{year}-{key}")] = events.into();
    }
    Ok(cached(result))
}
async fn day_count(State(app): State<App>, Query(p): Query<Params>) -> Result<Json<Value>> {
    let raw = p.get("day").ok_or(BAD)?;
    let s = raw.trim_start_matches('-');
    if !(10..=12).contains(&s.len()) || !s.is_ascii() {
        return Err(BAD);
    }
    let date = NaiveDate::parse_from_str(
        &if s.len() > 10 && raw == s {
            format!("+{s}")
        } else {
            raw.clone()
        },
        "%Y-%m-%d",
    )
    .map_err(|_| BAD)?;
    let zone = p
        .get("tz")
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("UTC")
        .parse::<chrono_tz::Tz>()
        .map_err(|_| BAD)?;
    let midnight = date.and_hms_opt(0, 0, 0).ok_or(BAD)?.and_utc();
    let start = midnight
        .checked_sub_signed(Duration::hours(14))
        .ok_or(BAD)?;
    let end = midnight
        .checked_add_signed(Duration::hours(38))
        .ok_or(BAD)?;
    let since = crate::timeline::cutoff(&p, Utc::now())?;
    let near = crate::timeline::near(&p)?;
    let point = near
        .as_ref()
        .map(|n| format!("SRID=4326;POINT({} {})", n.lon, n.lat));
    let radius = near.map(|n| n.km * 1000.);
    let min = counts::confidence(&app).await?;
    let db = app.pool.get().await.map_err(|_| UNAVAILABLE)?;
    let starts = db
        .query(
            include_str!("day.sql"),
            &[&start, &end, &since, &min, &point, &radius, &zone.name()],
        )
        .await
        .map_err(db_error)?;
    let mut count = 0;
    for row in starts {
        let t: DateTime<Utc> = row.try_get(0).map_err(db_error)?;
        let all_day: Option<bool> = row.try_get(1).map_err(db_error)?;
        let shown = if all_day == Some(true) {
            t.date_naive()
        } else {
            t.with_timezone(&zone).date_naive()
        };
        if date == shown {
            count += 1;
            if count == 500 {
                break;
            }
        }
    }
    Ok(Json(json!({"count":count})))
}
async fn history(State(app): State<App>, Path(mut day): Path<String>) -> Result<Response> {
    let now = Utc::now();
    if day == "today" {
        day = now.format("%m-%d").to_string()
    }
    let label = month_day(&day)
        .map_err(|_| MISSING)?
        .format("%B %-d")
        .to_string();
    let site = std::env::var("NEXT_PUBLIC_SITE_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://www.chronopin.com".into());
    let site = site.trim_end_matches('/');
    let url = format!("{site}/on-this-day/{day}");
    let min = counts::confidence(&app).await?;
    let db = app.pool.get().await.map_err(|_| UNAVAILABLE)?;
    let items=db.query(r#"SELECT p."id",p."title",p."utcStartDateTime" FROM "Pin" p
 WHERE to_char(p."utcStartDateTime" AT TIME ZONE 'UTC','MM-DD')=$2
 AND p."utcStartDateTime"<$3::timestamptz AND p."utcDeletedDateTime" IS NULL
 AND ($1::integer IS NULL OR COALESCE((SELECT c."score" FROM "PinConfidence" c WHERE c."pinId"=p."id"),$1)>=$1
 OR EXISTS(SELECT 1 FROM "PinTagView" t WHERE t."pinId"=p."id" AND
 (t."name"='Predicted'::citext OR (p."dateConfidence"='estimated' AND t."name"='Prediction Market'::citext))))
 ORDER BY p."utcStartDateTime" DESC,p."id""#,&[&min,&day,&now]).await.map_err(db_error)?;
    let total = items.len();
    let mut groups: BTreeMap<i32, Vec<Value>> = BTreeMap::new();
    for row in items {
        let id: i32 = row.try_get(0).map_err(db_error)?;
        let title: &str = row.try_get(1).map_err(db_error)?;
        let start: DateTime<Utc> = row.try_get(2).map_err(db_error)?;
        groups.entry(start.year()).or_default().push(json!({"id":id,"title":title,"url":format!("{site}{}",crate::pages::pin_path(id,title))}));
    }
    let mut years = Vec::new();
    let mut budget = 60;
    let mut lines = Vec::new();
    for (year, mut pins) in groups.into_iter().rev() {
        let size = pins.len();
        pins.truncate(4);
        if pins.len() > budget {
            continue;
        }
        budget -= pins.len();
        if lines.len() < 3 {
            let yr = if year > 0 {
                year.to_string()
            } else {
                format!("{} BC", 1 - year)
            };
            lines.push(format!(
                "{yr}: {}",
                pins[0]["title"].as_str().unwrap_or_default()
            ));
        }
        years.push(json!({"year":year,"total":size,"pins":pins}));
    }
    let text = if lines.is_empty() {
        format!("On this day, {label}: {url}")
    } else {
        format!("On this day, {label}:\n{}\n{url}", lines.join("\n"))
    };
    Ok(cached(
        json!({"day":day,"label":label,"url":url,"text":text,"total":total,"headline":data("onThisDay")?[&day],"years":years}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_locales() {
        assert!(month_day("02-29").is_ok());
        assert!(month_day("02-30").is_err());
        assert_eq!(
            locale(&Params::from([("lang".into(), "../fr".into())])),
            "en"
        );
    }
    #[test]
    fn calendar_integrity() {
        let catalog = HOLIDAYS["days"].as_object().unwrap();
        assert_eq!(catalog.len(), 115);
        for y in 1986..=2100 {
            for (day, events) in catalog[&y.to_string()].as_object().unwrap() {
                NaiveDate::parse_from_str(&format!("{y}-{day}"), "%Y-%m-%d").unwrap();
                for item in events.as_array().unwrap() {
                    assert!(HOLIDAYS["defs"][item[0].as_str().unwrap()]["name"].is_string());
                    assert!(item[1].as_u64().unwrap() > 0)
                }
            }
        }
    }
}
