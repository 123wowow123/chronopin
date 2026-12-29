# Chronopin in Rust

The `perf/rust-only` worktree uses Rust for the web server and command-line jobs. Axum serves HTML, browser JavaScript and CSS. Data lives in PostgreSQL with PostGIS. Redis caches anonymous reads. Build and run without Node.js or npm. The original implementation remains available on `perf/rust-native` while feature migration and verification continue.

Production has not switched to this build. Use disposable databases during development.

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

On the Rust-only branch, run `make archive` after committing your changes. This writes `.scrape/chronopin-native.tar.gz` from Git, including the service, CLI, migrations, job inputs, public calendar tables and site assets. It excludes database snapshots, private runtime configuration and build artifacts.

For a direct Linux or macOS build, use the locked Rust dependencies. Set DATABASE_URL to a trusted local database, CHRONOPIN_ROOT to the extracted root, SESSION_SECRET to a random value of at least 32 bytes and SITE_URL to the browser origin. Use REDIS_URL for shared anonymous caching and FAISS_URL for the optional existing semantic search service. Without FAISS the search uses PostgreSQL. The browser may load external map tiles and images. Saving a location without a name can send rounded coordinates to Nominatim.

```sh
cargo build --release --locked --bins --manifest-path native/Cargo.toml
native/target/release/jobs create:db
native/target/release/chronopin
```

## Local accounts, uploads and search

To test new accounts without sending mail, set CHRONOPIN_LOCAL_MAIL=1 before starting Compose. Use the default loopback site URL and leave RESEND_API_KEY unset. The verification link appears in the private web container log. Anyone with the link can use it. Keep logging disabled on shared systems.

Compose can read optional web settings from native/.env.providers. This file is ignored by Git and excluded from the archive. Use dedicated development credentials and a disposable storage account.

- Mail delivery uses RESEND_API_KEY and an optional EMAIL_FROM.
- Image storage uses AZURE_STORAGE_CONNECTION_STRING and a thumb container, or USE_R2=1 with R2_BUCKET, R2_ENDPOINT, R2_ACCESS_KEY_ID and R2_SECRET_ACCESS_KEY. Set NEXT_PUBLIC_THUMB_URL_PREFIX to the public thumbnail base URL ending in a slash.
- PostgreSQL search works without an embedding service. To use an existing FAISS endpoint, set FAISS_URL. To use an existing compatible container image, set NATIVE_FAISS_IMAGE in the shell, FAISS_URL=http://faiss:5050 in the provider file and start Compose with --profile search. The optional profile uses a separate index volume. The source archive excludes model weights.

See the [workstation tools](OPERATORS.md) for login, image preparation, translation and maintenance.

## Sign in with Apple

[Configure a web Services ID with Apple](https://developer.apple.com/help/account/capabilities/configure-sign-in-with-apple-for-the-web/) for the HTTPS domain. Register its exact return URL, for example `https://example.org/auth/apple/callback`. Use the same origin without the path for `NATIVE_SITE_URL` in Compose or `SITE_URL` when running the executable directly.

Supply `APPLE_ID` (Services ID), `APPLE_TEAM_ID`, `APPLE_KEY_ID` and `APPLE_KEY` (private .p8 PEM with real or escaped newlines) through the runtime environment. Keep the key out of source control. When configured, the login page offers **Continue with Apple**. The flow starts at `/auth/apple`. Keep HTTPS and POST forwarding enabled for Apple's callback.

Isolated tests use local keys and fixtures for client signing, identity validation, account linking, redirects and rejected callbacks. A real browser round trip requires a configured Apple account and a public HTTPS origin.

## Social sharing

The `/og/site` and `/og/pin/{id}` handlers render 1200 × 630 JPEGs using IBM Plex Sans and available thumbnails. Pin cards show a countdown and address. Set `CHRONOPIN_CARD_MAPS=1` to request nearby OpenStreetMap tiles for geolocated pins. This discloses map tile coordinates to the tile server. Tiles are cached in memory for up to a week. Missing tiles or disabled network access leave the address visible. Test coverage includes the projection and the offline image fallback. The site image is built on demand and cached for one day.

## Verification

```sh
docker build -t chronopin-postgis:17 Docker/postgis
sh native/tests/isolated.sh
sh native/jobs/test-suite.sh
sh native/bench/run.sh
```

With an existing dev build cache, use `PROFILE=dev OFFLINE_BUILD=1 sh native/tests/isolated.sh` to avoid installing packages or downloading crates. The first test script builds the Rust executables, runs unit tests and creates a fresh private database for the HTTP test. It keeps Cargo artifacts in the cp-native-build volume for the other scripts. Use separate CARGO_VOLUME names for simultaneous builds. The scale test temporarily uses several GiB. Other tests use a populated local database and specific fixture IDs. See [public API checks](tests/public-api.md), [browser checks](PAGES.md) and [benchmark methodology](bench/README.md).

For a route inventory, run the following in a source checkout. The first command reproduces the checked-in manifest for the original reference revision. The second checks the actual Axum matcher without calling database handlers. It strips Next route groups and the language prefix, normalizes dynamic parameters and prints each matched and missing path. The method manifest also checks HTTP verbs. The two JPEG routes originally declared in route.tsx, robots, the manifest and the sitemaps have separate HTTP tests. Registration alone cannot verify localization, permissions or feature parity.

```sh
sh native/tests/inventory.sh 6765693 | diff - native/tests/legacy-paths.txt
cargo test --manifest-path native/Cargo.toml --locked --release --bin chronopin inventory -- --nocapture
```

## Scope and limits

- [Pages](PAGES.md) include a windowed timeline, pin detail, search, map, directories and category lists. See the page inventory for language coverage. Some specialized views currently use simpler lists.
- [Public reads](tests/public-api.md) include pin resources, calendar and map data. Other modules serve the timeline, search, local login, settings, password rotation, reactions, follows, blocks, watches, saved searches, alerts and messages.
- The two-account test exercises private alerts, ownership, message delivery to the inbox, read state, reporting, unsending, blocking, unverified accounts, and denial of unauthorized admin reads. The messaging page uses server-sent events to refresh its authorized inbox and conversation. Browser fixtures cover read receipts, unsends and draft preservation. Live presence, orphaned uploads and external message delivery need further verification.
- Admin, authoring, moderation, external identity providers, mail and billing have native handlers. Local tests exercise selected workflows. External providers need separate validation with their own test credentials.
- See the [CLI reference](jobs/README.md) and [command inventory](jobs/INVENTORY.md) for implemented, partial and pending scripts.
- The web server and jobs connect to PostgreSQL without TLS. Login throttling is per process. The Compose setup is for isolated development. Production needs transport, multi-instance session and abuse controls, monitoring, recovery, integration tests and deployment work.
- Redis caches eligible anonymous timeline JSON and query-free home HTML for up to 15 seconds. Signed-in requests bypass these caches. The app uses Redis directly, with no cache sidecar. Outside writers can leave stale results until expiry. PostgreSQL JIT is disabled per web connection to avoid compilation cost on short requests.

The [route inventory](COVERAGE.md) checks method and path registration against the reference revision. A matching route can still differ in semantics, data shape, permissions or presentation. See [benchmarks](bench/comparison.md) for workload-specific results.

### Alert worker

Set `CHRONOPIN_ALERT_WORKER=1` on the web service to process imminent reminders every 20 seconds, price movements every minute, and search matches every five minutes. This setting defaults to off. Offline mode disables the worker. The isolated tests use temporary notification records. Provider delivery requires separate configuration and testing.
