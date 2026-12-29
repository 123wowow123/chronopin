# Mixed timeline benchmark

## Local results

With 24 connections, the [updated image](mixed-80581b9.txt) served 4,037 requests per second compared with 1,627 on the [previous image](mixed-4713f69.txt). Across the mixed workload p95 latency fell from 51.37 to 25.66 ms. These are single 30-second runs on Linux ARM64 with PostgreSQL 17.12 and Redis. The baseline log includes a refused readiness probe during startup. The probe then succeeded before any timed request.

| Image | Pool limit | Validated requests | Requests/s | p50 ms | p95 ms | p99 ms | Mean reused checkout ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4713f69 | 24 | 48,835 | 1,626.50 | 28.046 | 51.366 | 68.379 | Unavailable |
| 80581b9 | 24 | 121,141 | 4,036.65 | 9.452 | 25.657 | 33.184 | 0.614 |
| 80581b9 | 8 | 110,713 | 3,687.25 | 3.533 | 38.094 | 45.930 | 13.679 |
| 80581b9 | 16 | 121,361 | 4,042.77 | 7.411 | 28.255 | 33.203 | 5.052 |
| 80581b9 | 32 | 124,081 | 4,134.27 | 9.427 | 24.772 | 31.432 | 0.063 |

The updated server recorded zero checkout errors and zero timeouts across all four runs. A pool of 32 gave the highest observed throughput. It gained 2.4% over 24 while reserving capacity for eight more connections per replica. The default remains 24. Test 32 if the database has room for both primary and standby and repeated measurements show meaningful contention.

At 24 connections the median first pass fell from 4.605 to 2.403 ms. Median repeat latency fell from 3.689 to 0.272 ms. All 64 repeat requests hit Redis on the updated image. Of 60,563 guest fragments during the sustained phase, 37,808 were direct hits, 22,723 shared a concurrent request and 32 were misses. The JSON hit rate also increased from 59.75% to 83.49%, so the total improvement includes changes in cache reuse as well as SQL work.

| Request group | Previous p95 ms | Updated p95 ms |
| --- | ---: | ---: |
| Guest fragment | 43.137 | 12.813 |
| Signed-in fragment | 59.695 | 29.658 |
| JSON timeline | 49.451 | 29.980 |
| Search | 48.396 | 19.686 |

## Reproduction

Run `make benchmark-mixed` from the project root after building the release image and the PostGIS test image. The harness creates a new internal Docker network, a dedicated PostgreSQL database and Redis instance, a fixture user and a temporary client volume. It publishes no ports. Cleanup removes only those resources.

```sh
CHRONOPIN_IMAGE=chronopin-native:local CLIENTS=48 SECONDS_PER_RUN=30 POOL_SIZES="8 16 24" make benchmark-mixed
```

The load generator uses Rust and the standard library. It runs on a separate container with a two-CPU limit, as does the application. PostgreSQL has a three-CPU limit. Containers share a Docker host. Each HTTP request opens a fresh TCP connection. Latency includes connection setup, request processing and response transfer. Throughput additionally includes validation time. An unexpected status, missing media reference, wrong fragment length, incorrect first or last pin, missing thread score, or signed request served from a shared fragment cache fails the run.

## Dataset and workload

Each image applies its migrations and creates the same synthetic relationships through the normal table triggers. There are 2,048 dated pins, 256 eight-pin threads, 2,048 tags, 1,024 thumbnail references, confidence scores and 409 favorites for one signed-in reader. The client validates that the session resolves to the test account before timing.

Each pool size gets a new web process and an empty Redis cache. The PostgreSQL service remains running. The first pass requests 64 distinct anonymous cursors serially. The repeat pass requests those cursors again. The first pass measures cold Redis keys with potentially warm database and filesystem caches.

The sustained phase starts 48 clients together by default. Each sends another request when its previous response is validated. The clients rotate through the following proportions, starting at different positions.

| Share | Request |
| ---: | --- |
| 50% | Anonymous HTML fragments using 16 frequently repeated cursors |
| 20% | Signed-in HTML fragments spread across 2,000 possible cursors |
| 20% | Anonymous JSON timeline reads spread across 2,000 possible cursors |
| 10% | Anonymous search for a common word, limited to 25 results |

The 16 frequently requested fragments have already been visited in the serial passes. A 30-second run includes cache expiry. JSON endpoint hit rates vary with throughput and expiry. The output counts fragment and JSON hits, misses, coalesced responses and bypasses or missing headers separately. The comparison measures the combined behavior of the two builds with their normal caches.

Pool telemetry covers the lifetime of the process, including setup and warmup. The three-second snapshots log the total elapsed time for reused checkouts in microseconds. For an overall mean, divide the sum of reuse_wait_us by the sum of reused. Each reuse_wait_p95_upper_us bounds the 95th percentile for that interval only. No whole-run percentile can be calculated from those bounds alone.

This is a local read workload. It omits public networking, TLS, proxying, downloading media, browser rendering, mixed writes, authentication traffic during the timed phase and large real-world thread distributions. The separate [scale test](README.md) measures a sparse, uncached JSON path with up to ten million pins. Neither test estimates production capacity.
