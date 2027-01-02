# Chronopin in Rust

Chronopin uses Rust for the web server and command-line jobs. Axum serves HTML, browser JavaScript and CSS. Data lives in PostgreSQL with PostGIS. Redis caches anonymous reads. The build and application image require no Node.js or npm.

Production follows the protected `perf/rust-only` branch. Use disposable databases during development.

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

For native iPhone sign-in set `APPLE_IOS_ID=com.chronopin.app`, `APPLE_TEAM_ID`, `APPLE_KEY_ID` and `APPLE_KEY` in the web service environment only. Use a Sign in with Apple key bound to the primary App ID. Leave the web `APPLE_ID` unset until the [App Store prerequisite](https://developer.apple.com/documentation/signinwithapple/configuring-your-environment-for-sign-in-with-apple) and website registration are complete. When using local Compose, supply these variables at Compose interpolation time.

The iPhone app checks `GET /api/auth/apple/ios` for availability. It sends a single-use authorization code and the request nonce to the same path by POST. The server exchanges the code with Apple, verifies the identity, and returns a Chronopin bearer session. DELETE requires the current bearer and a fresh Apple authorization for that same account. Permanent deletion requires successful Apple revocation. Test deletion only in the disposable test database.

Isolated tests use local keys and fixtures for client signing, identity validation, account linking, redirects and rejected callbacks. A real browser round trip requires a configured Apple account and a public HTTPS origin.

### Provider checks

`make check-providers` runs five opt-in tests from the host. It inherits the shell environment. Keep credentials out of command arguments and source control. The isolated suite uses ephemeral credentials and never needs these settings.

| Check | Required settings and scope |
| --- | --- |
| Discovery | Read public OpenID metadata for Google and Apple, compare the login endpoints and parse Apple's published keys. No user login. |
| Stripe | Set STRIPE_SECRET_KEY to a test credential. The test refuses production keys, requests the balance in test mode and checks that live mode is false. It creates no transaction. |
| Azurite | Set AZURE_STORAGE_CONNECTION_STRING for devstoreaccount1 on port 10000 at 127.0.0.1 or localhost, with a thumb container. Unset CHRONOPIN_OFFLINE, CHRONOPIN_ENV and USE_R2. The test creates, reads and removes a unique disposable object. |
| FAISS | Set FAISS_URL to http://127.0.0.1:5050 or http://localhost:5050 with a populated development index. The search adapter must return valid IDs and scores for a test query. |
| Push | Set VAPID_PRIVATE_KEY, VAPID_PUBLIC_KEY and VAPID_SUBJECT. The test checks the pair and builds a signed request for a generated local subscription. It never sends the request. |

Run just one with `cargo test --locked --manifest-path native/Cargo.toml --bin chronopin provider_check_discovery -- --ignored`. The other suffixes are stripe, azurite, faiss and push. These checks run separately from CI because they need internet access or local services. The isolated Apple provider test exchanges a one-use code over loopback, checks the signed client assertion, identity claims and cookies, then verifies the resulting account in PostgreSQL. To verify the registered configuration as well, use a dedicated HTTPS test site and test account. Check first sign-in with a relay address, sign-out, returning sign-in without a repeated email claim and cancellation.

## Database and authentication

Apply migrations with `jobs create:db` before starting the new web service. Migration 0288 creates AuthWindow. All replicas need the same PostgreSQL database and SESSION_SECRET. Login, password changes, signup, verification resend and OAuth exchanges use shared windows keyed by scoped HMACs. The table stores a counter and expiration alongside each opaque key. Stale entries expire logically at the database clock and are removed in small batches during traffic. A database error prevents authentication. Rotating the session secret resets existing sessions and these counters.

| Scope | Attempts | Window |
| --- | ---: | ---: |
| Local login per client address | 25 | 15 minutes |
| Local login per normalized email | 15 | 15 minutes |
| OAuth exchange per client address | 25 | 15 minutes |
| Password change per account | 10 | 15 minutes |
| Signup per client address | 15 | 60 minutes |
| Verification resend per account | 1 | 1 minute |

When proxying, set CHRONOPIN_TRUSTED_PROXIES to the comma-separated IP addresses of the proxies that append the client address to X-Forwarded-For. Each process reads this list once. Restart the web service after changing it. The app processes the chain from the peer backwards to the first untrusted hop. With an empty list the TCP peer determines the address. All visitors behind an unconfigured proxy will share its address limit.

### Pool settings

| Setting | Default | Meaning |
| --- | ---: | --- |
| CHRONOPIN_POOL_SIZE | 24 | Per-process connection limit, from 1 to 512. Allow room for all replicas, including standby, plus background and administrative connections. |
| CHRONOPIN_POOL_WAIT_MS | 2000 | Maximum wait for a slot, from 1 to 60000 ms. Regular request handlers return 503 on checkout failure. Connection creation has a separate four-second limit and SQL has a ten-second statement timeout. |
| CHRONOPIN_POOL_METRICS_SECS | 30 | Log nonempty intervals as db_pool JSON, from 1 to 3600 seconds. Zero disables measurement. |

Each interval counts checkouts, new connections, reused connections, queue timeouts and other errors. The pool size, available slots and waiting tasks are snapshots. Divide reuse_wait_us by reused for the mean time to obtain an existing connection. The measured time includes the driver's fast recycling check. The p95 field is an upper bound from power-of-two microsecond buckets. No user or SQL values appear in the pool metrics. Use `POOL_SIZES="8 16 24" make benchmark-mixed` to compare settings against the same disposable fixture. See the [benchmark notes](bench/README.md).

## Social sharing

Shared links use 1200 × 630 JPEGs. The home image uses a daily 5 × 3 collage drawn from recent pins. Home and landing cards render localized captions in all 16 languages. Company, person, tag, restaurant city and activity city pages use up to six photos from their public pins. A public profile image or a named card stands in when photos are unavailable. Available and pending Marketplace listings use their own title, description and first photo. Sold and deleted listings fall back to the map page. Chat links point directly to the listing. Older pin links redirect only when the listing is public and belongs to the pin. Pin and listing preview URLs include a revision derived from the content. Previously shared messages may retain a copy cached by the receiving app.

Pin previews at `/og/pin/{id}` use up to six distinct photos in pin order. One fills the card, two split it, and three to six fill a 3 × 2 grid, repeating available photos when needed. A video poster can stand in when there are no photos. The pin title, date, category and countdown appear over the dimmed collage. Non-English cards use the current pin translation when available. Install `pango-view` and fonts covering the supported languages for text shaping. The runtime image includes these dependencies.

The thumbnail store keeps daily home mosaics under `share/v3/site/` and reusable pin collage and map layers under `share/v2/pin/`. The server checks for obsolete generated files ten minutes after startup and daily thereafter. It retains seven days of history and checks current pin layer keys against the database before deleting superseded variants. It scans only the generated pin and daily home prefixes, including old `share/v2/site/` cards. Cleanup is disabled in offline mode. The server checks each pin before reusing the render. Up to 300 cards are held in memory by pin, revision, photo order, language, title and hour. Partial pin renders retry after a minute.

Geolocated pins request nearby OpenStreetMap tiles by default. This discloses tile coordinates to the tile server. Set `CHRONOPIN_CARD_MAPS=0` to disable. Tiles are cached in memory for up to a week. Missing tiles or disabled network access leave the location in the text.

## Verification

Run `make test` from the repository root. It checks the source tree, builds the PostGIS image and runs the Rust tests, isolated HTTP checks and both job suites. The default build profile is `release`. To run all suites against a development build with cached dependencies, use the following command.

```sh
PROFILE=dev OFFLINE_BUILD=1 make test
```

The Rust build and test runner reuses the `cp-native-build` Docker volume. Set a different `CARGO_VOLUME` for concurrent builds. To rerun just the job suites with the same development executables, use `PROFILE=dev sh native/jobs/test-suite.sh`. Both suites use the selected profile unless you specify an executable with `JOBS_BINARY` or override its location in the build volume with `JOBS_EXE` or `JOBS_BUILD_TARGET`.

After `make test`, run `make image` and `make browser` to test the candidate. To run the browser suite independently, first build the database image with `docker build -t chronopin-postgis:17 Docker/postgis`. Install Rust and Chrome on the host. Set both `CHROME` and `CHROME_BIN` to the Chrome executable if needed. See [browser checks](PAGES.md) and [public API checks](tests/public-api.md).

Run `make benchmark` separately. The scale test temporarily uses several GiB. See the [benchmark methodology](bench/README.md).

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
- The web server and jobs connect to PostgreSQL without TLS. The Compose setup is for isolated development. Production needs transport review, monitoring, recovery tests and verification of the real proxy and external services.
- Redis caches eligible anonymous timeline JSON, query-free home HTML and cursor fragments for up to 15 seconds. Signed-in requests bypass these caches. The X-Fragment-Cache header reports HIT, MISS, COALESCED or BYPASS. Only anonymous date-and-ID cursors with optional language and fixed creation cutoff qualify. A page revision, origin, locale, time zone and generation separate cached responses. Within a process, concurrent requests for one key share the same render. HTML preserves confidence filtering while JSON APIs retain the recursive thread scores. The app uses Redis directly, with no cache sidecar. Outside writers can leave stale results until expiry. PostgreSQL JIT is disabled per web connection to avoid compilation cost on short requests.

The [route inventory](COVERAGE.md) checks method and path registration against the reference revision. A matching route can still differ in semantics, data shape, permissions or presentation. See [benchmarks](bench/comparison.md) for workload-specific results.

### Alert worker

Set `CHRONOPIN_ALERT_WORKER=1` on the web service to process imminent reminders every 20 seconds, price movements every minute, and search matches every five minutes. This setting defaults to off. Offline mode disables the worker. The isolated tests use temporary notification records. Provider delivery requires separate configuration and testing.
