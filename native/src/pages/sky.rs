// A UTC day is read at noon. Never guess a natal Moon or ascendant when
// the birth time or time zone is missing. No birth data leaves the server.
use astro_engine_core::{Body, Context, calc, frames, time};
use chrono::{NaiveDate, NaiveTime, TimeZone};
use chrono_tz::Tz;
use serde_json::{Value, json};
const PLANETS: [(Body, &str, i32); 10] = [
    (Body::Sun, "Sun", 1),
    (Body::Mercury, "Mercury", 2),
    (Body::Venus, "Venus", 2),
    (Body::Mars, "Mars", 3),
    (Body::Jupiter, "Jupiter", 4),
    (Body::Saturn, "Saturn", 5),
    (Body::Uranus, "Uranus", 5),
    (Body::Neptune, "Neptune", 6),
    (Body::Pluto, "Pluto", 6),
    (Body::Moon, "Moon", 2),
];
const ASPECTS: [(&str, f64, f64); 5] = [
    ("conjunction", 0., 1.),
    ("sextile", 60., 0.5),
    ("square", 90., 1.),
    ("trine", 120., 1.),
    ("opposition", 180., 1.),
];
fn noon(day: NaiveDate) -> f64 {
    day.and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp() as f64 / 86400. + 2440587.5
}
fn instant(day: NaiveDate, birth: &Value) -> Option<f64> {
    let time = NaiveTime::parse_from_str(birth["time"].as_str()?, "%H:%M").ok()?;
    let zone = birth["timeZone"].as_str()?.parse::<Tz>().ok()?;
    let moment = zone.from_local_datetime(&day.and_time(time)).earliest()?;
    Some(moment.timestamp() as f64 / 86400. + 2440587.5)
}
fn rising(jd: f64, lat: f64, lon: f64) -> f64 {
    let ramc = (time::gast_deg(jd) + lon).to_radians();
    let eps = frames::mean_obliquity_deg(time::jd_tt_from_jd_ut(jd)).to_radians();
    ramc.cos()
        .atan2(-(ramc.sin() * eps.cos() + lat.to_radians().tan() * eps.sin()))
        .to_degrees()
        .rem_euclid(360.)
}
fn chart(jd: f64, moon: bool) -> Vec<(&'static str, i32, f64)> {
    let ctx = Context::default();
    PLANETS
        .into_iter()
        .take(if moon { 10 } else { 9 })
        .filter_map(|(planet, name, weight)| {
            calc(jd, planet, 0, &ctx).ok().map(|p| (name, weight, p[0]))
        })
        .collect()
}
pub fn transits(birthday: NaiveDate, birth: &Value, today: NaiveDate) -> (String, Vec<Value>) {
    let born = instant(birthday, birth);
    let mut natal = chart(born.unwrap_or_else(|| noon(birthday)), born.is_some());
    if let (Some(jd), Some(lat), Some(lon)) = (
        born,
        birth["latitude"].as_f64(),
        birth["longitude"].as_f64(),
    ) {
        natal.push(("Ascendant", 5, rising(jd, lat, lon)))
    }
    let mut matches = vec![];
    for (planet, weight, lon) in chart(noon(today), false) {
        for &(target, score, pos) in &natal {
            let delta = (lon - pos).abs().rem_euclid(360.);
            let sep = delta.min(360. - delta);
            for (aspect, angle, limit) in ASPECTS {
                let diff = (sep - angle).abs();
                if diff <= limit {
                    let orb = (diff * 100.).round() / 100.;
                    matches.push((
                        (weight + score) as f64 - orb * 4.,
                        format!("{planet} {aspect} {target}"),
                        json!({"planet":planet,"aspect":aspect,"natal":target,"orb":orb}),
                    ));
                }
            }
        }
    }
    matches.sort_by(|a, b| b.0.total_cmp(&a.0));
    matches.truncate(3);
    let mut keys = matches.iter().map(|r| r.1.as_str()).collect::<Vec<_>>();
    keys.sort_unstable();
    (keys.join("|"), matches.into_iter().map(|r| r.2).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midnight_and_day_only() {
        let d = "2000-01-01".parse().unwrap();
        assert_eq!(noon(d), 2451545.);
        assert_eq!(
            instant(d, &json!({"time":"04:00","timeZone":"America/Los_Angeles"})),
            Some(noon(d))
        );
        let positions = chart(noon(d), true);
        assert_eq!(positions.len(), 10);
        assert!((positions[0].2 - 280.37).abs() < 0.1);
        let (key, list) = transits(d, &Value::Null, d);
        assert_eq!(list.len(), 3);
        assert!(key.contains("Pluto conjunction Pluto"));
        assert!(key.contains("Neptune conjunction Neptune"));
    }
}
