use super::*;
use chrono::{Datelike, Duration};
use futures_util::{StreamExt, TryStreamExt, stream};
pub(super) fn routes() -> Router<App> {
    Router::new()
        .route("/api/weather", get(local))
        .route("/api/pins/{id}/weather", get(pin))
        .route("/api/place", get(place))
        .route("/api/place/search", get(search))
        .route("/api/place/autocomplete", get(autocomplete))
        .route("/api/place/reverse", get(reverse))
        .route("/api/viewer-country", get(country))
}
const FORECAST: &str = "https://api.open-meteo.com/v1/forecast";
const ARCHIVE: &str = "https://archive-api.open-meteo.com/v1/archive";
const GEOCODE: &str = "https://geocoding-api.open-meteo.com/v1/search";
const DAILY: &str =
    "weather_code,temperature_2m_max,temperature_2m_min,precipitation_sum,wind_speed_10m_max";
const MONTH: u64 = 30 * 86400;
const GATEWAY: S = S::BAD_GATEWAY;
fn reply(v: V, policy: &'static str) -> Response {
    ([("cache-control", policy)], Json(v)).into_response()
}
fn no_content() -> Response {
    S::NO_CONTENT.into_response()
}
fn builder(base: &str, params: &[(&str, &str)]) -> url::Url {
    url::Url::parse_with_params(base, params).expect("static provider URL")
}
static METEO: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
async fn meteo(url: url::Url, ttl: u64) -> Result<V> {
    let _slot = tokio::time::timeout(std::time::Duration::from_secs(6), METEO.acquire())
        .await
        .map_err(|_| GATEWAY)?
        .map_err(|_| GATEWAY)?;
    external::json(url.as_str(), ttl).await.ok_or(GATEWAY)
}
fn round(v: f64) -> f64 {
    (v * 100. + 0.5).floor() / 100.
}
fn valid(a: f64, b: f64) -> bool {
    a.abs() <= 90. && b.abs() <= 180.
}
fn coordinates(q: &Params) -> Option<(f64, f64)> {
    let (a, b) = (
        q.get("lat")?.parse::<f64>().ok()?,
        q.get("lon")?.parse::<f64>().ok()?,
    );
    valid(a, b).then_some((round(a), round(b)))
}
fn lang(q: &Params) -> &str {
    q.get("lang")
        .map(String::as_str)
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase()))
        .unwrap_or("en")
}
pub(crate) fn language_country(header: &str) -> Option<String> {
    header.split(',').find_map(|item| {
        let (base, rest) = item.trim().split_once(['-', '_'])?;
        let country = rest.get(0..2)?;
        ((2..=3).contains(&base.len())
            && base
                .bytes()
                .chain(country.bytes())
                .all(|b| b.is_ascii_alphabetic())
            && !rest
                .as_bytes()
                .get(2)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_'))
        .then(|| country.to_ascii_uppercase())
    })
}
use std::net::{IpAddr, SocketAddr};
// A trusted reverse proxy appends the real client address. Stop at the
// rightmost untrusted hop to ignore client-supplied prefixes.
pub(crate) fn client_ip(peer: IpAddr, h: &HeaderMap, trusted: &[IpAddr]) -> IpAddr {
    let mut current = peer;
    for raw in h
        .get_all("x-forwarded-for")
        .iter()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let Ok(line) = raw.to_str() else { return peer };
        for token in line.rsplit(',') {
            if !trusted.contains(&current) {
                return current;
            }
            let Ok(ip) = token.trim().parse::<IpAddr>() else {
                return peer;
            };
            current = ip;
        }
    }
    current
}
pub(crate) async fn geo_code(ip: IpAddr) -> Option<String> {
    static READER: tokio::sync::OnceCell<Option<maxminddb::Reader<Vec<u8>>>> =
        tokio::sync::OnceCell::const_new();
    let reader = READER
        .get_or_init(|| async {
            let path = std::path::PathBuf::from(std::env::var_os("GEOIP_DIR")?)
                .join("dbip-country-lite.mmdb");
            tokio::task::spawn_blocking(move || maxminddb::Reader::open_readfile(path).ok())
                .await
                .ok()
                .flatten()
        })
        .await
        .as_ref()?;
    let record: V = reader.lookup(ip).ok()??;
    record["country"]["iso_code"]
        .as_str()
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}
async fn country(
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>,
    h: HeaderMap,
) -> Response {
    let trusted: Vec<IpAddr> = std::env::var("CHRONOPIN_TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let ip = client_ip(peer.ip(), &h, &trusted);
    let code = tokio::time::timeout(std::time::Duration::from_millis(1500), geo_code(ip))
        .await
        .ok()
        .flatten()
        .or_else(|| {
            h.get(header::ACCEPT_LANGUAGE)
                .and_then(|v| v.to_str().ok())
                .and_then(language_country)
        });
    private(json!({"country":code}))
}
fn join(s: &[&str]) -> String {
    let mut seen = HashSet::new();
    s.iter()
        .copied()
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .collect::<Vec<_>>()
        .join(", ")
}
async fn geocode(name: &str, language: &str, count: &str) -> Result<Vec<V>> {
    let url = builder(
        GEOCODE,
        &[
            ("name", name),
            ("language", language),
            ("count", count),
            ("format", "json"),
        ],
    );
    let mut result = meteo(url, MONTH).await?;
    Ok(result["results"]
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default())
}
fn term(q: &Params) -> String {
    q.get("q")
        .map(|s| s.trim().chars().take(100).collect())
        .unwrap_or_default()
}
fn named(r: &V, full: bool) -> Option<V> {
    let a = r["latitude"].as_f64()?;
    let b = r["longitude"].as_f64()?;
    if !valid(a, b) {
        return None;
    }
    let name = r["name"].as_str().filter(|s| !s.is_empty())?;
    let display = if full {
        join(&[
            name,
            r["admin1"].as_str().unwrap_or_default(),
            r["country"].as_str().unwrap_or_default(),
        ])
    } else {
        name.to_owned()
    };
    Some(json!({"latitude":round(a),"longitude":round(b),"name":display}))
}
async fn search(Query(q): Query<Params>) -> Result<Response> {
    let query = term(&q);
    let rows = if query.encode_utf16().count() < 2 {
        vec![]
    } else {
        geocode(&query, lang(&q), "6").await?
    };
    Ok(reply(
        V::Array(rows.iter().filter_map(|r| named(r, true)).collect()),
        "public, max-age=604800",
    ))
}
async fn zone(q: &Params, h: &HeaderMap) -> Result<Option<V>> {
    let tz = q
        .get("tz")
        .cloned()
        .or_else(|| crate::cookie(h, "tz"))
        .unwrap_or_default();
    if !tz.contains('/') || tz.starts_with("Etc/") || tz.parse::<chrono_tz::Tz>().is_err() {
        return Ok(None);
    }
    let city = tz.rsplit('/').next().unwrap_or_default().replace('_', " ");
    let rows = geocode(&city, "en", "10").await?;
    Ok(rows
        .iter()
        .find(|r| r["timezone"] == tz)
        .or_else(|| rows.first())
        .and_then(|r| named(r, false)))
}
async fn place(h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    Ok(zone(&q, &h)
        .await?
        .map(|v| reply(v, "private, max-age=86400"))
        .unwrap_or_else(no_content))
}
fn request(base: &str, a: f64, b: f64, prob: bool) -> url::Url {
    let mut daily = DAILY.to_owned();
    if prob {
        daily.push_str(",precipitation_probability_max")
    }
    builder(
        base,
        &[
            ("latitude", &a.to_string()),
            ("longitude", &b.to_string()),
            ("timezone", "auto"),
            ("daily", &daily),
        ],
    )
}
fn day(data: &V, i: usize, kind: &str) -> V {
    let d = &data["daily"];
    json!({"kind":kind,"date":d["time"][i],"timezone":data["timezone"],"weatherCode":d["weather_code"][i],"temperatureMax":d["temperature_2m_max"][i],"temperatureMin":d["temperature_2m_min"][i],"precipitationSum":d["precipitation_sum"][i],"precipitationProbability":d["precipitation_probability_max"][i],"windSpeedMax":d["wind_speed_10m_max"][i]})
}
async fn local(h: HeaderMap, Query(q): Query<Params>) -> Result<Response> {
    let (a, b, name) = if ["lat", "lon"]
        .iter()
        .any(|k| q.get(*k).is_some_and(|s| !s.is_empty()))
    {
        let (a, b) = coordinates(&q).ok_or(BAD)?;
        (a, b, V::Null)
    } else {
        let Some(p) = zone(&q, &h).await? else {
            return Ok(no_content());
        };
        (
            p["latitude"].as_f64().ok_or(GATEWAY)?,
            p["longitude"].as_f64().ok_or(GATEWAY)?,
            p["name"].clone(),
        )
    };
    let mut url = request(FORECAST, a, b, true);
    url.query_pairs_mut()
        .append_pair("current", "temperature_2m,weather_code,is_day")
        .append_pair("forecast_days", "1");
    let v = meteo(url, 900).await?;
    let c = &v["current"];
    if c.is_null() || v["daily"]["time"][0].is_null() {
        return Ok(no_content());
    }
    let mut r = day(&v, 0, "forecast");
    r["current"] = json!({"weatherCode":c["weather_code"],"temperature":c["temperature_2m"],"isDay":c["is_day"]!=0});
    if !name.is_null() {
        r["place"] = name
    }
    Ok(reply(r, "private, max-age=900"))
}
fn interval(mut u: url::Url, date: NaiveDate, radius: i64) -> url::Url {
    let delta = Duration::days(radius);
    u.query_pairs_mut()
        .append_pair("start_date", &(date - delta).to_string())
        .append_pair("end_date", &(date + delta).to_string());
    u
}
fn typical(results: &[V], date: NaiveDate, year: i32) -> Option<V> {
    let mut days = vec![];
    for data in results {
        for i in 0..data["daily"]["time"].as_array().map_or(0, Vec::len) {
            let d = day(data, i, "typical");
            if d["temperatureMax"].is_number() {
                days.push(d)
            }
        }
    }
    if days.is_empty() {
        return None;
    }
    let mean = |key: &str| {
        let mut known = days.iter().filter_map(|v| v[key].as_f64()).peekable();
        known.peek()?;
        let (sum, n) = known.fold((0., 0.), |(sum, n), v| (sum + v, n + 1.));
        Some((sum / n * 10. + 0.5).floor() / 10.)
    };
    let wet = days
        .iter()
        .filter(|d| d["precipitationSum"].as_f64().unwrap_or_default() >= 1.)
        .count();
    Some(
        json!({"kind":"typical","date":date,"timezone":results.first()?["timezone"],"fromYear":year-5,"toYear":year-1,"weatherCode":null,"temperatureMax":mean("temperatureMax"),"temperatureMin":mean("temperatureMin"),"precipitationSum":mean("precipitationSum"),"precipitationProbability":(wet as f64*100./days.len() as f64).round() as i32,"windSpeedMax":mean("windSpeedMax")}),
    )
}
async fn pin(State(app): State<App>, Path(id): Path<i32>) -> Result<Response> {
    let v=rows(&app,r#"SELECT ST_Y(location::geometry) AS lat, ST_X(location::geometry) AS lon,"utcStartDateTime" AS start,"allDay" FROM "Pin" WHERE id=$1 AND "utcDeletedDateTime" IS NULL"#,&[&id]).await?.pop().ok_or(MISSING)?;
    let (Some(a), Some(b), Some(raw)) = (v["lat"].as_f64(), v["lon"].as_f64(), v["start"].as_str())
    else {
        return Ok(no_content());
    };
    let start = pins::instant(raw)?;
    let utc = start.date_naive();
    if utc <= NaiveDate::from_ymd_opt(1940, 1, 1).unwrap() || utc.year() > 9999 {
        return Ok(no_content());
    }
    let today = Utc::now().date_naive();
    let delta = (utc - today).num_days();
    let local_date = |offset: i64| {
        if v["allDay"] == true {
            utc
        } else {
            (start + Duration::seconds(offset.clamp(-86400, 86400))).date_naive()
        }
    };
    if delta > 15 {
        let date = local_date(((b / 15. + 0.5).floor() as i64) * 3600);
        let year = today.year();
        let data = stream::iter(year - 5..year)
            .map(|y| {
                let center = date
                    .with_year(y)
                    .or_else(|| NaiveDate::from_ymd_opt(y, 2, 28))
                    .unwrap();
                meteo(interval(request(ARCHIVE, a, b, false), center, 3), MONTH)
            })
            .buffered(3)
            .try_collect::<Vec<_>>()
            .await?;
        return Ok(typical(&data, date, year)
            .map(|v| reply(v, "public, max-age=3600"))
            .unwrap_or_else(no_content));
    }
    let (url, ttl) = if delta < -91 {
        (ARCHIVE, MONTH)
    } else {
        (FORECAST, 900)
    };
    let data = meteo(interval(request(url, a, b, delta >= 0), utc, 1), ttl).await?;
    let date = local_date(data["utc_offset_seconds"].as_i64().unwrap_or_default()).to_string();
    let Some(i) = data["daily"]["time"]
        .as_array()
        .and_then(|t| t.iter().position(|s| s == &date))
    else {
        return Ok(no_content());
    };
    let row = day(&data, i, if delta >= 0 { "forecast" } else { "observed" });
    if row["temperatureMax"].is_null() {
        return Ok(no_content());
    }
    Ok(reply(
        row,
        if delta >= 0 {
            "public, max-age=900"
        } else {
            "public, max-age=3600"
        },
    ))
}
static REVERSE: tokio::sync::Mutex<Option<tokio::time::Instant>> =
    tokio::sync::Mutex::const_new(None);
async fn reverse(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    actor(&app, &h, false).await?;
    let (a, b) = coordinates(&q).ok_or(BAD)?;
    let url = builder(
        "https://nominatim.openstreetmap.org/reverse",
        &[
            ("format", "jsonv2"),
            ("addressdetails", "1"),
            ("zoom", "10"),
            ("accept-language", lang(&q)),
            ("lat", &a.to_string()),
            ("lon", &b.to_string()),
        ],
    );
    // Respect the provider's one request per second limit across all viewers.
    let mut permit = REVERSE.try_lock().map_err(|_| S::TOO_MANY_REQUESTS)?;
    if let Some(time) = *permit {
        tokio::time::sleep_until(time).await
    }
    *permit = Some(tokio::time::Instant::now() + std::time::Duration::from_secs(1));
    let name = external::json(url.as_str(), MONTH).await.and_then(|v| {
        let address = &v["address"];
        let first = |keys: &[&str]| keys.iter().find_map(|k| address[k].as_str());
        let town = first(&[
            "city",
            "town",
            "village",
            "municipality",
            "suburb",
            "county",
        ])
        .or_else(|| v["name"].as_str())
        .unwrap_or_default();
        let region = first(&["state", "region", "province"]).unwrap_or_default();
        let s = join(&[
            town,
            region,
            address["country"].as_str().unwrap_or_default(),
        ]);
        (!s.is_empty()).then(|| s.chars().take(200).collect::<String>())
    });
    Ok(private(json!({"latitude":a,"longitude":b,"name":name})))
}
fn suggestion(feature: &V) -> Option<(V, String)> {
    let p = &feature["properties"];
    let get = |k: &str| p[k].as_str().unwrap_or_default();
    let c = &feature["geometry"]["coordinates"];
    let (x, y) = (c[0].as_f64()?, c[1].as_f64()?);
    if !valid(y, x) {
        return None;
    }
    let name = get("name");
    let kind = match get("type") {
        _ if get("osm_key") == "place" && get("osm_value") == "postcode" => "postcode",
        "country" => "country",
        "state" => "region",
        "city" => "city",
        "county" => "county",
        "locality" | "district" => "neighborhood",
        "street" => "street",
        _ if !name.is_empty() && !matches!(get("osm_key"), "building" | "place") => "place",
        _ => "address",
    };
    let country = get("country");
    let state = get("state");
    let town = ["city", "locality", "county"]
        .into_iter()
        .find_map(|s| p[s].as_str())
        .unwrap_or_default();
    let district = get("district");
    let postal = format!("{} {}", state, get("postcode"));
    let street = format!("{} {}", get("housenumber"), get("street"));
    let fallback = |alt| if name.is_empty() { alt } else { name };
    let (label, detail, area) = match kind {
        "country" => (
            fallback(country),
            String::new(),
            fallback(country).to_owned(),
        ),
        "region" => (name, country.to_owned(), join(&[name, country])),
        "county" | "city" => (name, join(&[state, country]), join(&[name, state, country])),
        "neighborhood" => (
            name,
            join(&[get("city"), postal.trim(), country]),
            join(&[name, get("city"), postal.trim(), country]),
        ),
        "postcode" => {
            let label = fallback(get("postcode"));
            (
                label,
                join(&[district, town, state, country]),
                join(&[town, format!("{state} {label}").trim(), country]),
            )
        }
        _ => {
            let label = match kind {
                "street" => fallback(get("street")),
                "place" => name,
                _ if street.trim().is_empty() => name,
                _ => street.trim(),
            };
            let area = join(&[district, town, postal.trim(), country]);
            (
                label,
                if kind == "place" {
                    join(&[street.trim(), &area])
                } else {
                    area.clone()
                },
                area,
            )
        }
    };
    if label.is_empty() || area.is_empty() {
        return None;
    }
    Some((
        json!({"kind":kind,"label":label,"detail":detail,"name":area.chars().take(200).collect::<String>(),"latitude":round(y),"longitude":round(x)}),
        country.to_owned(),
    ))
}
async fn photon(url: url::Url) -> Vec<(V, String)> {
    external::json(url.as_str(), 604800)
        .await
        .unwrap_or_default()["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(suggestion)
        .collect()
}
async fn autocomplete(
    State(app): State<App>,
    h: HeaderMap,
    Query(q): Query<Params>,
) -> Result<Response> {
    actor(&app, &h, false).await?;
    let query = term(&q);
    if query.encode_utf16().count() < 2 {
        return Ok(private(json!([])));
    }
    let language = match lang(&q) {
        "en" | "de" | "fr" => lang(&q),
        _ => "default",
    };
    let make = |limit: &str| {
        builder(
            "https://photon.komoot.io/api/",
            &[("q", &query), ("limit", limit), ("lang", language)],
        )
    };
    let mut near = make("8");
    let mut wide = make("4");
    let bias = coordinates(&q);
    if let Some((a, b)) = bias {
        near.query_pairs_mut()
            .append_pair("lat", &format!("{a:.1}"))
            .append_pair("lon", &format!("{b:.1}"));
    }
    for layer in ["city", "county", "state", "country"] {
        wide.query_pairs_mut().append_pair("layer", layer);
    }
    let (near, wide) = tokio::join!(photon(near), photon(wide));
    let home = bias
        .and_then(|_| near.first())
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let (mut areas, mut rest): (Vec<_>, Vec<_>) = near
        .into_iter()
        .partition(|(v, _)| !matches!(v["kind"].as_str(), Some("address" | "street" | "place")));
    areas.extend(wide.into_iter().filter(|(v, c)| {
        home.is_empty() || c == &home || v["kind"] == "country" || v["kind"] == "region"
    }));
    if query
        .split_once(' ')
        .is_some_and(|(n, _)| n.parse::<usize>().is_ok())
    {
        rest.sort_by_key(|(v, _)| v["kind"] != "address")
    }
    let mut seen = HashSet::new();
    let places = areas
        .into_iter()
        .chain(rest)
        .map(|(v, _)| v)
        .filter(|v| seen.insert((v["label"].to_string(), v["detail"].to_string())))
        .take(8)
        .collect();
    Ok(private(V::Array(places)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forwarded_country_requires_explicit_proxy() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            "1.1.1.1, 192.0.2.7, 10.0.0.2".parse().unwrap(),
        );
        let peer = "10.0.0.1".parse().unwrap();
        assert_eq!(client_ip(peer, &h, &[]), peer);
        assert_eq!(
            client_ip(peer, &h, &[peer, "10.0.0.2".parse().unwrap()]).to_string(),
            "192.0.2.7"
        );
    }
    #[test]
    fn location_rounding() {
        assert_eq!(language_country("fr, en-GB;q=0.8").as_deref(), Some("GB"));
        assert!(language_country("zh-Hant").is_none());
        let (place,_)=suggestion(&json!({"properties":{"type":"city","name":"Paris","country":"France"},"geometry":{"coordinates":[2.3522,48.8566]}})).unwrap();
        assert_eq!(place["latitude"], 48.86);
        assert_eq!(place["name"], "Paris, France");
    }
    #[test]
    fn rain_probability_ignores_missing_days() {
        let data = json!({"timezone":"UTC","daily":{"time":["a","b","c"],"temperature_2m_max":[23,25,null],"precipitation_sum":[0.5,1,1]}});
        let row = typical(&[data], NaiveDate::from_ymd_opt(2026, 5, 1).unwrap(), 2026).unwrap();
        assert_eq!(row["precipitationProbability"], 50);
        assert_eq!(row["temperatureMax"], 24.);
        assert!(row["temperatureMin"].is_null())
    }
}
