use super::*;
use crate::db_error;
use std::sync::LazyLock;

mod activities;
mod dining;

pub(super) async fn preview_ids(app: &App, kind: &str, slug: &str) -> Result<(String, Vec<i32>)> {
    if kind == "restaurants" {
        let name = PLACES.get(slug).ok_or(MISSING)?.0.clone();
        let rows = crate::extra::guide::region_data(app, slug, 0).await?;
        return Ok((
            name,
            rows.iter()
                .filter_map(|r| i32::try_from(id(r)).ok())
                .collect(),
        ));
    }
    let origin = CITIES.get(slug).ok_or(MISSING)?;
    let mut nearby = OUTINGS
        .iter()
        .map(|o| (km(origin.1, origin.2, o.1, o.2), o.0.as_str()))
        .filter(|(km, _)| *km <= 250.)
        .collect::<Vec<_>>();
    nearby.sort_by(|a, b| a.0.total_cmp(&b.0));
    let urls = nearby.into_iter().map(|v| v.1).collect::<Vec<_>>();
    let rows = app
        .db()
        .await?
        .query(activities::LIVE, &[&urls, &0i32])
        .await
        .map_err(db_error)?;
    let ids = rows
        .into_iter()
        .map(|r| (r.get::<_, String>(1), r.get::<_, i32>(0)))
        .collect::<HashMap<_, _>>();
    Ok((
        origin.0.clone(),
        urls.iter()
            .filter_map(|url| ids.get(*url).copied())
            .collect(),
    ))
}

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
        .route("/activities", get(activities::page))
        .route("/activities/{city}", get(activities::page))
        .route("/restaurants", get(directory))
        .route("/restaurants/{region}", get(dining::restaurants))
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
async fn directory(
    State(app): State<App>,
    headers: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    if !p.contains_key("q") && !p.contains_key("browse") {
        let viewer = crate::auth::viewer(&app, &headers).await?;
        let region = dining::nearest(&app, viewer).await?;
        return Ok(
            dining::restaurants(State(app), headers, Path(region), Query(p))
                .await?
                .into_response(),
        );
    }
    let title = "Restaurant guides";
    let mut out = format!(r#"<section class="workspace"><h1>{title}</h1>"#);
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
    out.push_str("</div></section>");
    Ok(doc(title, "", &out).into_response())
}

fn km(a: f64, b: f64, c: f64, d: f64) -> f64 {
    let arc = ((c - a).to_radians() / 2.).sin().powi(2)
        + a.to_radians().cos() * c.to_radians().cos() * ((d - b).to_radians() / 2.).sin().powi(2);
    12742. * arc.clamp(0., 1.).sqrt().asin()
}

const PRODUCTS: &str = r#"SELECT row_to_json(x) FROM (SELECT c.name::text AS company,p.id,p."parentId",p.name::text,p.summary,p.overview,p.facts
    FROM "CompanyProduct" p JOIN "Company" c ON c.id=p."companyId" WHERE NOT EXISTS(SELECT FROM "CompanyBlock" WHERE "userId"=$1 AND "companyId"=c.id) ORDER BY p.rank,p.id) x"#;

pub(super) async fn product_links(app: &App, name: &str) -> Result<String> {
    let db = app.db().await?;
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
pub(super) fn product_tile(out: &mut String, pin: &Value, tz: Tz) {
    let title = esc(field(pin, "title"));
    let url = href(pin);
    let badge = items(pin, "categories")
        .first()
        .and_then(Value::as_str)
        .unwrap_or_default();
    let gallery = catalog::gallery(pin, &url, &title, &esc(badge), None);
    let _ = write!(
        out,
        r#"<article dir="auto">{gallery}<a class="product-caption" href="{url}">"#
    );
    if let Some(date) = day(pin, tz) {
        let _ = write!(
            out,
            r#"<time datetime="{date}">{}</time>"#,
            date.format("%b %-d, %Y")
        );
    }
    let _ = write!(out, r#"<strong>{title}</strong>"#);
    if let Some(text) = pin["description"].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(
            out,
            "<span>{}</span>",
            esc(&text.chars().take(140).collect::<String>())
        );
    }
    out.push_str("</a></article>");
}

fn product_header(
    row: &Value,
    products: &[Value],
    base: &str,
    pictures: &BTreeMap<i32, String>,
) -> String {
    let company = esc(field(row, "company"));
    let title = esc(field(row, "name"));
    let mut out = format!(r#"<nav aria-label="Breadcrumb"><a href="{base}">{company}</a>"#);
    let mut ancestors = Vec::new();
    let mut node = row;
    while let Some(parent) = node["parentId"]
        .as_i64()
        .and_then(|key| products.iter().find(|p| id(p) == key))
    {
        if id(parent) == id(row) || ancestors.contains(&parent) {
            break;
        }
        ancestors.push(parent);
        node = parent;
    }
    for ancestor in ancestors.iter().rev() {
        let label = field(ancestor, "name");
        let _ = write!(
            out,
            r#"<span aria-hidden="true">/</span><a href="{base}/{}">{}</a>"#,
            component(&topic_slug(label)),
            esc(label)
        );
    }
    let _ = write!(
        out,
        r#"<span aria-hidden="true">/</span><span aria-current="page">{title}</span></nav><header class="topic-intro"><h1>{title}</h1>"#
    );
    if let Some(text) = row["summary"].as_str().filter(|s| !s.is_empty()) {
        let _ = write!(out, r#"<p class="topic-description">{}</p>"#, esc(text));
    }
    out.push_str("</header>");
    let facts = items(row, "facts");
    let overview = field(row, "overview").trim();
    if !overview.is_empty() || !facts.is_empty() {
        out.push_str(r#"<div class="product-info">"#);
        if !overview.is_empty() {
            out.push_str("<div>");
            let mut sources = Vec::new();
            for paragraph in overview.split("\n\n").filter(|s| !s.is_empty()) {
                out.push_str("<p>");
                let mut parts = paragraph.split("[pin:");
                out.push_str(&esc(parts.next().unwrap_or_default()));
                for part in parts {
                    if let Some((key, rest)) = part.split_once(']')
                        && let Ok(pin) = key.parse::<i32>()
                        && pin > 0
                    {
                        if !sources.contains(&pin) {
                            sources.push(pin);
                        }
                        let n = sources.iter().position(|v| *v == pin).unwrap_or(0) + 1;
                        let _ = write!(
                            out,
                            r#"<sup><a href="/pin/{pin}">[{n}]</a></sup>{}"#,
                            esc(rest)
                        );
                    } else {
                        let _ = write!(out, "[pin:{}", esc(part));
                    }
                }
                out.push_str("</p>");
            }
            out.push_str("</div>");
        }
        if !facts.is_empty() {
            let _ = write!(out, r#"<aside><h2>{title}</h2><dl>"#);
            for fact in facts {
                let label = esc(field(fact, "label"));
                let value = esc(field(fact, "value"));
                out.push_str("<div>");
                if let Some(pin) = fact["pinId"].as_i64().and_then(|n| i32::try_from(n).ok())
                    && let Some(src) = pictures.get(&pin)
                {
                    let _ = write!(
                        out,
                        r#"<a class="product-fact-photo" href="/pin/{pin}" tabindex="-1" aria-hidden="true"><img loading="lazy" alt="" src="{}"></a>"#,
                        esc(src)
                    );
                }
                let _ = write!(out, "<dt>{label}</dt><dd>");
                if let Some(pin) = fact["pinId"].as_i64().filter(|n| *n > 0) {
                    let _ = write!(out, r#"<a href="/pin/{pin}">{value}</a>"#);
                } else {
                    out.push_str(&value);
                }
                out.push_str("</dd></div>");
            }
            out.push_str("</dl></aside>");
        }
        out.push_str("</div>");
    }
    let mut links = String::new();
    for child in products
        .iter()
        .filter(|p| p["parentId"].as_i64() == Some(id(row)))
    {
        let name = field(child, "name");
        let _ = write!(
            links,
            r#"<a href="{base}/{}">{}</a>"#,
            component(&topic_slug(name)),
            esc(name)
        );
    }
    if !links.is_empty() {
        let _ = write!(
            out,
            r#"<nav aria-label="Related products" class="topic-links">{links}</nav>"#
        );
    }
    out
}
async fn product(
    State(app): State<App>,
    headers: HeaderMap,
    Path((slug, product)): Path<(String, String)>,
    Query(p): Query<Params>,
) -> Result<Html<String>> {
    let viewer = crate::auth::viewer(&app, &headers).await?;
    let db = app.db().await?;
    let products = db
        .query(PRODUCTS, &[&viewer])
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.get::<_, Value>(0))
        .filter(|v| topic_slug(field(v, "company")) == slug)
        .collect::<Vec<_>>();
    drop(db);
    let row = products
        .iter()
        .find(|v| topic_slug(field(v, "name")) == product)
        .ok_or(MISSING)?;
    let title = format!("{} · {}", field(row, "name"), field(row, "company"));
    let base = format!("/company/{}", component(&slug));
    let path = format!("{base}/{}", component(&product));
    let mut out = String::from(r#"<div class="results topic-page product-topic">"#);
    let dates = browse::Dates::load(&app, "product", &id(row).to_string(), viewer).await?;
    // Restrict photos to the product milestones visible to this viewer.
    let cited = items(row, "facts")
        .iter()
        .filter_map(|fact| i32::try_from(fact["pinId"].as_i64()?).ok())
        .filter(|n| dates.contains(*n))
        .collect::<Vec<_>>();
    let mut pictures = BTreeMap::new();
    if !cited.is_empty() {
        let db = app.db().await?;
        let media=db.query(r#"SELECT DISTINCT ON (pm."pinId") pm."pinId",json_build_object('thumbName',m."thumbName",'originalUrl',m."originalUrl")
             FROM "PinMedium" pm JOIN "Medium" m ON m.id=pm."mediumId"
             WHERE pm."pinId"=ANY($1) AND pm."utcDeletedDateTime" IS NULL AND m.type='1'
             ORDER BY pm."pinId",pm.weight DESC,pm.id"#,&[&cited]).await.map_err(db_error)?;
        for medium in media {
            let image: Value = medium.get(1);
            if let Some(src) = image_url(&image).or_else(|| {
                image["originalUrl"]
                    .as_str()
                    .filter(|v| v.starts_with("https://") && safe_url(v))
                    .map(str::to_owned)
            }) {
                pictures.insert(medium.get(0), src);
            }
        }
    }
    out.push_str(&product_header(row, &products, &base, &pictures));
    let (_, sections) = dates
        .page(&app, viewer, zone(&headers), &p, &path, true)
        .await?;
    out.push_str(&sections);
    out.push_str("</div>");
    Ok(doc(&title, "", &out))
}

#[test]
fn product_breadcrumbs_include_ancestors_and_tiles_keep_public_pin_links() {
    let row = json!({"id":7,"parentId":6,"name":"Phone","company":"A & B","overview":"Released [pin:9] and shipped [pin:9].","facts":[{"label":"Price","value":"<100","pinId":9}]});
    let html = product_header(
        &row,
        &[json!({"id":6,"name":"Mobile"})],
        "/company/a-b",
        &BTreeMap::from([(9, "/image.png".into())]),
    );
    assert!(html.contains("product-fact-photo") && html.contains("/image.png"));
    assert!(
        html.contains("/company/a-b/mobile")
            && html.contains("A &amp; B")
            && html.contains("&lt;100")
    );
    assert_eq!(html.matches("[1]").count(), 2);
    let mut tile = String::new();
    product_tile(
        &mut tile,
        &json!({"id":9,"title":"A < B","utcStartDateTime":"2026-12-30T00:00:00Z"}),
        chrono_tz::UTC,
    );
    assert!(
        tile.contains("/pin/9/")
            && tile.contains("Dec 30, 2026")
            && tile.contains("A &lt; B")
            && tile.contains("catalog-gallery")
    );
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
