# Local comparison with the Next.js reference

These results cover a local development database with about 22,500 pins on one machine. The reference is the production Next.js build from 6765693 with the optional Rust cache service disabled. The Rust app is a Linux release binary in Docker with direct Redis access. Both use the same local PostgreSQL service. The workloads alternate request order and time the full HTTP response from a Docker client. Host and container network paths differ. These numbers are observations of the two configurations, not intrinsic language speedups.

## Procedure

The Rust test at tests/compare.rs warms both servers, requests 20 homepages each, then exercises 30 unique date and ID cursors each for /api/main and /api/pins. It repeats each Rust request, requiring MISS followed by HIT. It checks the full parsed JSON, Link after origin normalization, and X-Range-Count against Next. Safe integral JSON floats and integers compare equally. Twelve more requests include favorite, geographic, date, Spanish, reverse pagination and individual pin examples. The two runs reuse the same dataset. A 30-sample p95 is sensitive to a few requests. No production throughput inference follows from the measured latencies.

To reproduce from the full checkout, run the reference on port 13701 and the Rust release on port 13704 with the same database snapshot. Set SITE_URL to http://127.0.0.1:13704 for Rust and use the original reference URL configuration. Enable Redis on the Rust instance. The reference build requires the old Node toolchain. The Rust server and test client build independently. Docker Desktop must be able to reach the local ports through host.docker.internal. The fixed sample IDs must exist. Run after the isolated test build.

```sh
sh native/bench/cache.sh 13704
docker run --rm -v "$PWD/native:/app:ro" -v cp-native-build:/build -w /app \
  -e CARGO_TARGET_DIR=/build/target -e CARGO_HOME=/build/cargo rust:1.101-alpine \
  cargo test --release --locked --offline --test compare -- --ignored --nocapture
```

## Measurements

Each cell gives p50 / p95 in milliseconds. A miss requires a PostgreSQL query. A hit reuses the same anonymous result for up to 15 seconds. The reference column has no equivalent optional timeline cache enabled.

| Request | Run | Next.js | Rust miss | Rust hit |
| --- | ---: | ---: | ---: | ---: |
| /api/main | 1 | 13.91 / 20.31 | 10.43 / 12.40 | 1.04 / 1.69 |
| /api/main | 2 | 15.30 / 19.81 | 10.28 / 11.45 | 1.07 / 1.35 |
| /api/pins | 1 | 14.40 / 18.58 | 9.58 / 11.11 | 0.91 / 1.28 |
| /api/pins | 2 | 13.54 / 18.25 | 9.88 / 12.69 | 0.96 / 1.55 |
| Warm home | 1 | 1.73 / 2.18 | — | 0.98 / 1.43 |
| Warm home | 2 | 1.75 / 2.53 | — | 0.84 / 1.04 |

All compared response bodies and pagination metadata passed in both runs. The earlier release with PostgreSQL JIT enabled saw roughly 76–80 ms median timeline misses under concurrent development load. The Rust web connections now disable JIT. In a separate test after that change with other local builds running, median misses ranged from 12.66 to 13.61 ms. Local load affects both applications. The two final runs above were taken after the builds completed.

The homepage HTML measured 641,885 bytes for Next and 67,344 for Rust. A separate gzip level 6 pass measured 105,349 and 15,240 bytes. These figures exclude scripts, CSS, media and subsequent requests. Rust meets the 250 KB raw and 50 KB compressed document targets on this sample. The pages differ in content and functionality. The change cannot be attributed to the programming language alone. The Rust-rendered UI uses browser JavaScript for interactions. No separate Svelte build was tested.

See [browser observations](../PAGES.md) for a throttled mobile run and [scale results](README.md) for the synthetic benchmark. Those exercises used earlier Rust builds during migration. The scale test isolates the timeline and has no paired Node workload. It does not measure real users, sustained traffic, complex joins with fully populated relationships or worst-case database load.
