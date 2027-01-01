//! Geographic drilldowns use previously enriched traffic only. No actor key,
//! IP, user handle, referring URL or individual coordinates leave PostgreSQL.
use super::traffic::number;
use super::*;
use deadpool_postgres::Transaction;

// The same event projection feeds all three reports. Details for the recent
// list are closed labels, not URLs, ad parameters or visitor-supplied text.
const VIEWS: &str = r#"SELECT "pinId" AS pin,viewer AS visitor,"utcCreatedDateTime" AS happened,
    'Pin view' AS activity,country,region,city,latitude,longitude FROM "PinView"
    WHERE ($1::date IS NULL OR day >= $1)"#;
const CLICKS: &str = r#"SELECT "pinId" AS pin,coalesce('u:'||"userId"::text,host(ip)) AS visitor,
    "utcCreatedDateTime" AS happened,CASE WHEN search THEN 'Store search' ELSE 'Product listing' END AS activity,
    country,region,city,latitude,longitude FROM "ShopClick"
    WHERE ($1::date IS NULL OR "utcCreatedDateTime" >= ($1::date::timestamp AT TIME ZONE 'UTC'))"#;
const ADS: &str = r#"SELECT coalesce("adPinId","pinId") AS pin,coalesce('u:'||"userId"::text,host(ip)) AS visitor,
    "utcCreatedDateTime" AS happened,CASE WHEN kind='product' THEN 'Product ad' ELSE 'Program ad' END AS activity,
    country,region,city,latitude,longitude FROM "AdClick"
    WHERE ($1::date IS NULL OR "utcCreatedDateTime" >= ($1::date::timestamp AT TIME ZONE 'UTC'))"#;

// Limit nested breakdowns to pins in the current table. A location based on
// just one or two visitors is represented only in its country's total.
const BREAKDOWN: &str = r#"
, countries AS (
    SELECT upper(country) AS code,count(*) hits,count(DISTINCT visitor) people
    FROM events WHERE country ~ '^[A-Za-z]{2}$'
    GROUP BY 1 ORDER BY hits DESC,code LIMIT 250
), cities AS (
    SELECT upper(country) AS code,region,city,count(*) hits,count(DISTINCT visitor) people,
        round(avg(latitude) FILTER(WHERE latitude BETWEEN -90 AND 90 AND longitude BETWEEN -180 AND 180)::numeric,1) AS lat,
        round(avg(longitude) FILTER(WHERE latitude BETWEEN -90 AND 90 AND longitude BETWEEN -180 AND 180)::numeric,1) AS lon
    FROM events WHERE nullif(trim(city),'') IS NOT NULL AND country ~ '^[A-Za-z]{2}$'
    GROUP BY 1,2,3 HAVING count(DISTINCT visitor)>=3 ORDER BY hits DESC,code,region,city LIMIT 200
), per_pin AS (
    SELECT pin,upper(country) AS code,count(*) hits,
        row_number() OVER(PARTITION BY pin ORDER BY count(*) DESC,upper(country)) AS position
    FROM events WHERE pin=ANY($2::int[]) AND country ~ '^[A-Za-z]{2}$' GROUP BY 1,2
), recent AS (
    SELECT happened,pin,activity FROM events WHERE happened IS NOT NULL
    ORDER BY happened DESC,pin LIMIT 25
)
SELECT json_build_object(
    'total',(SELECT count(*) FROM events),
    'countries',(SELECT json_agg(json_build_array(code,hits,people) ORDER BY hits DESC,code) FROM countries),
    'cities',(SELECT json_agg(json_build_array(code,region,city,hits,people,lat,lon) ORDER BY hits DESC,code,region,city) FROM cities),
    'pins',(SELECT json_agg(json_build_array(pin,code,hits) ORDER BY pin,position) FROM per_pin WHERE position<=10),
    'latest',(SELECT json_agg(json_build_array(to_char(r.happened AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI'),
                     r.activity,p.id,p.title) ORDER BY r.happened DESC,r.pin)
              FROM recent r LEFT JOIN "Pin" p ON p.id=r.pin AND p."utcDeletedDateTime" IS NULL))"#;

pub(super) async fn load(
    tx: &Transaction<'_>,
    path: &str,
    from: Option<NaiveDate>,
    data: &Value,
) -> Result<Value> {
    let (events, key) = match path {
        "views" => (VIEWS, "rows"),
        "clicks" => (CLICKS, "extra"),
        "ads" => (ADS, ""),
        _ => return Ok(Value::Null),
    };
    let pins: Vec<i32> = rows(&data[key])
        .iter()
        .filter_map(|row| i32::try_from(row.as_array()?.last()?.as_i64()?).ok())
        .collect();
    let sql = format!("WITH events AS ({events}) {BREAKDOWN}");
    Ok(tx
        .query_one(&sql, &[&from, &pins])
        .await
        .map_err(db_error)?
        .get(0))
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn country(v: &Value) -> String {
    let code = esc(v.as_str().unwrap_or_default());
    format!(r#"<span data-region-code>{code}</span>"#)
}

pub(super) fn drilldown(out: &mut String, data: &Value, id: i64) {
    let mut places = rows(&data["pins"])
        .iter()
        .filter(|row| row[0].as_i64() == Some(id))
        .peekable();
    if places.peek().is_none() {
        return;
    }
    out.push_str(r#"<details class="pin-places"><summary>Places</summary><ol>"#);
    for row in places {
        let _ = write!(
            out,
            "<li>{}<strong>{}</strong></li>",
            country(&row[1]),
            number(row[2].as_u64().unwrap_or_default())
        );
    }
    out.push_str("</ol></details>");
}

fn coords(row: &Value) -> Option<(f64, f64)> {
    let (lat, lon) = (row[5].as_f64()?, row[6].as_f64()?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

pub(super) fn render(out: &mut String, path: &str, data: &Value) {
    if data.is_null() {
        return;
    }
    let views = path == "views";
    let metric = if views { "Views" } else { "Clicks" };
    let title = if path == "ads" {
        "Where clicks came from"
    } else {
        "Where from"
    };
    let countries = rows(&data["countries"]);
    let cities = rows(&data["cities"]);
    let with_map = cities.iter().any(|row| coords(row).is_some());
    let _ = write!(
        out,
        r#"<section class="traffic-panel place-report"><header><h2>{title}</h2><button type="button" data-map-overview hidden>Show all cities</button></header>"#
    );
    if data["total"] == 0 {
        out.push_str("<p>There are no events in this period.</p></section>");
        return;
    }
    if with_map {
        let _ = write!(
            out,
            r#"<link rel="stylesheet" href="/assets/leaflet.css"><script defer src="/assets/leaflet.js"></script>
        <div data-traffic-map data-metric="{metric}" tabindex="0" role="region" aria-label="{metric} by city" hidden></div>"#
        );
    } else if countries.is_empty() {
        out.push_str("<p>Location data is unavailable for this period.</p>");
    } else {
        out.push_str("<p>No city coordinates are available to plot for this period.</p>");
    }
    if !countries.is_empty() {
        let total = data["total"].as_u64().unwrap_or_default();
        let located = countries.iter().filter_map(|r| r[1].as_u64()).sum::<u64>();
        let _ = write!(
            out,
            r#"<p class="place-note">Country known for {} of {} events. Locations describe the network. Cities require at least three visitors. IP geolocation by <a href="https://db-ip.com/" target="_blank" rel="noopener noreferrer">DB-IP</a>.</p>"#,
            number(located),
            number(total)
        );
        out.push_str(r#"<div class="place-columns">"#);
        for (name, list) in [("Country", countries), ("City", cities)] {
            if list.is_empty() {
                continue;
            }
            let _ = write!(
                out,
                r#"<div class="traffic-table"><table><thead><tr><th>{name}</th><th>{metric}</th><th>People</th></tr></thead><tbody>"#
            );
            for row in list {
                let (label, index) = if name == "Country" {
                    (country(&row[0]), 1)
                } else {
                    let parts = [&row[2], &row[1], &row[0]]
                        .iter()
                        .filter_map(|v| v.as_str())
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let label = esc(&parts);
                    if let Some((lat, lon)) = coords(row) {
                        let hits = row[3].as_u64().unwrap_or_default();
                        (
                            format!(
                                r#"<span>{label}</span><button type="button" data-locate-place data-lat="{lat}" data-lon="{lon}" data-hits="{hits}" hidden>{label}</button>"#
                            ),
                            3,
                        )
                    } else {
                        (label, 3)
                    }
                };
                let _ = write!(
                    out,
                    "<tr><td>{label}</td><td>{}</td><td>{}</td></tr>",
                    number(row[index].as_u64().unwrap_or_default()),
                    number(row[index + 1].as_u64().unwrap_or_default())
                );
            }
            out.push_str("</tbody></table></div>");
        }
        out.push_str("</div>");
    }
    out.push_str("</section>");
    let recent = rows(&data["latest"]);
    if recent.is_empty() {
        return;
    }
    let event = if views { "views" } else { "clicks" };
    let _ = write!(
        out,
        r#"<section class="traffic-panel latest-traffic"><h2>Latest {event}</h2><ol>"#
    );
    for row in recent {
        let _ = write!(
            out,
            r#"<li><time>{} UTC</time><span>{}</span>"#,
            esc(row[0].as_str().unwrap_or_default()),
            esc(row[1].as_str().unwrap_or_default())
        );
        if let Some(id) = row[2].as_i64() {
            let _ = write!(
                out,
                r#"<a href="/pin/{id}">{}</a>"#,
                esc(row[3].as_str().unwrap_or("Pin"))
            );
        }
        out.push_str("</li>");
    }
    out.push_str("</ol></section>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_events_and_missing_coordinates_have_distinct_messages() {
        let mut out = String::new();
        render(&mut out, "views", &json!({"total":0}));
        assert!(out.contains("no events"));
        assert!(!out.contains("leaflet.js"));
        out.clear();
        render(
            &mut out,
            "clicks",
            &json!({"total":4,"countries":[["US",3,2]],"cities":[["US","WA","Seattle",3,3,null,null]]}),
        );
        assert!(out.contains("No city coordinates"));
        assert!(out.contains("Seattle"));
        assert!(!out.contains("data-locate-place"));
        assert!(!out.contains("leaflet.js"));
        out.clear();
        render(
            &mut out,
            "ads",
            &json!({"total":1,"countries":null,"cities":null}),
        );
        assert!(out.contains("Location data is unavailable"));
    }

    #[test]
    fn places_are_escaped_and_links_are_scoped_to_the_selected_pin() {
        let data = json!({
            "total":10,
            "countries":[["US",7,4],["JP",3,3]],
            "cities":[["US","CA","<city>",7,4,37.8,-122.4],["JP",null,"Tokyo",3,3,100,185]],
            "pins":[[12,"US",7],[13,"JP",3]],
            "latest":[["2026-12-30 09:18","Pin view",12,"<script>bad()</script>"]]
        });
        let mut out = String::new();
        drilldown(&mut out, &data, 12);
        assert!(out.contains("US"));
        assert!(!out.contains("JP"));
        out.clear();
        drilldown(&mut out, &data, 1);
        assert!(out.is_empty());
        render(&mut out, "views", &data);
        assert!(out.contains("data-traffic-map"));
        assert_eq!(out.matches("data-locate-place").count(), 1);
        assert!(out.contains("&lt;city&gt;") && out.contains("&lt;script&gt;"));
        assert!(out.contains(r#"href="/pin/12""#));
        assert!(!out.contains("<script>bad()"));
    }
}
