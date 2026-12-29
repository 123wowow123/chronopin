use std::{
    env,
    io::{ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

fn main() {
    let args = env::args().collect::<Vec<_>>();
    let addr = args[1].to_socket_addrs().unwrap().next().unwrap();
    let n: usize = args[2].parse().unwrap();
    let mut k = 0;
    println!("clients waves passed req/s p50_ms p95_ms p99_ms max_ms");
    for (clients, waves) in [(25, 1), (1, 100), (100, 2), (500, 2), (1000, 2)] {
        let mut elapsed = 0.;
        let mut lat = Vec::new();
        for _ in 0..waves {
            let mut sockets = (0..clients)
                .map(|_| {
                    k += 1;
                    // Match the twenty pins per UTC second in seed.sql.
                    let id = 1 + k * 73_856_093 % (n - 26);
                    let sec = id / 20;
                    let req = format!(
                        "GET /api/main?from_date_time=2026-01-{:02}T{:02}:{:02}:{:02}.000Z\
                         &last_pin_id={id} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                        1 + sec / 86400,
                        sec / 3600 % 24,
                        sec / 60 % 60,
                        sec % 60,
                        args[1]
                    );
                    let socket = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
                    (id, req, socket, Vec::<u8>::new(), None)
                })
                .collect::<Vec<_>>();
            let start = Instant::now();
            for (_, req, s, _, _) in &mut sockets {
                s.write_all(req.as_bytes()).unwrap();
                s.set_nonblocking(true).unwrap();
            }
            let mut left = clients;
            let mut buf = [0u8; 32768];
            while left > 0 {
                assert!(
                    start.elapsed().as_secs() < 45,
                    "timeout with {left} outstanding"
                );
                let mut progress = false;
                for (_, _, s, b, end) in &mut sockets {
                    if end.is_some() {
                        continue;
                    }
                    match s.read(&mut buf) {
                        Ok(0) => {
                            *end = Some(start.elapsed().as_secs_f64() * 1000.);
                            left -= 1;
                        }
                        Ok(bytes) => b.extend_from_slice(&buf[..bytes]),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
                        Err(e) => panic!("{e}"),
                    }
                    progress = true;
                }
                if !progress {
                    std::thread::sleep(Duration::from_micros(100));
                }
            }
            elapsed += start.elapsed().as_secs_f64();
            for (id, _, _, b, end) in sockets {
                let body = String::from_utf8_lossy(&b);
                assert!(
                    body.starts_with("HTTP/1.1 200 ")
                        && body.contains("\"queryCount\":25")
                        && (id + 1..=id + 25)
                            .all(|i| body.contains(&format!("\"title\":\"Synthetic {i}\""))),
                    "unexpected response after cursor {id}: {} ... {}",
                    &body[..body.len().min(500)],
                    &body[body.len().saturating_sub(150)..]
                );
                lat.push(end.unwrap());
            }
        }
        lat.sort_by(f64::total_cmp);
        let p = |pct: usize| lat[(lat.len() * pct).div_ceil(100) - 1];
        println!(
            "{clients} {waves} {} {:.2} {:.2} {:.2} {:.2} {:.2}",
            lat.len(),
            lat.len() as f64 / elapsed,
            p(50),
            p(95),
            p(99),
            p(100)
        );
    }
}
