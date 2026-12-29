# Timeline scaling benchmark

Run `sh native/bench/run.sh` from the repository. Docker needs `alpine`, `rust:alpine`, `chronopin-postgis:17`, several GiB of temporary disk space and the Linux musl release binaries `target/release/{chronopin,jobs}` in the Docker volume `cp-native-build` (override with `CARGO_VOLUME`). Build both binaries first. The runner copies them from a read-only mount and prints their hashes. It compiles the client separately with rustc.

The runner starts a private network, a disposable PostGIS database and the real Rust HTTP server. It publishes no ports and ignores the host database URL. The exit trap deletes these resources. The database uses 3 CPUs, 1800 MiB RAM, 256 MiB shared buffers and disabled JIT, fsync and full-page writes. The web server has 2 CPUs, 384 MiB RAM and a pool of 24 connections. The Rust client has 2 CPUs and 256 MiB RAM.

## Workload

After schema migration, a separate schema shadows Pin and PinBaseCache with unlogged tables. Pin contains only the timeline fields, with indexes on id, date plus id, and non-null parent ids. PinBaseCache copies the migrated column layout with one card per pin and an id index. Each pin has an 80-character description and one of 20 ids at the same second. Each stage appends data, runs ANALYZE and prints combined table and index storage. The server stays up across stages.

The client sends HTTP/1.1 requests to `/api/main` with a deterministic spread of forward date and id cursors. It checks HTTP 200, queryCount 25 and all 25 expected titles on every response. Each stage starts with a 25-client warmup, followed by 100 serial requests and two bursts each of 100, 500 and 1,000 concurrent clients. Each client opens one connection per wave. The timer starts after all TCP connections open, just before the first request is sent, and records each completion at EOF. Percentiles use nearest rank across all waves at that concurrency. Throughput divides successful requests by total timed wave duration. Time includes local networking, dispatch, polling and queuing. It excludes connection setup and validation.

## Interpretation

These are short bursts on a shared Docker host with warmed connections to PostgreSQL. The benchmark exercises real SQL, Rust response assembly and HTTP with Redis disabled. Synthetic pins have no media, tags, confidence scores, thread relatives or personalized activity. There is no TLS, browser rendering, reverse proxy, compression, geospatial filtering, write traffic or sustained soak. Empty related tables, simplified indexes and physical date ordering favor fast reads. Storage cache state and competing activity can vary between stages. Treat the numbers as measurements of this specific read path. Production capacity and migration speedup require representative data and a matched baseline.

## Recorded run

[Raw output](results.txt) includes the Linux ARM64 PostgreSQL version and release hashes. All 9,975 responses passed validation, including 75 warmups. Latencies below are p95 in milliseconds. The last column is throughput for the two 1,000-client bursts.

| Pins | Serial | 100 clients | 500 clients | 1,000 clients | Requests/s |
|---:|---:|---:|---:|---:|---:|
| 100,000 | 3.82 | 67.11 | 332.73 | 538.83 | 1,787.81 |
| 1,000,000 | 2.24 | 41.47 | 222.63 | 470.47 | 1,869.13 |
| 10,000,000 | 2.58 | 49.23 | 242.07 | 492.48 | 1,929.81 |
