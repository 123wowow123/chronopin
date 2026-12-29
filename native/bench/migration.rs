//! Paired HTTP/1.1 benchmark for two isolated release builds.
//! The companion script supplies the package's locked Cargo dependencies.
use axum::body::Bytes;
use flate2::{Compression, write::GzEncoder};
use reqwest::Client;
use serde_json::Value;
use std::{
    env,
    io::Write,
    sync::Arc,
    time::{Duration, Instant},
};

const HOSTS: [&str; 2] = ["next", "rust"];
const CLIENTS: usize = 24;
// A pair of five-second samples must finish inside the 15-second cache TTL.
const SAMPLE: Duration = Duration::from_secs(5);

struct Reply {
    body: Bytes,
    link: String,
    cache: String,
    ms: f64,
}

async fn get(http: &Client, host: &str, path: &str) -> Reply {
    let url = format!("http://{host}:3080{path}");
    let start = Instant::now();
    let response = http
        .get(&url)
        .header("cookie", "tz=UTC")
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
        .unwrap();
    assert_eq!(response.status(), 200, "{url}");
    let headers = response.headers().clone();
    let body = response.bytes().await.unwrap();
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let header = |name: &str| headers.get(name).map(|v| v.to_str().unwrap()).unwrap_or("");
    if path != "/" {
        assert_eq!(header("x-range-count"), "25", "{url}");
        assert!(!header("link").is_empty(), "{url}");
    }
    Reply {
        ms,
        body,
        link: header("link").into(),
        cache: header(if path == "/" {
            "x-home-cache"
        } else {
            "x-timeline-cache"
        })
        .into(),
    }
}

fn report(kind: &str, host: &str, round: usize, times: &mut [f64], elapsed: Option<Duration>) {
    times.sort_by(f64::total_cmp);
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    let rate = elapsed
        .map(|e| format!(" rps={:.2}", times.len() as f64 / e.as_secs_f64()))
        .unwrap_or_default();
    println!(
        "kind={kind} server={host} round={round} n={}{rate} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3}",
        times.len(),
        percentile(50),
        percentile(95),
        percentile(99)
    );
}

fn order(i: usize) -> [usize; 2] {
    if i % 2 == 0 { [0, 1] } else { [1, 0] }
}

// The expected response is captured separately per implementation. JSON field
// order can differ across builds, but the data and both pagination headers must match.
struct Page {
    path: String,
    expected: [Reply; 2],
}

fn check_cache(host: &str, reply: &Reply, cached: bool, first: bool) {
    let expected = match (cached, first, host) {
        (true, true, _) => "MISS",
        (true, false, _) => "HIT",
        (false, _, "rust") => "BYPASS",
        _ => "",
    };
    assert_eq!(reply.cache, expected, "unexpected cache status from {host}");
}

async fn pages(http: &Client, cached: bool, round: usize) -> Vec<Page> {
    let mut pages = Vec::new();
    let mut times: [[Vec<f64>; 2]; 2] = Default::default();
    for day in 1..=24 {
        for (endpoint, name) in ["main", "pins"].into_iter().enumerate() {
            let path = format!(
                "/api/{name}?from_date_time=2026-12-{day:02}T12:00:00.{round:03}Z&last_pin_id=1"
            );
            let [i, j] = order(day + round);
            let a = get(http, HOSTS[i], &path).await;
            let b = get(http, HOSTS[j], &path).await;
            let expected = if i == 0 { [a, b] } else { [b, a] };
            for (k, r) in expected.iter().enumerate() {
                check_cache(HOSTS[k], r, cached, true);
                times[endpoint][k].push(r.ms);
            }
            assert_eq!(expected[0].link, expected[1].link, "pagination {path}");
            let [a, b] = expected
                .each_ref()
                .map(|r| serde_json::from_slice::<Value>(&r.body).unwrap());
            assert_eq!(a["queryCount"], 25, "{path}");
            assert_eq!(a["queryCount"], b["queryCount"], "{path}");
            assert_eq!(a["dateTimes"], b["dateTimes"], "{path}");
            assert_eq!(a["pins"][0], b["pins"][0], "{path}");
            assert!(a == b, "JSON mismatch {path}");
            assert_eq!(a["pins"].as_array().unwrap().len(), 25);
            assert!(
                a["pins"][0]["title"]
                    .as_str()
                    .unwrap()
                    .starts_with("Migration fixture ")
            );
            pages.push(Page { path, expected });
        }
    }
    for (endpoint, name) in ["main", "pins"].into_iter().enumerate() {
        for (k, host) in HOSTS.iter().enumerate() {
            report(name, host, round, &mut times[endpoint][k], None);
        }
    }
    pages
}

async fn load(http: &Client, pages: Arc<Vec<Page>>, cached: bool, k: usize, round: usize) {
    let host = HOSTS[k];
    let barrier = Arc::new(tokio::sync::Barrier::new(CLIENTS + 1));
    let mut tasks = Vec::new();
    for worker in 0..CLIENTS {
        let http = http.clone();
        let pages = pages.clone();
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            let mut times = Vec::new();
            barrier.wait().await;
            let start = Instant::now();
            while start.elapsed() < SAMPLE {
                let page = &pages[(worker + times.len()) % pages.len()];
                let reply = get(&http, host, &page.path).await;
                check_cache(host, &reply, cached, false);
                let expected = &page.expected[k];
                assert!(
                    reply.body == expected.body && reply.link == expected.link,
                    "response changed on {host} {}",
                    page.path
                );
                times.push(reply.ms);
            }
            times
        }));
    }
    barrier.wait().await;
    let start = Instant::now();
    let mut times = Vec::new();
    for task in tasks {
        times.extend(task.await.unwrap());
    }
    report("load", host, round, &mut times, Some(start.elapsed()));
}

#[tokio::main(worker_threads = 3)]
async fn main() {
    let cached = match env::args().nth(1).as_deref() {
        Some("off") => false,
        Some("on") => true,
        _ => panic!("specify on or off"),
    };
    println!(
        "cache={cached} clients={CLIENTS} seconds={}",
        SAMPLE.as_secs()
    );
    let http = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .http1_only()
        .build()
        .unwrap();
    for host in HOSTS {
        for _ in 0..5 {
            for path in [
                "/",
                "/api/main?from_date_time=2026-12-15T10:00:00Z&last_pin_id=1",
                "/api/pins?from_date_time=2026-12-15T10:00:00Z&last_pin_id=1",
            ] {
                get(&http, host, path).await;
            }
        }
    }
    let mut home: [Vec<f64>; 2] = Default::default();
    let mut home_ids: [std::collections::BTreeSet<u32>; 2] = Default::default();
    for i in 0..50 {
        for k in order(i) {
            let r = get(&http, HOSTS[k], "/").await;
            let html = String::from_utf8_lossy(&r.body);
            assert!(html.contains("Migration fixture "));
            if k == 1 && cached {
                assert_eq!(r.cache, "HIT");
            }
            if i == 0 {
                home_ids[k].extend(html.split("Migration fixture ").skip(1).filter_map(|text| {
                    text.split(|c: char| !c.is_ascii_digit())
                        .next()?
                        .parse::<u32>()
                        .ok()
                }));
                // Compress one sample outside the measured request.
                let mut gzip = GzEncoder::new(Vec::new(), Compression::new(6));
                gzip.write_all(&r.body).unwrap();
                println!(
                    "html server={} bytes={} gzip_bytes={} distinct_titles={}",
                    HOSTS[k],
                    r.body.len(),
                    gzip.finish().unwrap().len(),
                    home_ids[k].len()
                );
            }
            home[k].push(r.ms);
        }
    }
    let common = home_ids[0].intersection(&home_ids[1]).count();
    assert!(common > 0, "homepages have no fixture titles in common");
    println!("shared_home_titles={common}");
    for (k, host) in HOSTS.iter().enumerate() {
        report("home", host, 0, &mut home[k], None);
    }
    for (i, servers) in [[0, 1], [1, 0], [1, 0], [0, 1]].into_iter().enumerate() {
        let round = i + 1;
        let pages = Arc::new(pages(&http, cached, round).await);
        for k in servers {
            load(&http, pages.clone(), cached, k, round).await;
        }
    }
}
