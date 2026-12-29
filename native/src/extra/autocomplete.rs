use super::*;
use crate::api::calendar::{HOLIDAYS, data};
use chrono::Datelike;
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock};
const RESERVED: &[&str] = &[
    "Proposed",
    "In Progress",
    "Completed",
    "Withdrawn",
    "Rumor",
    "Seasonal",
    "Thread",
    "Not seen",
    "Local",
    "Predicted",
    "New",
    "Updated",
    "Confirmed",
    "Scheduled",
    "Estimated",
    "Delayed",
    "Unverified",
    "Cancelled",
    "High confidence",
    "Medium confidence",
    "Low confidence",
    "Power generation",
    "Power usage",
    "Power storage",
    "100+ MW",
    "500+ MW",
    "1+ GW",
    "1+ TWh a year",
    "10+ TWh a year",
    "Cost $1B+",
    "Cost $10B+",
];
const USERS: &str = r#"SELECT u."userName",u."pictureUrl",count(*)::integer AS count FROM "User" u JOIN "Pin" p ON u.id=p."userId" AND p."utcDeletedDateTime" IS NULL WHERE u."utcDeletedDateTime" IS NULL AND u."userName"~*$1 GROUP BY u.id ORDER BY 3 DESC,1 LIMIT $2"#;
const COMPANIES: &str = r#"SELECT c.name::text AS name,c."logoUrl",count(*)::integer AS count FROM "Company" c JOIN "Pin" p ON c.id=p."companyId" AND p."utcDeletedDateTime" IS NULL WHERE c.name::text~*$1 GROUP BY c.id ORDER BY 3 DESC,1 LIMIT $2"#;
const PINS: &str = r#"SELECT id,title,"utcStartDateTime","allDay" FROM "Pin" p WHERE "utcDeletedDateTime" IS NULL AND
 (left(title,64) ILIKE rtrim(left($1::text,64))||'%' OR left(description,64) ILIKE rtrim(left($1,64))||'%' OR EXISTS(SELECT 1 FROM "PinTranslation" tr WHERE tr."pinId"=p.id AND tr.title ILIKE rtrim(left($1,64))||'%'))
 ORDER BY "utcStartDateTime",id LIMIT 10"#;
const TAGS: &str = r#"SELECT min(t.name::text) AS name,min(t.kind) AS kind,count(DISTINCT p.id)::int AS count,bool_or(t.name::text=ANY($2::text[])) AS translated,bool_or(t.name::text~*$1) AS direct
 FROM "PinTagView" t JOIN "Pin" p ON p.id=t."pinId" AND p."utcDeletedDateTime" IS NULL
 WHERE (t.name::text~*$1 OR t.name::text=ANY($2::text[])) AND t.kind<>'reserved' AND t.name NOT IN ('Predicted','New','Updated','Proposed','In Progress','Completed','Withdrawn','Rumor','Seasonal')
 GROUP BY t.name ORDER BY 4 DESC,3 DESC,1 LIMIT 80"#;
static CATEGORIES: LazyLock<BTreeMap<String, Vec<String>>> =
    LazyLock::new(|| serde_json::from_str(include_str!("categories.json")).unwrap());
static ALIASES: LazyLock<V> =
    LazyLock::new(|| serde_json::from_str(include_str!("holiday-aliases.json")).unwrap());
static SPACELESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Han}\p{Hiragana}\p{Katakana}\p{Thai}\p{Hangul}]").unwrap());
fn normalize(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace(['-', '’', '/', '\''], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn rank(haystack: &str, needle: &str, anywhere: bool) -> Option<u8> {
    let candidate = normalize(haystack);
    if candidate.starts_with(needle) {
        Some(0)
    } else if candidate.contains(&format!(" {needle}")) {
        Some(1)
    } else if anywhere && candidate.contains(needle) {
        Some(2)
    } else {
        None
    }
}
fn pattern(text: &str) -> String {
    let mut out = "(^|[^[:alnum:]])".to_owned();
    for c in text.trim().chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\')
        }
        out.push(c)
    }
    out
}
fn fields(query: &str) -> (String, &str) {
    if let Some((key, v)) = query.trim().trim_start_matches('-').split_once(':') {
        let lower = key.to_ascii_lowercase();
        if matches!(lower.as_str(), "tag" | "category" | "user" | "company") {
            return (lower, v.trim_matches(['\'', '"']));
        }
    }
    (String::new(), query)
}
fn person_query(raw: &str) -> (String, V) {
    static FILTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(wealth|education|position|standing|health|misconduct|social|economic):(<=|>=|=|>|<)?([0-5](?:\.\d+)?)(?:-([0-5](?:\.\d+)?))?$").unwrap()
    });
    let mut terms = vec![];
    let mut bounds = vec![];
    for token in raw.split_whitespace() {
        if let Some(m) = FILTER.captures(token) {
            let axis = m[1].to_lowercase();
            bounds.push(json!({"axis":axis,"op":m.get(2).map(|s|s.as_str()).unwrap_or(">="),"minimum":&m[3]}));
            if let Some(end) = m.get(4) {
                bounds.push(json!({"axis":axis,"op":"<=","minimum":end.as_str()}))
            }
        } else if let Some((k, v)) = token.split_once(':') {
            if k.eq_ignore_ascii_case("person") {
                terms.push(v.trim_matches(['\'', '"']))
            }
        } else {
            terms.push(token.trim_matches(['\'', '"']))
        }
    }
    (terms.join(" "), V::Array(bounds))
}
async fn people(app: &App, q: &str) -> Result<Vec<V>> {
    let (name, bounds) = person_query(q);
    if name.is_empty() && bounds == json!([]) {
        return Ok(vec![]);
    }
    rows(
        app,
        include_str!("suggest_people.sql"),
        &[&pattern(&name), &bounds],
    )
    .await
}
async fn pins(app: &App, q: &str, lang: &str) -> Result<Vec<V>> {
    let mut list = rows(app, PINS, &[&q]).await?;
    for item in &mut list {
        timestamp(item, "utcStartDateTime")
    }
    if !list.is_empty() && lang != "en" {
        let ids = list
            .iter()
            .filter_map(|v| v["id"].as_i64().map(|n| n as i32))
            .collect::<Vec<_>>();
        let db = app.pool.get().await.map_err(db_error)?;
        crate::timeline::translate(&db, &mut list, &ids, Some(lang)).await?;
    }
    Ok(list)
}
async fn values(app: &App, sql: &str, text: &str, field: &str, for_field: &str) -> Result<Vec<V>> {
    if (!field.is_empty() && field != for_field) || (for_field == "user" && text.is_empty()) {
        return Ok(vec![]);
    }
    let limit = if field.is_empty() { 4_i64 } else { 8 };
    rows(app, sql, &[&pattern(text), &limit]).await
}
async fn tags(app: &App, text: &str, field: &str) -> Result<Vec<V>> {
    if !matches!(field, "" | "tag" | "category") {
        return Ok(vec![]);
    }
    let needle = text.trim().to_lowercase();
    let mut selected = vec![];
    if needle.encode_utf16().count() >= 2 {
        for &name in RESERVED {
            let word = name.to_lowercase();
            if word.starts_with(&needle) || word.split_whitespace().any(|s| s.starts_with(&needle))
            {
                selected.push(json!({"name":name,"kind":"reserved","count":0}))
            }
        }
    }
    let any = SPACELESS.is_match(&needle);
    let trans = CATEGORIES
        .iter()
        .filter(|(_, labels)| {
            !needle.is_empty() && labels.iter().any(|s| rank(s, &needle, any).is_some())
        })
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    let mut result = rows(app, TAGS, &[&pattern(text), &trans]).await?;
    result.sort_by_key(|v| {
        (
            v["translated"] != true || v["direct"] == true,
            std::cmp::Reverse(v["count"].as_i64()),
        )
    });
    for mut row in result.into_iter().take(6) {
        if let Some(fields) = row.as_object_mut() {
            fields.remove("translated");
            fields.remove("direct");
        }
        selected.push(row)
    }
    Ok(selected)
}
fn strings(v: &V) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(V::as_str)
}
fn date_rank(names: &[&str], s: &str, anywhere: bool) -> Option<u8> {
    names
        .iter()
        .filter_map(|name| rank(name, s, anywhere))
        .min()
}
async fn holidays(app: &App, q: &str, lang: &str, zone: chrono_tz::Tz) -> Result<Vec<V>> {
    let needle = normalize(q);
    if needle.encode_utf16().count() < 2 {
        return Ok(vec![]);
    }
    let any = SPACELESS.is_match(&needle);
    let today = Utc::now().with_timezone(&zone).date_naive();
    let lookup = |stem: &str| data(&format!("{stem}.{lang}")).unwrap_or(&V::Null);
    let mut found = vec![];
    let mut seen = HashSet::new();
    let labels = lookup("culturalDays");
    let mut next = HashMap::new();
    for year in today.year()..=today.year() + 1 {
        for (md, events) in HOLIDAYS["days"][year.to_string()]
            .as_object()
            .into_iter()
            .flatten()
        {
            let Ok(day) = format!("{year}-{md}").parse::<NaiveDate>() else {
                continue;
            };
            if day < today {
                continue;
            }
            for e in events.as_array().into_iter().flatten() {
                if let Some(id) = e[0].as_str() {
                    next.entry(id).or_insert(day);
                }
            }
        }
    }
    for (id, def) in HOLIDAYS["defs"].as_object().into_iter().flatten() {
        let name = def["name"].as_str().unwrap_or_default();
        let label = labels[name].as_str().unwrap_or(name);
        let names = [name, label]
            .into_iter()
            .chain(strings(&ALIASES[id]))
            .collect::<Vec<_>>();
        if let Some(score) = date_rank(&names, &needle, any) {
            seen.insert(name.to_lowercase());
            found.push((
                score,
                0,
                next.get(id.as_str()).copied(),
                name,
                label,
                "holiday",
            ));
        }
    }
    for (name, stored, extra) in [
        (
            "Spring Equinox",
            "Spring Equinoxes",
            "March Equinox|Vernal Equinox",
        ),
        ("Summer Solstice", "Summer Solstice", "June Solstice"),
        (
            "Fall Equinox",
            "Fall Equinoxes",
            "Autumn Equinox|September Equinox",
        ),
        ("Winter Solstice", "Winter Solstice", "December Solstice"),
        ("Aphelion", "Aphelion", ""),
        ("Perihelion", "Perihelion", ""),
    ] {
        let names = std::iter::once(name)
            .chain(extra.split('|'))
            .collect::<Vec<_>>();
        if let Some(score) = date_rank(&names, &needle, any) {
            let t = zone.to_string();
            let when=rows(app,r#"SELECT min(("utcStartDateTime" AT TIME ZONE $1)::date) AS date FROM "DateTime" WHERE title=$2 AND ("utcStartDateTime" AT TIME ZONE $1)::date>=$3"#,&[&t,&stored,&today]).await?.pop().and_then(|v|v["date"].as_str()?.parse().ok());
            found.push((score, 1, when, name, name, "astronomy"));
        }
    }
    let labels = lookup("specialtyDays");
    let mut special: BTreeMap<_, Option<NaiveDate>> = BTreeMap::new();
    for (md, items) in data("specialtyDays")
        .unwrap_or(&V::Null)
        .as_object()
        .into_iter()
        .flatten()
    {
        let day = (today.year()..=today.year() + 1)
            .filter_map(|y| format!("{y}-{md}").parse::<NaiveDate>().ok())
            .find(|d| *d >= today);
        for name in strings(items) {
            let entry = special.entry(name).or_default();
            if entry.is_none() || day.is_some_and(|d| Some(d) < *entry) {
                *entry = day
            }
        }
    }
    for (name, day) in special {
        let label = labels[name].as_str().unwrap_or(name);
        if let Some(score) = date_rank(&[name, label], &needle, any)
            && !seen.contains(&name.to_lowercase())
        {
            found.push((score, 2, day, name, label, "special"));
        }
    }
    found.sort_by_key(|&(rank, order, day, name, _, _)| {
        (rank, order, day.unwrap_or(NaiveDate::MAX), name.len())
    });
    Ok(found.into_iter().take(4).map(|(_,_,next,name,label,kind)|json!({"name":name,"label":label,"kind":kind,"next":next})).collect())
}
pub(super) async fn handler(
    State(app): State<App>,
    h: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let query = p.get("q").map(String::as_str).unwrap_or_default();
    if query.trim().is_empty() {
        return Ok(private(
            json!({"pins":[],"queryCount":0,"tags":[],"users":[],"people":[],"companies":[],"holidays":[]}),
        ));
    }
    if query.len() > 2048 || query.contains('\0') {
        return Err(BAD);
    }
    let (field, wanted) = fields(query);
    let lang = p
        .get("lang")
        .cloned()
        .or_else(|| crate::cookie(&h, "locale"))
        .unwrap_or_else(|| "en".into());
    let zone = crate::cookie(&h, "tz")
        .and_then(|s| s.parse().ok())
        .unwrap_or(chrono_tz::UTC);
    let (pins, tags, companies, users, people, holidays) = tokio::try_join!(
        pins(&app, query, &lang),
        tags(&app, wanted, &field),
        values(&app, COMPANIES, wanted, &field, "company"),
        values(
            &app,
            USERS,
            wanted.trim().trim_start_matches('@'),
            &field,
            "user"
        ),
        people(&app, query),
        holidays(&app, query, &lang, zone)
    )?;
    Ok(private(
        json!({"pins":pins,"queryCount":pins.len(),"tags":tags,"users":users,"companies":companies,"people":people,"holidays":holidays}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directives_and_axis() {
        assert_eq!(fields("COMPANY:\"Acme\""), ("company".into(), "Acme"));
        assert_eq!(pattern("a.b"), "(^|[^[:alnum:]])a\\.b");
        let (name, bounds) = person_query("person:\"Test Name\" wealth:2-4");
        assert_eq!(name, "Test Name");
        assert_eq!(bounds[1]["op"], "<=");
    }
    #[test]
    fn cross_language() {
        assert!(CATEGORIES["Music"].iter().any(|s| s == "音楽"));
        assert_eq!(rank("National Peanut Day", "pean", false), Some(1));
    }
}
