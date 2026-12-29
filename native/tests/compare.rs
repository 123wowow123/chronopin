// Both endpoints must point at the same local database snapshot. All calls are GETs.
use reqwest::Client;
use serde_json::Value;
use std::{collections::BTreeMap, time::Instant};
struct Sample {
    bytes: Vec<u8>,
    link: String,
    count: String,
    state: String,
    ms: f64,
}
async fn sample(client: &Client, port: u16, path: &str, zone: &str) -> Sample {
    let start = Instant::now();
    let res = client
        .get(format!("http://host.docker.internal:{port}{path}"))
        .header("cookie", format!("tz={zone}"))
        .header(
            "accept",
            if path == "/" {
                "text/html"
            } else {
                "application/json"
            },
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let h = res.headers().clone();
    let bytes = res.bytes().await.unwrap().to_vec();
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let header = |key: &str| {
        h.get(key)
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default()
    };
    let link = header("link")
        .replace("https://www.chronopin.com", "")
        .replace("http://127.0.0.1:13704", "");
    Sample {
        bytes,
        ms,
        link,
        count: header("x-range-count"),
        state: header("x-timeline-cache"),
    }
}
// PostgreSQL decimal values may serialize as 10.00 where JSON.stringify
// produces 10. Normalize only exact integers within JS's safe integer range.
fn normalize(v: &mut Value) {
    match v {
        Value::Object(map) => map.values_mut().for_each(normalize),
        Value::Array(items) => items.iter_mut().for_each(normalize),
        Value::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap();
            if f.fract() == 0. && f.abs() <= 9007199254740991.0 {
                *v = Value::from(f as i64)
            }
        }
        _ => {}
    }
}
fn equivalent(a: &Sample, b: &Sample, path: &str) {
    let parse = |v: &[u8]| {
        let mut body = serde_json::from_slice::<Value>(v).unwrap();
        normalize(&mut body);
        body
    };
    assert_eq!(a.link, b.link, "links {path}");
    assert_eq!(a.count, b.count, "count {path}");
    assert!(
        parse(&a.bytes) == parse(&b.bytes),
        "different JSON at {path}"
    );
}
#[tokio::test]
#[ignore = "requires local reference and Rust servers"]
async fn compare() {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let mut times: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut record = |name: String, s: &Sample| times.entry(name).or_default().push(s.ms);
    for port in [13701, 13704] {
        let home = sample(&client, port, "/", "UTC").await;
        println!("HTML {port} {} bytes", home.bytes.len());
        for endpoint in ["/api/main", "/api/pins"] {
            sample(&client, port, endpoint, "UTC").await;
        }
    }
    for i in 0..20 {
        for port in if i % 2 == 0 {
            [13701, 13704]
        } else {
            [13704, 13701]
        } {
            let home = sample(&client, port, "/", "UTC").await;
            record(format!("home {port}"), &home);
        }
    }
    let seed = chrono::Utc::now().timestamp_subsec_millis();
    for name in ["main", "pins"] {
        for i in 1..=30 {
            let path = format!(
                "/api/{name}?from_date_time=2026-12-{i:02}T12:00:00.{seed:03}Z&last_pin_id=1"
            );
            let original = sample(&client, 13701, &path, "UTC");
            let native = sample(&client, 13704, &path, "UTC");
            let (a, b) = if i % 2 == 0 {
                (original.await, native.await)
            } else {
                let b = native.await;
                (original.await, b)
            };
            let repeat = sample(&client, 13704, &path, "UTC").await;
            assert_eq!(b.state, "MISS");
            assert_eq!(repeat.state, "HIT");
            equivalent(&a, &b, &path);
            equivalent(&a, &repeat, &path);
            record(format!("{name} Node"), &a);
            record(format!("{name} Rust miss"), &b);
            record(format!("{name} Rust hit"), &repeat);
        }
    }
    for path in [
        "/api/main?hasFavorite=1",
        "/api/main?created_since=2026-12-15T00:00:00Z",
        "/api/main?around=2025-12-01T00:00:00Z",
        "/api/main?lang=es",
        "/api/main?near=34.05,-118.24&within=50km",
        "/api/pins?from_date_time=-2026-12-15T00:00:00.000Z&last_pin_id=1000",
        "/api/pins/4507",
        "/api/pins/1986",
        "/api/pins/19812",
        "/api/pins/21974",
        "/api/pins/3999",
        "/api/pins/1024",
    ] {
        let a = sample(&client, 13701, path, "America/Los_Angeles").await;
        let b = sample(&client, 13704, path, "America/Los_Angeles").await;
        equivalent(&a, &b, path);
    }
    for (key, mut v) in times {
        v.sort_by(f64::total_cmp);
        println!(
            "{} n={} p50={:.2}ms p95={:.2}ms",
            key,
            v.len(),
            v[(v.len() - 1) / 2],
            v[(95 * v.len()).div_ceil(100) - 1]
        );
    }
}
