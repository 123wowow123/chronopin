use super::*;
use crate::db_error;

const PAGE: usize = 60;
const ROLES: &[(&str, &str)] = &[
    ("president", "Presidents"),
    ("vice-president", "Vice presidents"),
    ("cabinet", "Executive branch"),
    ("senator", "Senators"),
    ("representative", "Representatives"),
    ("governor", "Governors"),
    ("politician", "Other political figures"),
    ("business", "Business"),
    ("entertainment", "Entertainment"),
    ("sports", "Sports"),
    ("arts", "Arts and letters"),
    ("science", "Science and technology"),
    ("media", "Media and public life"),
    ("netizen", "Netizens"),
    ("other", "Other notable people"),
    ("former", "Former officeholders"),
];

// Project only public card fields and numeric scores. Personal trade alerts are
// fetched separately by the signed-in viewer, never included in this response.
const PEOPLE: &str = r#"SELECT row_to_json(person) FROM (
    SELECT p.id,p.name,p.slug,p.role,p.office,p.jurisdiction,p.party,p."photoUrl",
      p."leftOfficeDate"::text AS departed,p."deathDate"::text AS died,
      coalesce(t.n,0) trades,coalesce(l.n,0) pins,coalesce(r.radar,'[]'::json) radar,
      row_number() OVER (PARTITION BY p.role ORDER BY p."leftOfficeDate" DESC NULLS FIRST,p.name,p.id) recent
    FROM "Person" p
    LEFT JOIN (SELECT "personId",count(*) n FROM "PersonTrade" GROUP BY 1) t ON t."personId"=p.id
    LEFT JOIN (SELECT pp."personId",count(*) n FROM "PinPerson" pp
      JOIN "Pin" b ON b.id=pp."pinId" AND b."utcDeletedDateTime" IS NULL GROUP BY 1) l ON l."personId"=p.id
    LEFT JOIN (SELECT "personId",json_agg(json_build_array(
      axes->'education'->'score',axes->'wealth'->'score',axes->'position'->'score',
      axes->'standing'->'score',axes->'health'->'score',axes->'misconduct'->'score',
      axes->'social'->'score',axes->'economic'->'score') ORDER BY "startYear" NULLS FIRST,id) radar
      FROM "PersonPhase" GROUP BY 1) r ON r."personId"=p.id
) person"#;

fn group(p: &Value) -> (&'static str, Option<bool>) {
    let role = field(p, "role");
    let Some(i) = ROLES.iter().position(|r| r.0 == role) else {
        return ("other", None);
    };
    if i >= 7 {
        return (ROLES[i].0, None);
    }
    let current = p["departed"].is_null() && p["died"].is_null();
    // Retain the most recent eleven presidents and vice presidents in their own tabs.
    if current || (i < 2 && p["recent"].as_i64().is_some_and(|n| n <= 11)) {
        (ROLES[i].0, Some(current))
    } else {
        ("former", Some(false))
    }
}

fn scores(p: &Value) -> Vec<[Option<f64>; 8]> {
    let mut phases = Vec::new();
    let mut latest = [None; 8];
    let mut detailed = false;
    for phase in items(p, "radar") {
        let row = std::array::from_fn(|i| phase[i].as_f64().map(|v| v.clamp(0., 5.)));
        let n = row.iter().flatten().count();
        if n == 0 {
            continue;
        }
        detailed |= n >= 5;
        for (i, v) in row.iter().enumerate() {
            if v.is_some() {
                latest[i] = *v
            }
        }
        phases.push(row);
    }
    // Sparse phases form one overview using the most recent evidence per axis.
    if phases.len() > 1 && !detailed {
        vec![latest]
    } else {
        phases
    }
}

pub(super) fn portrait(p: &Value) -> Option<String> {
    let raw = field(p, "photoUrl");
    if !raw.starts_with("https://") || !safe_url(raw) {
        return None;
    }
    if raw.contains("Special:FilePath/") {
        let mut url = Url::parse(raw).ok()?;
        let pairs: Vec<_> = url
            .query_pairs()
            .filter(|(key, _)| key != "width")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        url.query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair("width", "250");
        return Some(url.into());
    }
    Some(raw.to_owned())
}

fn index(rows: &[Value]) -> Vec<Value> {
    let mut counts = HashMap::new();
    for p in rows {
        *counts.entry(group(p).0).or_insert(0usize) += 1
    }
    let mut people = Vec::with_capacity(rows.len());
    for p in rows {
        let (mut tab, active) = group(p);
        let role = field(p, "role");
        let label = ROLES
            .iter()
            .find(|(key, _)| *key == role)
            .map(|v| v.1)
            .unwrap_or("Other notable people");
        if !matches!(tab, "president" | "netizen" | "former") && counts[tab] < 10 {
            tab = if active.is_some() { "cabinet" } else { "other" };
        }
        let office = tab == "former" || matches!(role, "president" | "vice-president");
        let line = [
            if tab != role && tab != "former" {
                label
            } else {
                ""
            },
            if office { field(p, "office") } else { "" },
            field(p, "party"),
            if office { "" } else { field(p, "jurisdiction") },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let radar = scores(p);
        let axes = (0..8)
            .filter(|&i| radar.iter().any(|scores| scores[i].is_some()))
            .count();
        let name = field(p, "name");
        let initials = name
            .split('(')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|s| s.chars().next())
            .filter(|c| c.is_alphabetic())
            .collect::<Vec<_>>();
        let initials = initials
            .iter()
            .take(1)
            .chain(initials.iter().skip(1).rev().take(1))
            .collect::<String>()
            .to_uppercase();
        people.push(json!({"id":id(p),"name":name,"slug":component(field(p,"slug")),"line":line,"photo":portrait(p),
            "initials":initials,"tab":tab,"active":active,"living":p["died"].is_null(),"party":p["party"],
            "role":label,"trades":p["trades"],"pins":p["pins"],"axes":axes,"radar":radar,
            "exit":p["departed"].as_str().or(p["died"].as_str())}));
    }
    people.sort_by_cached_key(|p| {
        (
            std::cmp::Reverse(["trades", "axes", "pins"].map(|key| p[key].as_i64().unwrap_or(0))),
            field(p, "name").to_lowercase(),
        )
    });
    people
}

fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

fn render(people: &[Value], query: &str, start: usize) -> String {
    let mut out = format!(
        r#"<div class="people-page"><div class="people-main"><div class="people-head">
<div class="people-title"><h1>People</h1><button type="button" class="people-watch" aria-pressed="false" title="Get a notification for every new stock trade anyone here discloses"><svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><path d="M2 12Q12 -3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3"/></svg><span>Notify me of all trades</span><span class="people-stop">Stop watching</span></button></div>
<form class="people-controls" role="search"><input name="q" type="search" value="{}" autocomplete="off" placeholder="Filter by name" aria-label="Filter by name">
<div><label>Sort<span><select><option value="complete">Most complete profile</option><option value="recent">Most recent</option><option value="name">Name</option><option value="education">Education</option><option value="wealth">Wealth</option><option value="position">Position</option><option value="standing">Public standing</option><option value="health">Health</option><option value="misconduct">Misconduct</option><option value="social">Social good</option><option value="economic">Economic good</option></select><svg aria-hidden="true" viewBox="0 0 12 12"><path d="M2.5 4.5 6 8l3.5-3.5"/></svg></span></label><button type="button" title="Sort descending" aria-label="Sort descending"><svg aria-hidden="true" viewBox="0 0 12 12"><path d="M6 10V2M2.5 5.5 6 2l3.5 3.5"/></svg></button></div></form></div>
<p class="people-intro">Presidents, senators, governors and other political figures, and other famous people, on Chronopin, with their earnings, record and sources.</p><div class="people-alert" role="status"></div>
<div class="people-tabs" role="tablist" aria-label="People" hidden>"#,
        esc(query)
    );
    for &(key, label) in std::iter::once(&("all", "All")).chain(ROLES) {
        let count = people
            .iter()
            .filter(|p| key == "all" || p["tab"] == key)
            .count();
        if count != 0 || key == "all" {
            let _ = write!(
                out,
                r#"<button type="button" role="tab" id="tab-{key}" data-key="{key}" aria-selected="{}" aria-controls="people-panel">{label}<span>{count}</span></button>"#,
                key == "all"
            );
        }
    }
    out.push_str(
        r#"</div><div class="people-facets" role="group" aria-label="Filter" hidden></div>
<div id="people-panel" tabindex="0"><p role="status" hidden></p><ul>"#,
    );
    let needle = fold(query);
    let matches: Vec<_> = people
        .iter()
        .filter(|p| {
            needle.is_empty()
                || fold(field(p, "name")).contains(&needle)
                || fold(field(p, "line")).contains(&needle)
        })
        .collect();
    for p in matches.iter().skip(start).take(PAGE) {
        let _ = write!(
            out,
            r#"<li data-person="{}"><a href="/person/{}"><span class="people-photo" aria-hidden="true">{}"#,
            id(p),
            field(p, "slug"),
            esc(field(p, "initials"))
        );
        if let Some(src) = p["photo"].as_str() {
            let _ = write!(
                out,
                r#"<img src="{}" alt="" width="250" height="312" loading="lazy" decoding="async" referrerpolicy="no-referrer">"#,
                esc(src)
            );
        }
        let _ = write!(
            out,
            r#"</span><span class="people-caption"><strong>{}</strong><small>{}</small></span></a></li>"#,
            esc(field(p, "name")),
            esc(field(p, "line"))
        );
    }
    out.push_str(
        r#"</ul><button type="button" class="people-more" hidden>More</button><noscript>"#,
    );
    if matches.is_empty() {
        out.push_str("<p>No one matches that name.</p>")
    }
    for (pos, label) in [
        (start.saturating_sub(PAGE), "Previous"),
        (start.saturating_add(PAGE), "Next"),
    ] {
        if pos != start && pos < matches.len() {
            let _ = write!(
                out,
                r#"<a href="?q={}&amp;offset={pos}">{label}</a> "#,
                component(query)
            );
        }
    }
    let data = serde_json::to_string(people)
        .unwrap_or_default()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let _ = write!(
        out,
        r#"</noscript></div></div><aside aria-label="Following" hidden></aside><script type="application/json" id="people-index">{data}</script></div>"#
    );
    out
}

pub(super) async fn page(
    State(app): State<App>,
    Query(params): Query<Params>,
) -> Result<Html<String>> {
    let rows = app
        .db()
        .await?
        .query(PEOPLE, &[])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|row| row.get(0))
        .collect::<Vec<Value>>();
    let people = index(&rows);
    let query = params.get("q").map(|s| s.trim()).unwrap_or_default();
    let start = params
        .get("offset")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Ok(doc("People", "", &render(&people, query, start)))
}

#[test]
fn directory_cards_use_public_scores_and_escape_embedded_text() {
    let list = index(&[
        json!({"id":5,"role":"president","recent":12,"departed":"1984","name":"Old","party":"Democrat","office":"President","slug":"old"}),
        json!({"id":6,"role":"senator","name":"Café </script>","slug":"cafe","trades":4,"photoUrl":"javascript:x","private":"secret","radar":[[1,null,null],[2,4,null]]}),
    ]);
    assert_eq!(list[0]["tab"], "cabinet");
    assert_eq!(list[0]["axes"], 2);
    assert_eq!(list[0]["radar"][0][0], 2.);
    assert_eq!(list[1]["line"], "President · Democrat");
    assert_eq!(list[1]["tab"], "former");
    let html = render(&list, "cafe", 0);
    assert_eq!(html.matches("</script>").count(), 1);
    assert!(html.contains("/person/cafe") && !html.contains("/person/old"));
    assert!(!html.contains("secret") && !html.contains("javascript:"));
}
