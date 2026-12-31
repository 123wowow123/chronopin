use super::*;
use crate::{
    auth, cookie,
    pages::pin_path,
    timeline::{cutoff, restaurant_price, translate},
};
use axum::http::HeaderMap;

fn href(row: &Value) -> String {
    pin_path(
        row["id"].as_i64().unwrap_or_default() as i32,
        row["title"].as_str().unwrap_or_default(),
    )
}

fn coordinates(input: &str) -> Result<(f64, f64)> {
    let (lat, lon) = input.split_once(',').ok_or(BAD)?;
    let lat: f64 = lat.parse().map_err(|_| BAD)?;
    let lon: f64 = lon.parse().map_err(|_| BAD)?;
    if lat.abs() <= 90.0 && lon.abs() <= 180.0 {
        Ok((lat, lon))
    } else {
        Err(BAD)
    }
}

#[derive(Default)]
struct Markers {
    pins: Vec<Value>,
    count: usize,
}

enum Projection {
    Count,
    Localized,
    GeoJson,
}

async fn markers(app: &App, h: &HeaderMap, p: &Params, projection: Projection) -> Result<Markers> {
    let from = p
        .get("from")
        .filter(|s| !s.is_empty())
        .map(|s| instant(s))
        .transpose()?;
    let to = p
        .get("to")
        .filter(|s| !s.is_empty())
        .map(|s| instant(s))
        .transpose()?;
    let since = cutoff(p, Utc::now())?;
    let q = p.get("q").map(|s| s.trim()).unwrap_or_default();
    let watch = p.get("f").is_some_and(|s| s.eq_ignore_ascii_case("watch"));
    let viewer = if watch || !q.is_empty() {
        auth::viewer(app, h).await?
    } else {
        0
    };
    let watched = (watch && viewer > 0).then_some(viewer);
    let restaurants = p.get("show").is_some_and(|s| s == "restaurants");
    let near = p
        .get("near")
        .filter(|s| !s.is_empty())
        .map(|s| coordinates(s))
        .transpose()?;
    // A supplied position is used only by an explicit local search.
    let mut nearby = false;
    let q = q
        .split_whitespace()
        .filter(|term| {
            if matches!(
                term.to_ascii_lowercase().as_str(),
                "within:me" | "within:local"
            ) {
                nearby = true;
                false
            } else {
                true
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if nearby && near.is_none() {
        return Ok(Markers::default());
    }
    let near = near.filter(|_| nearby);
    let ids = if q.is_empty() {
        None
    } else {
        Some(search_matches(app, &q, viewer, watched.is_some(), viewer_zone(h)).await?)
    };
    let min = if watched.is_some() || ids.is_some() || nearby {
        None
    } else {
        counts::confidence(app).await?
    };
    let lon = near.map(|p| p.1);
    let lat = near.map(|p| p.0);
    // Alternate layers need only their count. Let PostgreSQL skip the
    // unused media, ratings and other projections, with identical filters.
    let sql = match projection {
        Projection::Count => concat!(
            "SELECT count(*) AS count FROM (",
            include_str!("map.sql"),
            ") markers"
        ),
        _ => concat!(
            include_str!("map.sql"),
            r#" ORDER BY "p"."utcStartDateTime", "p"."id""#
        ),
    };
    let mut result = rows(
        app,
        sql,
        &[
            &from,
            &to,
            &since,
            &min,
            &watched,
            &restaurants,
            &ids,
            &lon,
            &lat,
        ],
    )
    .await?;
    if matches!(projection, Projection::Count) {
        let count = result
            .first()
            .and_then(|r| r["count"].as_u64())
            .ok_or(UNAVAILABLE)?;
        return Ok(Markers {
            pins: vec![],
            count: count as usize,
        });
    }
    for pin in &mut result {
        normalize_times(
            pin,
            &["utcStartDateTime", "utcEndDateTime", "utcCreatedDateTime"],
        );
        if let Some(url) = pin.as_object_mut().and_then(|obj| obj.remove("sourceUrl"))
            && let Some(price) = url.as_str().and_then(restaurant_price)
        {
            pin["restaurantPriceRange"] = price.into()
        }
    }
    if matches!(projection, Projection::Localized)
        && let Some(lang) = p
            .get("lang")
            .cloned()
            .or_else(|| cookie(h, "locale"))
            .filter(|s| s != "en")
    {
        let db = app.pool.get().await.map_err(|_| UNAVAILABLE)?;
        for chunk in result.chunks_mut(256) {
            let ids: Vec<i32> = chunk
                .iter()
                .map(|r| r["id"].as_i64().unwrap_or_default() as i32)
                .collect();
            translate(&db, chunk, &ids, Some(&lang)).await?;
        }
    }
    Ok(Markers {
        count: result.len(),
        pins: result,
    })
}

// Curated offers are the only source of links and positions. Only the
// identifiers are accepted from the request.
async fn specials(app: &App, input: &str) -> Result<Vec<Value>> {
    let requested: Vec<String> = serde_json::from_str(input).map_err(|_| BAD)?;
    if requested.len() > 200 {
        return Err(BAD);
    }
    if requested.is_empty() {
        return Ok(vec![]);
    }
    let query = r#"WITH venues AS (
        SELECT row_number() OVER (ORDER BY id) AS position,profile,
            regexp_replace(btrim(profile->>'pinSourceUrl'),'^https?://','','i') AS source
        FROM "RestaurantSpecialVenue" WHERE enabled
    ), pins AS (
        SELECT DISTINCT ON (source) * FROM (
            SELECT id,title,regexp_replace(btrim("sourceUrl"),'^https?://','','i') AS source
            FROM "Pin" WHERE "utcDeletedDateTime" IS NULL
        ) pin WHERE source IN (SELECT source FROM venues) ORDER BY source,id
    )
    SELECT v.position,v.profile,p.id,p.title FROM venues v JOIN pins p USING(source) ORDER BY v.position"#;
    let mut out = vec![];
    for r in rows(app, query, &[]).await? {
        let v = &r["profile"];
        let Some(source) = v["pinSourceUrl"].as_str() else {
            continue;
        };
        let loc = &v["location"];
        let (Some(lat), Some(lon)) = (loc["latitude"].as_f64(), loc["longitude"].as_f64()) else {
            continue;
        };
        if lat.abs() > 90.0 || lon.abs() > 180.0 {
            continue;
        }
        let mut labels = vec![];
        for (i, offer) in v["specials"].as_array().into_iter().flatten().enumerate() {
            if !requested.contains(&format!("{source}#{i}")) {
                continue;
            }
            if offer["discounted"] == true
                || (offer["limitedTime"] == true
                    && ["validFrom", "validThrough"]
                        .iter()
                        .all(|k| offer[k].as_str().is_some_and(|s| !s.is_empty())))
            {
                labels.push(
                    ["title", "schedule"]
                        .iter()
                        .filter_map(|k| offer[k].as_str().filter(|s| !s.is_empty()))
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
            }
        }
        if labels.is_empty() {
            continue;
        }
        let media = if let Some(src) = v["photo"]["src"].as_str() {
            json!([{"type":"1","originalUrl":src}])
        } else {
            json!([])
        };
        out.push(json!({"id":-r["position"].as_i64().ok_or(UNAVAILABLE)?,"title":v["name"],"address":v["address"].as_str().unwrap_or(""),"categories":["Food"],"latitude":lat,"longitude":lon,"allDay":true,"utcStartDateTime":format!("{}T00:00:00Z",v["checkedAt"].as_str().unwrap_or("")),"restaurantHref":href(&r),"specialLabel":labels.join(" / "),"media":media}));
    }
    Ok(out)
}

pub(super) async fn map(
    State(app): State<App>,
    h: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    if let Some(input) = p.get("specials") {
        return Ok((
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({"pins":specials(&app,input).await?})),
        )
            .into_response());
    }
    let count = p.get("count").is_some_and(|v| v == "1");
    let result = if count {
        let data = markers(&app, &h, &p, Projection::Count).await?;
        json!({"count":data.count})
    } else {
        let data = markers(&app, &h, &p, Projection::Localized).await?;
        json!({"pins":data.pins})
    };
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(result)).into_response())
}

fn feature(origin: &str, pin: Value) -> Value {
    json!({"type":"Feature","id":pin["id"],"geometry":{"type":"Point","coordinates":[pin["longitude"],pin["latitude"]]},
        "properties":{"title":pin["title"],"url":format!("{origin}{}",href(&pin)),"address":pin["address"],"categories":pin["categories"],
        "allDay":pin["allDay"],"start":pin["utcStartDateTime"],"end":pin["utcEndDateTime"],"megawatts":pin["megawatts"]}})
}

pub(super) async fn geojson(
    State(app): State<App>,
    h: HeaderMap,
    Query(p): Query<Params>,
) -> Result<Response> {
    let features = markers(&app, &h, &p, Projection::GeoJson)
        .await?
        .pins
        .into_iter()
        .map(|pin| feature(&app.origin, pin))
        .collect::<Vec<_>>();
    Ok((
        [
            (header::CONTENT_TYPE, "application/geo+json; charset=utf-8"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::CACHE_CONTROL, "private, no-store"),
        ],
        Json(json!({"type":"FeatureCollection","features":features})),
    )
        .into_response())
}

#[derive(Default)]
struct Totals {
    count: i64,
    cost: f64,
    storage: f64,
    added: f64,
    capacity: f64,
    lat: f64,
    lon: f64,
    located: i64,
}
impl Totals {
    fn add(&mut self, r: &Value, cost: f64) {
        self.count += 1;
        self.cost += cost;
        self.storage += r["storageAcreFt"].as_f64().unwrap_or_default();
        self.added += r["addedStorageAcreFt"].as_f64().unwrap_or_default();
        self.capacity += r["capacityMw"].as_f64().unwrap_or_default();
        if let (Some(lat), Some(lon)) = (r["lat"].as_f64(), r["lon"].as_f64()) {
            self.lat += lat;
            self.lon += lon;
            self.located += 1;
        }
    }
    fn fields(&self) -> Value {
        json!({"count":self.count,"costUsd":self.cost,"storageAcreFt":self.storage,"addedStorageAcreFt":self.added,"capacityMw":self.capacity})
    }
}

pub(crate) fn aggregate(dams: &[Value]) -> Value {
    let mut totals = Totals::default();
    let mut states: HashMap<&str, Totals> = HashMap::new();
    let mut statuses: HashMap<&str, i64> = HashMap::new();
    let mut scopes: HashMap<&str, i64> = HashMap::new();
    let mut priced = 0;
    let mut tallest: Option<(f64, &Value)> = None;
    for r in dams {
        let cost = if r["priceCurrency"] == "USD" {
            r["price"].as_f64().unwrap_or_default()
        } else {
            0.
        };
        if cost > 0. {
            priced += 1
        }
        totals.add(r, cost.max(0.));
        if let Some(height) = r["heightFt"].as_f64()
            && tallest.is_none_or(|(h, _)| height > h)
        {
            tallest = Some((height, &r["id"]))
        }
        *statuses
            .entry(r["status"].as_str().unwrap_or("No status tag"))
            .or_default() += 1;
        if let Some(scope) = r["scope"].as_str().filter(|s| !s.is_empty()) {
            *scopes.entry(scope).or_default() += 1
        }
        if let Some(state) = r["state"].as_str().filter(|s| !s.is_empty()) {
            states.entry(state).or_default().add(r, cost)
        }
    }
    let mut summary = totals.fields();
    summary["states"] = states.len().into();
    summary["byScope"] = json!(scopes);
    summary["byStatus"] = json!(statuses);
    summary["pricedCount"] = priced.into();
    summary["tallestFt"] = json!(tallest.map(|r| r.0));
    summary["tallestId"] = json!(tallest.map(|r| r.1));
    let mut states: Vec<_> = states.into_iter().filter(|(_, s)| s.located > 0).collect();
    states.sort_by(|(left, a), (right, b)| {
        b.cost
            .total_cmp(&a.cost)
            .then(b.count.cmp(&a.count))
            .then(left.cmp(right))
    });
    let by_state = states
        .into_iter()
        .map(|(name, s)| {
            let mut data = s.fields();
            data["state"] = name.into();
            data["lat"] = (s.lat / s.located as f64).into();
            data["lon"] = (s.lon / s.located as f64).into();
            data
        })
        .collect::<Vec<_>>();
    json!({"totals":summary,"byState":by_state})
}
pub(super) async fn dams(State(app): State<App>) -> Result<Json<Value>> {
    let mut data = rows(&app, include_str!("dams.sql"), &[]).await?;
    for r in &mut data {
        r["href"] = href(r).into()
    }
    let mut response = aggregate(&data);
    response["dams"] = Value::Array(data);
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn geojson_longitude_first() {
        let result = feature(
            "https://example.test",
            json!({"id":9,"latitude":33,"longitude":-113,"title":"New Site"}),
        );
        assert_eq!(result["geometry"]["coordinates"], json!([-113, 33]));
        assert_eq!(
            result["properties"]["url"],
            "https://example.test/pin/9/new-site"
        );
        assert!(coordinates("0,NaN").is_err());
        assert!(coordinates("-91,45").is_err());
    }
    #[test]
    fn aggregate_only_usd_and_located() {
        let out = aggregate(&[
            json!({"id":1,"state":"NY","heightFt":60,"price":85,"priceCurrency":"EUR"}),
            json!({"id":2,"state":"CA","lat":30,"lon":-119,"price":9,"priceCurrency":"USD"}),
        ]);
        assert_eq!(out["totals"]["pricedCount"], 1);
        assert_eq!(out["totals"]["tallestId"], 1);
        assert_eq!(out["totals"]["states"], 2);
        assert_eq!(out["byState"].as_array().unwrap().len(), 1);
    }
}
