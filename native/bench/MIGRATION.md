# Chronopin before and after the Rust migration

On the same local data, Rust served **2.70 times as many uncached timeline requests per second** as Next.js. The 95th percentile response time fell from 63.05 to 19.33 ms. With all requested pages in Redis, throughput rose by a factor of 16.36. That second figure applies to a small set of repeated public requests with a verified 100% hit rate.

The reference was Next.js 16.4.6 on Node.js 24.21.0 from `6765693`, immediately before the standalone Rust port. The Rust web server was the optimized build from `bc044d9`. The [measurement log](migration-bc044d9.txt) includes the container digests, executable hash and individual samples. It omits the schema file list.

## Timeline API under load

Each row shows the median of four five-second runs at 24 concurrent clients. Latency columns show medians of per-run percentiles. Every one of the 731,732 timed responses passed validation.

| Timeline cache | Server | Timed requests | Requests/s | p50 ms | p95 ms | p99 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Disabled | Next.js | 13,089 | 658 | 32.62 | 63.05 | 128.94 |
| Disabled | Rust | 35,318 | 1,776 | 12.90 | 19.33 | 23.71 |
| Warm | Next.js and cache service | 38,705 | 1,972 | 10.95 | 17.16 | 56.60 |
| Warm | Rust with direct Redis | 644,620 | 32,264 | 0.72 | 1.06 | 1.22 |

Uncached throughput ranged from 615 to 674 requests/s for Next.js and from 1,573 to 1,923 for Rust. Warm-cache throughput ranged from 1,690 to 2,097 for Next.js and from 31,923 to 32,438 for Rust. The cache comparison includes the extra HTTP hop and work performed by the reference cache service.

## Single requests and homepage

With timeline caching disabled, the median single-client response for `/api/main` fell from 4.52 to 2.30 ms. For `/api/pins` it fell from 4.25 to 2.22 ms. These figures summarize the four rounds of 24 paired requests per endpoint.

| Warm homepage | Next.js p50 | Rust p50 | Next.js p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: |
| Redis disabled | 1.443 ms | 3.298 ms | 2.633 ms | 3.796 ms |
| Redis enabled | 1.109 ms | 0.230 ms | 1.540 ms | 0.392 ms |

**Keep Redis enabled for the Rust homepage.** With Redis disabled, the Next.js in-process HTML cache made it faster in this test. With Redis enabled, Rust served all 50 measured homepage requests from cache.

The first warm Redis-enabled HTML sample measured 218,879 bytes for Next.js and 37,229 for Rust. Compressing those documents separately at gzip level 6 yielded 49,976 and 4,012 bytes. The two pages contained 42 and 36 distinct fixture titles respectively, with 36 shared. Their markup and content differ, so these sizes cannot establish equivalent browser rendering work or a language-only improvement.

## What was measured

Both production-mode servers ran on the same Linux ARM64 Docker host. Each web container had a two-CPU quota, 1 GiB of memory and a pool of 24 PostgreSQL connections. A separate Rust client and PostgreSQL 17.12 each had three CPUs. The test used a private network with no published ports, no production data and no application builds running during timing.

The [fixture](migration.sql) creates 24,000 dated pins with one publisher, one topic per pin and predictable confidence scores. The database uses the application schema, triggers and materialized pin rows. The harness verifies every row and runs vacuum and analyze before starting the servers. Database JIT is off. All times include receiving the full uncompressed HTTP response over reusable HTTP/1.1 connections.

- Each round visits 24 December dates on each of `/api/main` and `/api/pins`. The client alternates which server answers first. It checks for 25 pins, equal parsed JSON, equal pagination links and matching counts. It keeps each server's response bytes as a reference for the timed requests.
- The load test uses 24 clients, each issuing the next request after reading and checking the previous response. Each client cycles through both routes with a different starting offset. Each server runs for five seconds per round, finishing outstanding requests. The four rounds put Next first, Rust first, Rust first and Next first. Each round uses fresh cursor keys. Every timed response must match its reference body, count and links.
- With the optional timeline cache disabled, Next goes directly to PostgreSQL and Rust must report `BYPASS`. This still permits PostgreSQL's buffer cache and the application's precomputed rows. With caching enabled, Next uses its original Rust cache service and Rust connects to Redis directly. They use separate Redis databases. The reference cache service has its own CPU and 192 MiB limit. Each key must miss on the initial request and hit on every timed request. The 15-second expiry is longer than each pair of samples.
- The separate homepage test alternates 50 requests per server after warmup. The original app has a built-in HTML cache even with its optional timeline cache disabled. The Rust app caches home HTML when Redis is configured. The HTML check verifies shared fixture titles, not identical markup. It excludes JavaScript, CSS, images, layout and rendering.

These short runs cover anonymous timeline reads on synthetic data. They do not predict production capacity, cache hit rates, logged-in performance or end-to-end browser load times.

## Reproduction

From the Rust branch, use `make test` to populate the Cargo volume and PostGIS image, then `make image` for the Rust release. Supply a prebuilt standalone web image from the original checkout and the cache service from that same revision. Build each separately on a host with enough free memory. The reference image is separate from the Rust build. Only the external reference needs Node.js. For this run the standalone bundle was built with two static generation workers. The Rust web executable was built with Cargo in release mode and copied into the existing local runtime image. The schema and fixture tools were unchanged.

```sh
REFERENCE_IMAGE=cp-benchmark:6765693 \
REFERENCE_CACHE_IMAGE=chronopin-timeline:local \
CHRONOPIN_IMAGE=chronopin-native:local \
make benchmark-migration
```

The [runner](migration.sh) needs the local Docker images, OpenSSL and the warm Cargo volume (`cp-native-build` by default). It compiles the [load client](migration.rs) offline using the Rust project's locked dependencies. It starts disposable database, cache and application containers and removes them on exit.
