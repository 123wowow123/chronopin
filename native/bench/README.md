# Timeline scaling benchmark

For the comparison of the pre-migration Next.js application and the Rust release, see the [migration benchmark](MIGRATION.md).

For the sustained test with cached fragments, signed-in traffic, threads, media references, tags and search, see the [mixed workload](MIXED.md).

In the Rust checkout, run `make image` and build the database image with `docker build -t chronopin-postgis:17 Docker/postgis`. Then run `make benchmark`. This measures the optimized binaries extracted from chronopin-native:local and records the image ID and binary hashes. Set CHRONOPIN_IMAGE to use a specific image ID. The run needs several GiB of free temporary disk space. Stop other builds or CPU-heavy work before comparing timings.

To measure a separate Cargo build instead, unset CHRONOPIN_IMAGE and run `sh native/bench/run.sh` from the repository. Docker needs `alpine`, `rust:alpine`, `chronopin-postgis:17`, several GiB of temporary disk space and the Linux musl release binaries `target/release/{chronopin,jobs}` in the Docker volume `cp-native-build` (override with `CARGO_VOLUME`). Build both binaries first. The runner copies them from a read-only mount and prints their hashes. It compiles the client separately with rustc.

The runner starts a private network, a disposable PostGIS database and the real Rust HTTP server. It publishes no ports and ignores the host database URL. The exit trap deletes these resources. The database uses 3 CPUs, 1800 MiB RAM, 256 MiB shared buffers and disabled JIT, fsync and full-page writes. The web server has 2 CPUs, 384 MiB RAM and a pool of 24 connections. The Rust client has 2 CPUs and 256 MiB RAM.

## Workload

After schema migration, a separate schema shadows Pin and PinBaseCache with unlogged tables. Pin contains only the timeline fields, with indexes on id, date plus id, and non-null parent ids. PinBaseCache copies the migrated column layout with one card per pin and an id index. Each pin has an 80-character description and one of 20 ids at the same second. Each stage appends data, runs ANALYZE and prints combined table and index storage. The server stays up across stages.

The client sends HTTP/1.1 requests to `/api/main` with a deterministic spread of forward date and id cursors. It checks HTTP 200, queryCount 25 and all 25 expected titles on every response. Each stage starts with a 25-client warmup, followed by 100 serial requests and two bursts each of 100, 500 and 1,000 concurrent clients. Each client opens one connection per wave. The timer starts after all TCP connections open, just before the first request is sent, and records each completion at EOF. Percentiles use nearest rank across all waves at that concurrency. Throughput divides successful requests by total timed wave duration. Time includes local networking, dispatch, polling and queuing. It excludes connection setup and validation.

## Interpretation

These are short bursts on a shared Docker host with warmed connections to PostgreSQL. The benchmark exercises real SQL, Rust response assembly and HTTP with Redis disabled. Synthetic pins have no media, tags, confidence scores, thread relatives or personalized activity. There is no TLS, browser rendering, reverse proxy, compression, geospatial filtering, write traffic or sustained soak. Empty related tables, simplified indexes and physical date ordering favor fast reads. Storage cache state and competing activity can vary between stages. Treat the numbers as measurements of this specific read path. Production capacity and migration speedup require representative data and a matched baseline.

## Release image from 80581b9

The [initial run](release-80581b9.txt) passed all 9,975 validation checks on PostgreSQL 17.12 and Linux ARM64. Redis was disabled. The last stage immediately followed the bulk load. Its p95 was higher than the older 4713f69 result taken separately on PostgreSQL 17.11. A single run on a shared workstation cannot isolate a code change from cache state, maintenance or host load.

| Synthetic pins | 1 client median | 1 client p95 | 1,000 clients, requests/s | 1,000 clients p95 | 1,000 clients p99 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100,000 | 2.14 ms | 2.60 ms | 2,209.08 | 433.43 ms | 461.83 ms |
| 1,000,000 | 1.92 ms | 2.57 ms | 2,033.17 | 471.52 ms | 500.34 ms |
| 10,000,000 | 2.95 ms | 4.46 ms | 1,551.95 | 613.69 ms | 662.62 ms |

The [Chrome exercise](browser-80581b9.json) on the release image used 751 regular pins and another 121 on a dense test day. It recorded zero page errors. The frame interval p95 was 16.7 ms. The same-day prepend test measured less than half a CSS pixel of vertical drift at both viewport widths.

### Same-database comparison at ten million pins

In the [second run and matched comparison](paired-80581b9.txt), the first 1,000-client waves immediately following the load reached 1,944.87 requests/s at 496.27 ms p95. After VACUUM ANALYZE, the runner restarted the application for each of eight samples on the same database and used the same warmup, limits, client and sequence of cursors. Each image ran four times in a balanced order. All 36,575 responses passed, including the initial scaling stages, warmups and alternating samples.

| 1,000 clients | Median requests/s | Median of run p95s | Range of run p95s |
| --- | ---: | ---: | ---: |
| Previous 4713f69 | 2,364.43 | 403.50 ms | 396.92–513.15 ms |
| Updated 80581b9 | 2,332.93 | 408.81 ms | 399.93–416.30 ms |

The updated image recorded 1.3% lower median throughput and 1.3% higher median p95. The ranges overlap. These short samples show no clear improvement on the uncached JSON path. The HTML and cache improvements are measured by the [separate mixed test](MIXED.md). Reproduce the paired run with `CHRONOPIN_COMPARE_IMAGE=chronopin-native:before-eight make benchmark` after tagging the previous image with that local name. The result includes the SHA-256 hashes of both binaries.

## Release image from 4713f69

[Raw results](release-4713f69.txt) include the container and executable hashes. The release ran on Linux ARM64 with PostgreSQL 17.11 and Redis disabled. All 9,975 responses passed status, count and title checks, including 75 warmup requests. The 1,000-client test uses two waves per dataset. A higher request rate indicates more throughput. Smaller latency numbers indicate faster responses.

| Synthetic pins | 1 client median | 1 client p95 | 1,000 clients, requests/s | 1,000 clients p95 | 1,000 clients p99 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100,000 | 1.73 ms | 2.29 ms | 2,505.85 | 381.01 ms | 397.03 ms |
| 1,000,000 | 1.64 ms | 1.83 ms | 2,430.66 | 387.64 ms | 407.37 ms |
| 10,000,000 | 2.32 ms | 4.58 ms | 2,028.47 | 474.40 ms | 511.29 ms |

The [browser exercise](browser-4713f69.json) used the same release image and 751 synthetic pins. The initial page had 30 anchors. After scrolling there were 230 anchors and 42 mounted articles. At the wide viewport those counts were 255 and 44. The frame interval p95 was 16.7 ms. No sampled interval exceeded 33 ms. The browser driver recorded no page errors. This is a short local test with external page requests blocked.

## Release image from 4ef6e56

The [raw run](release-4ef6e56.txt) identifies the Linux ARM64 image and the two executable hashes. This run used the application code from `perf/rust-only` revision `4ef6e56` and the image benchmark runner from `8bb9551`. No other Chronopin builds were running during timing. All 9,975 HTTP responses returned the expected page size and pin titles.

| Synthetic pins | 1 client median | 1 client p95 | 1,000 clients, requests/s | 1,000 clients p95 | 1,000 clients p99 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100,000 | 1.68 ms | 2.34 ms | 2,541 | 377.65 ms | 393.96 ms |
| 1,000,000 | 1.65 ms | 1.90 ms | 2,558 | 377.94 ms | 397.44 ms |
| 10,000,000 | 1.91 ms | 2.31 ms | 1,951 | 493.21 ms | 525.14 ms |

This measures timeline JSON reads using open connections, synthetic data and Redis disabled. It does not measure complete page loads, unrelated workflows, cold TLS handshakes or sustained production traffic. At 10 million rows the slowest 5% of requests at 1,000 clients took about half a second or longer. That tail latency matters when choosing a production concurrency limit. See the [earlier paired comparison](comparison.md) for the measurements taken against the Node.js baseline.

## Recorded run

[Raw output](results.txt) includes the Linux ARM64 PostgreSQL version and release hashes. All 9,975 responses passed validation, including 75 warmups. Latencies below are p95 in milliseconds. The last column is throughput for the two 1,000-client bursts.

| Pins | Serial | 100 clients | 500 clients | 1,000 clients | Requests/s |
|---:|---:|---:|---:|---:|---:|
| 100,000 | 3.82 | 67.11 | 332.73 | 538.83 | 1,787.81 |
| 1,000,000 | 2.24 | 41.47 | 222.63 | 470.47 | 1,869.13 |
| 10,000,000 | 2.58 | 49.23 | 242.07 | 492.48 | 1,929.81 |


## Release rerun on 29 December 2026

The executable came from the Rust source in `5a505d0`. Subsequent changes to CLI, routes and account handling need their own measurements. This run includes the viewer-block predicate and the synthetic user ID column required by it. It ran alongside compilation on a shared Apple Silicon Docker host. PostgreSQL 17.11 had three CPUs and 1800 MiB. The web service had two CPUs and 384 MiB. Redis was disabled.

All 9,975 responses passed status, count and expected-title checks. Each row with multiple clients measures a burst over already connected sockets. The one-client row measures 100 requests. Readers should include connection setup and network latency when estimating browser experience. These figures cover only the timeline API.

| Pins | Clients | Requests | Requests/s | Median ms | p95 ms | p99 ms |
|---:|---:|---:|---:|---:|---:|---:|
| 100,000 | 25 | 25 | 628.20 | 37.44 | 39.80 | 39.80 |
| 100,000 | 1 | 100 | 502.76 | 1.92 | 2.57 | 2.97 |
| 100,000 | 100 | 200 | 2157.38 | 30.38 | 45.06 | 46.25 |
| 100,000 | 500 | 1000 | 2107.13 | 132.46 | 230.97 | 255.33 |
| 100,000 | 1000 | 2000 | 2311.35 | 209.65 | 433.42 | 475.22 |
| 1,000,000 | 25 | 25 | 1427.49 | 16.84 | 17.51 | 17.51 |
| 1,000,000 | 1 | 100 | 532.73 | 1.91 | 2.13 | 2.18 |
| 1,000,000 | 100 | 200 | 2118.55 | 33.53 | 45.89 | 48.29 |
| 1,000,000 | 500 | 1000 | 2277.79 | 122.12 | 212.70 | 230.64 |
| 1,000,000 | 1000 | 2000 | 2423.09 | 210.55 | 398.33 | 419.18 |
| 10,000,000 | 25 | 25 | 96.74 | 233.61 | 256.74 | 258.42 |
| 10,000,000 | 1 | 100 | 307.59 | 2.63 | 4.72 | 14.15 |
| 10,000,000 | 100 | 200 | 1995.15 | 28.13 | 51.01 | 51.22 |
| 10,000,000 | 500 | 1000 | 1076.91 | 241.79 | 578.20 | 596.94 |
| 10,000,000 | 1000 | 2000 | 1651.04 | 327.75 | 599.96 | 640.41 |

## Container release from 25f11df

The 29 December 2026 repeat used both executables extracted from the Rust-only application image `sha256:c0e9882925139790a2bbc7f7bb5ff4a423d109d201ba7a88028b6709b6348dad`. [Output including executable hashes](release-25f11df.txt) omits individual migration filenames. All 9,975 responses passed content checks. Redis was off. Another build ran during part of the test on the shared Docker host. These figures describe short bursts and include resource contention. Compare the 10 million pin single-client median of 2.73 ms with the 54.49 ms p95 in this run. Additional job ports and tests were added after this release.

| Pins | Clients | Requests | Requests/s | Median ms | p95 ms | p99 ms |
|---:|---:|---:|---:|---:|---:|---:|
| 100,000 | 25 | 25 | 360.45 | 64.42 | 69.15 | 69.36 |
| 100,000 | 1 | 100 | 446.69 | 2.15 | 2.98 | 3.57 |
| 100,000 | 100 | 200 | 1960.18 | 33.53 | 51.42 | 53.45 |
| 100,000 | 500 | 1000 | 2207.23 | 126.11 | 221.89 | 233.03 |
| 100,000 | 1000 | 2000 | 2258.31 | 224.61 | 425.71 | 455.48 |
| 1,000,000 | 25 | 25 | 1431.83 | 15.43 | 16.29 | 17.46 |
| 1,000,000 | 1 | 100 | 597.25 | 1.74 | 1.78 | 1.92 |
| 1,000,000 | 100 | 200 | 2188.62 | 31.38 | 44.41 | 46.67 |
| 1,000,000 | 500 | 1000 | 2312.62 | 112.93 | 209.51 | 215.17 |
| 1,000,000 | 1000 | 2000 | 2350.28 | 222.71 | 404.04 | 424.38 |
| 10,000,000 | 25 | 25 | 128.71 | 189.08 | 194.03 | 194.23 |
| 10,000,000 | 1 | 100 | 103.69 | 2.73 | 54.49 | 106.98 |
| 10,000,000 | 100 | 200 | 2078.77 | 27.81 | 47.07 | 51.16 |
| 10,000,000 | 500 | 1000 | 2158.38 | 119.01 | 218.95 | 236.88 |
| 10,000,000 | 1000 | 2000 | 1989.89 | 249.64 | 484.03 | 499.84 |

## Browser benchmark

Run `make browser` after building the PostGIS and application images. This required CI test needs a local Rust toolchain on macOS or Linux and a Chrome or Chromium executable. Set CHROME if the executable is outside the default location. It starts a disposable database and a fresh headless browser profile, with the web service on a temporary loopback port. The timeline benchmark restricts requests to local reads. Separate tests use disposable accounts and local media. The fixture inserts 751 pins, six hours apart, and clears the disposable Redis cache.

The Rust driver in tests/browser.rs uses the Chrome DevTools pipe directly. It records the starting and scrolled DOM sizes, loads eight more groups of dates, measures 120 animation frames while scrolling back, collects JavaScript heap usage, returns to the first card and checks desktop and mobile layouts. Browser timing varies with hardware, display emulation and competing builds.

To compare two already-running local servers with the same populated database, use `CHRONOPIN_BENCH_PORTS=13701,13704 cargo test --manifest-path native/Cargo.toml --locked --test browser timeline_browser -- --ignored --nocapture`. The driver checks the order and membership of every card in the layout at the end of the eight scrolls.

On the [same release image](browser-4ef6e56.json), the test found 30 initial anchors and 255 after scrolling. There were 42 mounted articles after scrolling. The 95th percentile frame interval was 16.7 ms and no interval exceeded 33.34 ms. Desktop and mobile visibility checks passed with no uncaught page errors. This is a single headless sample. The exact number of loaded anchors depends on when background prefetch completes.
