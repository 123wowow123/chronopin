# Chronopin in Rust

This is a **partial migration** on the perf/rust-native branch. The standalone target runs Rust, PostgreSQL with PostGIS, and Redis. Axum serves HTML, APIs, browser scripts and CSS. The jobs binary runs database migrations and selected operational commands. No Node.js, npm, Next.js or TypeScript toolchain is needed to build or run this target. There is no proxy fallback to Next. Missing handlers return 404 or 405.

The branch retains the original site, scripts, CI and deployment configuration. They still depend on Node. Production has not switched to this target. Do not point the native development stack at production data or reuse production keys.

## Local use

From the repository or extracted source root, use Docker Compose and two development secrets. Reuse the database password on subsequent starts with the same volume. Keep the session secret stable to preserve sessions.

```sh
export NATIVE_DB_PASSWORD="$(openssl rand -hex 24)"
export NATIVE_SESSION_SECRET="$(openssl rand -hex 32)"
docker compose -f native/compose.yaml build db migrate
docker compose -f native/compose.yaml up -d --no-build --wait
curl -fsS http://127.0.0.1:3080/health
docker compose -f native/compose.yaml down
```

The site listens at http://127.0.0.1:3080 while running. A fresh volume starts with the schema and migration data. Supply your own local fixture files for populated views. See [jobs](jobs/README.md) for import scopes. The archive omits backups and user data. The health endpoint checks database connectivity. The web service runs as UID 65532 and only its loopback port is published.

To export just the Rust build and shared SQL and JSON inputs from a checkout, run the following after committing your changes.

```sh
git archive --format=tar.gz --output=.scrape/chronopin-native.tar.gz HEAD \
  native Docker/postgis scripts/db/schema 'src/server/data/*.json'
```

For a direct Linux or macOS build, use the locked Rust dependencies. Set DATABASE_URL to a trusted local database, CHRONOPIN_ROOT to the extracted root, SESSION_SECRET to a random value of at least 32 bytes and SITE_URL to the browser origin. Use REDIS_URL for shared anonymous caching and FAISS_URL for the optional existing semantic search service. Without FAISS the search uses PostgreSQL. The browser may load external map tiles and images. Saving a location without a name can send rounded coordinates to Nominatim.

```sh
cargo build --release --locked --bins --manifest-path native/Cargo.toml
native/target/release/jobs create:db
native/target/release/chronopin
```

## Verification

```sh
docker build -t chronopin-postgis:17 Docker/postgis
sh native/tests/isolated.sh
sh native/jobs/test.sh
sh native/bench/run.sh
```

The first test script builds both executables, runs unit tests and creates a fresh private database for the HTTP test. It keeps Cargo artifacts in the cp-native-build volume for the other scripts. Use separate CARGO_VOLUME names for simultaneous builds. The scale test temporarily uses several GiB. Other tests use a populated local database and specific fixture IDs. See [public API checks](tests/public-api.md), [browser checks](PAGES.md) and [benchmark methodology](bench/README.md).

For a route inventory, run the following in a source checkout. The first command reproduces the checked-in manifest for the original reference revision. The second checks the actual Axum matcher without calling database handlers. It strips Next route groups and the language prefix, normalizes dynamic parameters and prints each matched and missing path. A match says nothing about HTTP method, localization, permissions, or completeness.

```sh
sh native/tests/inventory.sh 6765693 | diff - native/tests/legacy-paths.txt
cargo test --manifest-path native/Cargo.toml --locked --release --bin chronopin inventory -- --nocapture
```

## Scope and limits

- [Pages](PAGES.md) include a windowed timeline, pin detail, search, map, directories and category lists. The interface is primarily English. Some specialized views currently use simpler lists.
- [Public reads](tests/public-api.md) include pin resources, calendar and map data. Other modules serve the timeline, search, local login, settings, password rotation, reactions, follows, blocks, watches, saved searches, alerts and messages.
- The two-account test exercises private alerts, ownership, message delivery to the inbox, read state, reporting, unsending, blocking, unverified accounts, and denial of unauthorized admin reads. The messaging page uses regular HTTP requests. Live presence and updates, photo upload and orphaned blob cleanup remain open. Alert delivery, digest scheduling and push delivery are separate work.
- Admin support includes 11 settings and eight additional read paths. Administration screens, complete authoring and moderation, signup and email flows, OAuth, advertising and billing, live data, listings and specialized integrations are incomplete. Some methods, error payloads, rate limits and invalidation behavior differ.
- The [24 CLI commands](jobs/README.md) include scoped imports, snapshots, maintenance and search operations. The legacy tree has 278 TypeScript files under scripts, including support and test files. A command count cannot establish file parity.
- Both Rust binaries connect to PostgreSQL without TLS. Login throttling is per process. The Compose setup is for isolated development. Production needs transport, multi-instance session and abuse controls, monitoring, recovery, integration tests and deployment work.
- Redis caches eligible anonymous timeline JSON and query-free home HTML for up to 15 seconds. Signed-in requests bypass these caches. The app uses Redis directly, with no cache sidecar. Outside writers can leave stale results until expiry. PostgreSQL JIT is disabled per web connection to avoid compilation cost on short requests.

The current [coverage inventory](COVERAGE.md) lists all 353 original routes and pages. Of these, 167 routes and 43 pages have no corresponding URL pattern. The counts do not include non-page framework behavior such as middleware. See [local comparisons](bench/comparison.md) for response equivalence and latency data.
