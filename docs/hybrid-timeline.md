# Hybrid timeline

This branch keeps the Next.js and React app, PostgreSQL with PostGIS, FAISS and existing image CDN. It moves shared timeline response storage and compression into a private Rust service backed by Redis. PostgreSQL remains authoritative. No schema changes are needed.

## Rendering

The server sends the same initial pin data and renders two columns. React adds wider columns when their media queries match. The day link stays available before hydration when those columns hold extra cards. The timeline keeps each sampled card's anchor and measured height while unmounting content beyond 1,600 CSS pixels from the viewport. Focused cards, expanded controls and playing media can stay mounted. Scrolling back remounts content. Search results and whole-day views do not use card windowing.

Memory still grows with loaded day groups, anchors and data. Offscreen article text can be unavailable to browser Find and print. Uncontrolled component state can reset after remounting. Check long sessions with real media, screen readers and keyboard navigation before rollout.

## Cache scope and operation

Only anonymous GET responses from /api/main and /api/pins are eligible. Signed-in users, favorites, nearby searches and relative creation windows bypass the cache. Keys cover the route, public origin, time zone, locale where applicable, cursor, absolute creation cutoff and around parameter. Each entry contains the original JSON, content type and pagination headers. Responses that set cookies are excluded. A successful fill or read adds X-Timeline-Cache with MISS or HIT.

Run one Rust instance per cache with both web slots pointing to it. LZ4 compression applies inside Redis. The 96 MiB eviction limit is for Redis data. The sidecar accepts only private traffic and must never be routed through a public proxy. Timeline invalidations rotate the generation, so fills from an older generation become unreachable. Invalidation is best effort. A missed invalidation can leave a response stale for up to 15 seconds. Sidecar calls have a 100 ms deadline each. The Node handler falls back to normal queries on failure. Disable shared caching by removing TIMELINE_CACHE_URL. Keep the same cache key version only for wire-compatible releases.

## Reproduce locally

Use two disposable checkouts with Node 24, installed lockfile dependencies, the same local database, FAISS and .env.local. The baseline commit is e3a85db. Use the branch copy of serve.sh from each checkout. On the owner's Mac keep checkouts and temporary builds on the SD card. Use the local test database because the application may record visits.

```sh
docker compose -p cp-hybrid -f Docker/docker-compose.timeline.yml -f Docker/docker-compose.timeline-local.yml up -d --build
node scripts/benchmark/cache.mjs
# Run the next two commands in separate shells in their respective checkouts.
# In the baseline checkout, point to the branch script.
sh "$BRANCH/scripts/benchmark/serve.sh" baseline
sh scripts/benchmark/serve.sh branch
# In the branch checkout after both servers are ready
TMPDIR="$PWD/.scrape" node scripts/benchmark/timeline.mjs
TMPDIR="$PWD/.scrape" node scripts/benchmark/browser.mjs 13701 13703
docker compose -p cp-hybrid -f Docker/docker-compose.timeline.yml -f Docker/docker-compose.timeline-local.yml down
```

The browser test uses Puppeteer's installed Chrome. It blocks external traffic, media, image requests and non-GET browser requests. It checks matching card order in the current responsive layout after eight forward loads, scrolls back 120 frames, collects garbage, revisits the first anchor and resizes to wide and phone widths. The HTTP benchmark alternates request order, verifies byte equality and pagination for 30 distinct December 2026 cursors per endpoint and records the immediate repeat. The dataset must contain pins after those cursors.

## Deployment configuration

The optional Compose overlays are docker-compose.timeline.yml and docker-compose.timeline-web.yml, in that order after docker-compose.prod.yml. The local port override is for testing only. The image workflow builds a separate image on master when the Rust service changes. Set TIMELINE_IMAGE to the published commit tag and pull the prebuilt image. The standard deploy command does not enable these overlays automatically. Preserve the existing release process and verify cache hit rates and latency under real traffic before enabling this configuration. No production changes are part of this benchmark.

## Local measurements

Two runs on 29 December 2026 used Node 24.21.0, Next 16.4.6 production builds, the packaged Rust image and local PostgreSQL with 22,496 pin rows. Each latency cell gives run one / run two in milliseconds. The servers and database were warm. A miss means a new Redis key. The HTTP client timed complete responses on loopback, outside Caddy and the CDN.

| Request | Median | p95 |
| --- | --- | --- |
| Cached homepage, baseline | 1.27 / 1.14 | 1.94 / 1.50 |
| Cached homepage, branch | 1.31 / 1.12 | 2.12 / 1.84 |
| /api/main baseline | 13.23 / 13.05 | 14.98 / 15.15 |
| /api/main miss | 16.26 / 15.46 | 19.71 / 18.76 |
| /api/main hit | 3.22 / 2.96 | 4.04 / 3.90 |
| /api/pins baseline | 12.81 / 12.22 | 13.93 / 13.29 |
| /api/pins miss | 15.13 / 14.64 | 17.74 / 16.56 |
| /api/pins hit | 3.57 / 2.88 | 4.08 / 3.50 |

All 120 paired cursor checks matched response bytes, Link and X-Range-Count for both fills and hits. Four warm bursts of 90 requests per build at concurrency six achieved 214–231 requests/s on baseline and 903–1,182 on the branch for one repeated /api/main cursor. This intentionally measures a hot key. The live hit rate is unknown. Cache misses cost roughly 2–3 ms, so the service may slow workloads with mostly unique cursors. Measure hit rates and end-to-end latency before enabling it on the site.

Homepage HTML went from 754,534 to 641,885 bytes. Local gzip at default settings produced 112,093 and 105,111 bytes respectively. These are HTML sizes only. Cached homepage response times were similar.

### Browser results

A paired headless Chrome run reached 1 April 2027 on both builds with the same 225 in-layout card IDs in the same order. Baseline also mounted cards hidden by wide-column CSS. Both builds passed the return-to-first-card and viewport resize checks without page errors.

| Metric | Baseline | Branch |
| --- | ---: | ---: |
| Mounted timeline articles | 262 | 11 |
| Document elements | 29,603 | 5,406 |
| JavaScript heap after garbage collection | 45.4 MiB | 16.6 MiB |
| Reverse-scroll p95 frame interval | 16.8 ms | 16.7 ms |
| Frame intervals over 33.34 ms out of 120 | 2 | 1 |

This shows a smaller rendered document and lower heap use. It does not establish a perceptible change in frame rate or measure total browser memory. Live media, mobile hardware and real network conditions were outside the test.

### Verification

Production builds, changed-file lint and cache integration checks passed. With Rust and Redis stopped, the branch returned the baseline JSON for a test cursor. Nearby, favorites and relative-window requests bypassed caching. All 2,635 tests across 322 files passed. A pre-existing restaurant photo test now checks the configured thumbnail prefix. A new case checks deduplication when a thumbnail appears as both a blob name and a resolved URL. The three photo tests also passed with the production CDN prefix.
