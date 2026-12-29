use super::*;
use crate::db_error;
use std::sync::LazyLock;

pub(super) type Places = BTreeMap<String, (String, String, String)>;
pub(super) type Cities = BTreeMap<String, (String, f64, f64)>;
type Outing = (String, f64, f64, String, Vec<String>, Vec<i32>);
pub(super) static CITIES: LazyLock<Cities> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/activities.json")).expect("activity cities")
});
pub(super) static PLACES: LazyLock<Places> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/restaurants.json")).expect("restaurant regions")
});
static OUTINGS: LazyLock<Vec<Outing>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("data/outings.json")).expect("activity catalog")
});

pub(super) fn routes() -> Router<App> {
    let mut r = Router::new()
        .route("/activities", get(directory))
        .route("/activities/{city}", get(activities))
        .route("/restaurants", get(directory))
        .route("/restaurants/{region}", get(restaurants))
        .route("/company/{slug}/{product}", get(product));
    for (country, city) in [
        ("china", "kunming"),
        ("hainan", "sanya"),
        ("japan", "fukuoka"),
        ("taiwan", "kaohsiung"),
        ("south-korea", "seoul"),
    ] {
        r = r.route(
            &format!("/restaurants/{country}"),
            get(move || async move { Redirect::temporary(&format!("/restaurants/{city}")) }),
        );
    }
    r
}
async fn directory(OriginalUri(uri): OriginalUri, Query(p): Query<Params>) -> Html<String> {
    let activities = uri.path() == "/activities";
    let title = if activities {
        "Seasonal activities"
    } else {
        "Restaurant guides"
    };
    let mut out = format!(r#"<section class="workspace"><h1>{title}</h1>"#);
    if activities {
        out.push_str(r#"<div class="guide-links">"#);
        for (slug, (name, _, _)) in CITIES.iter() {
            let _ = write!(
                out,
                r#"<a href="/activities/{}">{}</a>"#,
                component(slug),
                esc(name)
            );
        }
    } else {
        let q = p
            .get("q")
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let _ = write!(
            out,
            r#"<form class="filters"><label>City, region or country<input type="search" name="q" value="{}"></label><button>Find a guide</button></form><div class="guide-links">"#,
            esc(&q)
        );
        let mut hits = 0;
        for (slug, (name, state, country)) in PLACES.iter() {
            if !format!("{slug} {name} {state} {country}")
                .to_lowercase()
                .contains(&q)
            {
                continue;
            }
            let _ = write!(
                out,
                r#"<a href="/restaurants/{}">{}<small>{} · {}</small></a>"#,
                component(slug),
                esc(name),
                esc(state),
                esc(country)
            );
            hits += 1;
        }
        if hits == 0 {
            out.push_str("<p>No matching regions.</p>");
        }
    }
    out.push_str("</div></section>");
    doc(title, "", &out)
}

fn km(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let arc = ((c - a).to_radians() / 2.).sin().powi(2)
        + a.to_radians().cos() * c.to_radians().cos() * ((d - b).to_radians() / 2.).sin().powi(2);
    12742. * arc.clamp(0., 1.).sqrt().asin()
}

async fn grid(
    app: &App,
    headers: &HeaderMap,
    p: &Params,
    path: &str,
    ids: &[i32],
) -> Result<String> {
    let offset = p
        .get("offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(1000000);
    let viewer = crate::auth::viewer(app, headers).await?;
    let mut out = format!("<p>{} pins</p>", ids.len());
    let visible = ids
        .get(offset..ids.len().min(offset + 24))
        .unwrap_or_default();
    let pins = search::cards(app, visible, viewer, p.get("lang").map(String::as_str)).await?;
    out.push_str(r#"<div class="results-grid">"#);
    for pin in pins {
        out.push_str(&card(&pin, zone(headers), false));
    }
    out.push_str("</div>");
    out.push_str(&dashboard::pager(
        p,
        path,
        offset as i64,
        24,
        ids.len() as i64,
    ));
    Ok(out)
}
fn choice(name: &str, label: &str, items: &str, current: &str) -> String {
    let mut out = format!(r#"<label>{label}<select name="{name}">"#);
    for v in items.split_whitespace() {
        let sel = if v == current { " selected" } else { "" };
        let _ = write!(out, r#"<option{sel}>{v}</option>"#);
    }
    out.push_str("</select></label>");
    out
}
async fn activities(
    State(app): State<App>,
    headers: HeaderMap,
    Path(city): Path<String>,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let (name, lat, lon) = CITIES.get(&city).ok_or(MISSING)?;
    let param = |key: &str| p.get(key).map(String::as_str).unwrap_or("all");
    let radius = param("radius")
        .parse::<i32>()
        .ok()
        .filter(|v| matches!(v, 50 | 100 | 150 | 250 | 400))
        .unwrap_or(250);
    let season = param("season");
    let category = param("category");
    let trip = param("days").parse::<i32>().ok();
    let urls = OUTINGS
        .iter()
        .filter(|(_, a, b, kind, seasons, trips)| {
            km(*lat, *lon, *a, *b) <= f64::from(radius)
                && (category == "all" || kind == category)
                && (season == "all" || seasons.iter().any(|s| s == season))
                && trip.is_none_or(|n| trips.contains(&n))
        })
        .map(|v| v.0.as_str())
        .collect::<Vec<_>>();
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"SELECT p.id FROM "Pin" p LEFT JOIN "PinConfidence" c ON c."pinId"=p.id
        WHERE p."sourceUrl"=ANY($1::text[]) AND p."utcDeletedDateTime" IS NULL
        AND coalesce(c.score,100)>=coalesce((SELECT CASE WHEN value->>'enabled'='false' THEN 0 ELSE (value->>'threshold')::int END FROM "AppSetting" WHERE key='timelineConfidence'),70)
        ORDER BY p."utcStartDateTime" DESC,p.id DESC"#,&[&urls]).await.map_err(db_error)?;
    drop(db);
    let ids = rows.into_iter().map(|r| r.get(0)).collect::<Vec<i32>>();
    let title = format!("Activities near {name}");
    let mut out = format!(
        r#"<section class="workspace"><a href="/activities">All cities</a><h1>{}</h1><form class="filters">"#,
        esc(&title)
    );
    out.push_str(&choice(
        "radius",
        "Radius in km",
        "50 100 150 250 400",
        &radius.to_string(),
    ));
    out.push_str(&choice(
        "season",
        "Season",
        "all winter spring summer fall",
        season,
    ));
    out.push_str(&choice(
        "category",
        "Category",
        "all outdoor family festival sports arts food wellness holiday",
        category,
    ));
    out.push_str(&choice("days", "Trip days", "all 1 2", param("days")));
    out.push_str("<button>Apply</button></form>");
    out.push_str(
        &grid(
            &app,
            &headers,
            &p,
            &format!("/activities/{}", component(&city)),
            &ids,
        )
        .await?,
    );
    out.push_str("</section>");
    Ok(doc(&title, "", &out))
}

async fn restaurants(
    State(app): State<App>,
    headers: HeaderMap,
    Path(region): Path<String>,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let (name, state, country) = PLACES.get(&region).ok_or(MISSING)?;
    let title = format!("Restaurants in {name}");
    let mut out = format!(
        r#"<section class="workspace"><a href="/restaurants">All restaurant guides</a><h1>{}</h1><p>{} · {}</p>"#,
        esc(&title),
        esc(state),
        esc(country)
    );
    let db = app.pool.get().await.map_err(db_error)?;
    let rows=db.query(r#"WITH city AS (
        SELECT t."pinId" FROM "PinTag" t WHERE t.name=$1::text::citext
        AND EXISTS(SELECT FROM "PinTag" k WHERE k."pinId"=t."pinId" AND k.name IN ('Restaurant Opening','Restaurant','Restaurants','Top Restaurants'))
    ), curated AS (
        SELECT profile->>'pinSourceUrl' AS url,enabled,profile->'tile'->>'regionSlug' AS region FROM "RestaurantContent"
    )
    SELECT p.id,p."utcStartDateTime" FROM "Pin" p WHERE p."utcDeletedDateTime" IS NULL
        AND (p.id IN (SELECT "pinId" FROM city) OR p."sourceUrl" IN (SELECT url FROM curated WHERE enabled AND region=$2))
        AND NOT EXISTS(SELECT FROM curated c WHERE c.url=p."sourceUrl" AND (NOT c.enabled OR c.region<>$2))
        ORDER BY 2 DESC,p.id DESC"#,&[name,&region]).await.map_err(db_error)?;
    let venues=db.query(r#"SELECT profile FROM "RestaurantSpecialVenue" WHERE enabled AND "regionSlug"=$1 ORDER BY id"#,&[&region]).await.map_err(db_error)?;
    drop(db);
    let ids = rows.into_iter().map(|r| r.get(0)).collect::<Vec<i32>>();
    if !venues.is_empty() {
        out.push_str(r#"<h2>Featured venues</h2><div class="guide-links">"#);
        for row in venues {
            let venue: Value = row.get(0);
            if let Some(name) = venue["name"].as_str().or_else(|| venue["title"].as_str()) {
                let _ = write!(
                    out,
                    r#"<a href="/search?q={}">{}</a>"#,
                    component(name),
                    esc(name)
                );
            }
        }
        out.push_str("</div>");
    }
    out.push_str(
        &grid(
            &app,
            &headers,
            &p,
            &format!("/restaurants/{}", component(&region)),
            &ids,
        )
        .await?,
    );
    out.push_str("</section>");
    Ok(doc(&title, "", &out))
}

const PRODUCTS: &str = r#"SELECT row_to_json(x) FROM (SELECT c.name::text AS company,p.id,p.name::text,p.summary,p.overview,p.facts
    FROM "CompanyProduct" p JOIN "Company" c ON c.id=p."companyId" WHERE $1::text='' OR c.name=$1::text::citext ORDER BY p.rank,p.id) x"#;

pub(super) async fn product_links(app: &App, name: &str) -> Result<String> {
    let db = app.pool.get().await.map_err(db_error)?;
    let products=db.query(r#"SELECT p.name::text FROM "CompanyProduct" p JOIN "Company" c ON c.id=p."companyId" WHERE c.name=$1::text::citext ORDER BY p.rank,p.id"#,&[&name]).await.map_err(db_error)?;
    let mut out = String::new();
    if let Some(hub)=db.query_opt(r#"SELECT p.id,p.title::text FROM "CompanyHub" h JOIN "Company" c ON c.id=h."companyId" JOIN "Pin" p ON p.id=h."pinId" WHERE c.name=$1::text::citext AND p."utcDeletedDateTime" IS NULL"#,&[&name]).await.map_err(db_error)?{
        let _=write!(out,r#"<a href="{}">Company hub</a>"#,esc(&pin_path(hub.get(0),hub.get(1))));
    }
    for row in products {
        let product = row.get::<_, &str>(0);
        let _ = write!(
            out,
            r#"<a href="/company/{}/{}">{}</a>"#,
            component(&topic_slug(name)),
            component(&topic_slug(product)),
            esc(product)
        );
    }
    Ok(out)
}
async fn product(
    State(app): State<App>,
    headers: HeaderMap,
    Path((slug, product)): Path<(String, String)>,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let db = app.pool.get().await.map_err(db_error)?;
    let row = db
        .query(PRODUCTS, &[&""])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get::<_, Value>(0))
        .find(|v| {
            topic_slug(field(v, "company")) == slug && topic_slug(field(v, "name")) == product
        })
        .ok_or(MISSING)?;
    let rows=db.query(r#"WITH RECURSIVE branch AS (SELECT id,"companyId" FROM "CompanyProduct" WHERE id=$1
        UNION SELECT p.id,p."companyId" FROM "CompanyProduct" p JOIN branch b ON p."parentId"=b.id AND p."companyId"=b."companyId")
        SELECT DISTINCT p.id,p."utcStartDateTime" FROM "Pin" p JOIN "CompanyProductPin" l ON l."pinId"=p.id JOIN branch ON branch.id=l."productId"
        WHERE p."utcDeletedDateTime" IS NULL ORDER BY 2 DESC,1 DESC"#,&[&(id(&row) as i32)]).await.map_err(db_error)?;
    drop(db);
    let title = format!("{} · {}", field(&row, "name"), field(&row, "company"));
    let path = format!("/company/{}/{}", component(&slug), component(&product));
    let mut out = format!(
        r#"<section class="workspace"><a href="/company/{}">{}</a><h1>{}</h1>"#,
        component(&slug),
        esc(field(&row, "company")),
        esc(field(&row, "name"))
    );
    for k in ["summary", "overview"] {
        if let Some(text) = row[k].as_str() {
            let _ = write!(out, "<p>{}</p>", esc(text));
        }
    }
    for fact in items(&row, "facts") {
        let _ = write!(
            out,
            "<p><strong>{}</strong> {}</p>",
            esc(field(fact, "label")),
            esc(field(fact, "value"))
        );
    }
    let ids = rows.into_iter().map(|r| r.get(0)).collect::<Vec<i32>>();
    out.push_str(&grid(&app, &headers, &p, &path, &ids).await?);
    out.push_str("</section>");
    Ok(doc(&title, "", &out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiled_guides() {
        assert_eq!(CITIES.len(), 20);
        assert!(OUTINGS.len() > 1000);
        for city in ["kunming", "sanya", "fukuoka", "kaohsiung", "seoul"] {
            assert!(PLACES.contains_key(city));
        }
        assert!(km(0., 179., 0., -179.) < 225.);
        assert!(km(0., 0., 1., 0.) > 110.);
    }
}
