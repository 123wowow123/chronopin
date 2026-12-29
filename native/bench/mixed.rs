//! A closed-loop HTTP/1.1 client. Uses the same validated workload on both builds.
use std::{
    env,
    io::{Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};
struct Client {
    addr: SocketAddr,
    token: String,
}
impl Client {
    fn fetch(&self, path: &str, signed: bool) -> (String, u64) {
        let cookie = if signed {
            format!("Cookie: token={}\r\n", self.token)
        } else {
            String::new()
        };
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: web:3080\r\n{cookie}Connection: close\r\n\r\n");
        let mut out = Vec::new();
        let start = Instant::now();
        let mut s = TcpStream::connect_timeout(&self.addr, Duration::from_secs(4)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        s.read_to_end(&mut out).unwrap();
        let micros = start.elapsed().as_micros() as u64;
        assert!(
            out.starts_with(b"HTTP/1.1 200 "),
            "failed {path}: {:?}",
            String::from_utf8_lossy(&out[..out.len().min(16)])
        );
        (String::from_utf8(out).unwrap(), micros)
    }
    fn request(&self, kind: usize, id: usize) -> (u64, usize) {
        let signed = kind == 1;
        let endpoint = if kind == 2 {
            "api/main"
        } else {
            "timeline-fragment"
        };
        let path = if kind == 3 {
            "/api/search?q=timeline&sort=date".into()
        } else {
            format!(
                "/{endpoint}?from_date_time=2026-01-{:02}T{:02}:{:02}:00.000Z&last_pin_id={id}",
                1 + id / 1440,
                id / 60 % 24,
                id % 60
            )
        };
        let (out, us) = self.fetch(&path, signed);
        let (headers, body) = out.split_once("\r\n\r\n").unwrap();
        if kind < 2 {
            assert_eq!(body.matches("data-start=").count(), 25, "cursor {id}");
            assert!(
                body.contains(&format!("id=\"pin-{}\"", id + 1))
                    && body.contains(&format!("id=\"pin-{}\"", id + 25))
            );
            assert!(body.contains(".jpg"), "missing thumbnail");
        } else {
            assert!(
                body.contains("\"queryCount\":25") && body.contains("Timeline fixture"),
                "empty {path}"
            );
            if kind == 2 {
                assert!(body.contains("threadConfidence"))
            }
        }
        let cache_header = if kind == 2 {
            "x-timeline-cache"
        } else {
            "x-fragment-cache"
        };
        let state = headers
            .lines()
            .find_map(|l| {
                l.split_once(": ")
                    .filter(|(h, _)| h.eq_ignore_ascii_case(cache_header))
            })
            .map(|(_, v)| v);
        if signed {
            assert!(matches!(state, None | Some("BYPASS")))
        }
        (
            us,
            match state {
                Some("HIT") => 1,
                Some("MISS") => 2,
                Some("COALESCED") => 3,
                _ => 0,
            },
        )
    }
}
fn report(label: &str, lat: &mut [u64]) {
    lat.sort_unstable();
    let p = |n: usize| lat[(lat.len() * n).div_ceil(100) - 1] as f64 / 1000.;
    println!(
        "{label} n={} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3}",
        lat.len(),
        p(50),
        p(95),
        p(99)
    );
}
fn main() {
    let seconds: u64 = env::var("SECONDS_PER_RUN").unwrap().parse().unwrap();
    let clients: usize = env::var("CLIENTS").unwrap().parse().unwrap();
    assert!((1..=600).contains(&seconds) && (1..=256).contains(&clients));
    let client = Client {
        addr: "web:3080".to_socket_addrs().unwrap().next().unwrap(),
        token: env::var("FIXTURE_TOKEN").unwrap(),
    };
    assert!(
        client
            .fetch("/api/users/me", true)
            .0
            .contains("reader@example.invalid")
    );
    for name in ["first-pass", "repeat"] {
        let mut lat = Vec::new();
        let mut cache = [0usize; 4];
        for i in 0..64 {
            let (us, state) = client.request(0, 1 + i * 25);
            lat.push(us);
            cache[state] += 1;
        }
        report(name, &mut lat);
        println!(
            "fragment bypass_or_absent={} hits={} misses={} coalesced={}",
            cache[0], cache[1], cache[2], cache[3]
        );
    }
    let client = Arc::new(client);
    let gate = Arc::new(Barrier::new(clients + 1));
    let mut threads = vec![];
    for worker in 0..clients {
        let (client, gate) = (client.clone(), gate.clone());
        threads.push(thread::spawn(move || {
            let mut times = vec![];
            gate.wait();
            let start = Instant::now();
            let mut k = worker;
            while start.elapsed() < Duration::from_secs(seconds) {
                // 50% repeated guest fragments, 20% signed fragments,
                // 20% public JSON timeline and 10% search.
                let kind = match k % 10 {
                    0..=4 => 0,
                    5 | 6 => 1,
                    7 | 8 => 2,
                    _ => 3,
                };
                let id = 1 + if kind == 0 {
                    (k / 10 + worker * 7) % 16 * 25
                } else {
                    (k * 43 + worker * 61) % 2000
                };
                let (us, state) = client.request(kind, id);
                times.push((us, kind, state));
                k += 1;
            }
            times
        }));
    }
    let start = Instant::now();
    gate.wait();
    let mut times = Vec::new();
    for t in threads {
        times.extend(t.join().unwrap());
    }
    let elapsed = start.elapsed().as_secs_f64();
    println!(
        "clients={clients} seconds={elapsed:.2} requests_per_second={:.2}",
        times.len() as f64 / elapsed
    );
    report("all", &mut times.iter().map(|t| t.0).collect::<Vec<_>>());
    for (kind, name) in ["guest", "signed", "api", "search"].iter().enumerate() {
        let mut lat = times
            .iter()
            .filter_map(|t| (t.1 == kind).then_some(t.0))
            .collect::<Vec<_>>();
        if !lat.is_empty() {
            report(name, &mut lat);
        }
    }
    for (i, name) in ["bypass_or_absent", "hit", "miss", "coalesced"]
        .iter()
        .enumerate()
    {
        for (label, kind) in [("guest", 0), ("api", 2)] {
            println!(
                "{label}_{name}={}",
                times.iter().filter(|t| t.1 == kind && t.2 == i).count()
            );
        }
    }
}
