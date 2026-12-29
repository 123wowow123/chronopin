# Public API coverage

The Rust `api` module registers 53 GET paths. This count excludes the timeline, individual pin, search and account handlers registered elsewhere. It counts URL patterns once, regardless of query options.

| Group | Paths under `/api/` | Count |
| --- | --- | ---: |
| Pin data | `pins/{id}/` followed by any resource below | 29 |
| Pin discussion | `pins/{id}/comment`, `pins/{id}/photos`, `pins/{id}/reviews` | 3 |
| People | `people`, `people/{id}`, `people/{id}/trades`, `people/{id}/campaigns` | 4 |
| Companies | `companies`, `companies/{id}/executives`, `companies/{id}/parent` | 3 |
| Map | `dams`, `pins/map`, `pins.geojson` | 3 |
| Aggregates | `pins/popular-queries`, `pins/review-summaries`, `pins/tag-counts`, `pins/place-counts` | 4 |
| Calendar | `dates`, `main/day`, `cultural-days`, `specialty-days`, `specialty-days/{monthDay}`, `on-this-day`, `on-this-day/{day}` | 7 |

The pin resources in `src/api/queries.rs` are aircraft-performance, candidates, car-performance, competitors, critic-reviews, dam, datacenter, dining, energy, event-info, factory, forecast, game-info, game-performance, gas-car-performance, hotel, llm-performance, market-impact, model-training, outcome-photos, performance, power, pro-tips, project, purpose, sales, site-shape, taste and video-performance.

## Verification

From the repository root, run `sh native/tests/public-api.sh 13704` against a running local server with the populated development database. The script needs curl and jq. The port is optional and defaults to 13704. Requests go only to the loopback interface, bypass proxies, and do not follow redirects. The script checks 53 successful reads, three map and tag filter cases and five invalid requests. It assumes the listed development IDs still exist and have data. For fixture-free tests run `cargo test --release --bin chronopin api::` from `native/`.

For migration verification, each of the 29 pin data reads was compared as parsed JSON with its original read model for one local record, including display simplification of the site outline. The model used production URL formatting and read-only local PostgreSQL. All matched. Specialty days and 2026 cultural holidays matched for English, French, Spanish and Chinese. Day counts matched for three samples in UTC, America/New_York and Asia/Tokyo. The company list, company 1 executives and parent chain, person 1 profile and campaign cycles, and all 38 map records in the January 1 to January 2, 2026 UTC window also matched. Additional matches included dam totals and rows, default timeline tag counts, place counts using the existing address index, January 2026 date markers, person 1 trades, comments for pin 277, and empty review and photo results for pin 1. The local database had no reader reviews or photos to compare. These are sample comparisons only.

## Limits

- The core module serves reads. Author, administrator and moderation writes that share these paths are registered separately. See the additional routes below for model charts, weather and shopping integrations.
- Search filters share the Rust search implementation and its 50,000-ID limit. The map recognizes `within:me` and `within:local` with a 100-mile radius. Other location expressions, nested queries and unusual quoting may differ. Tests here use an anonymous viewer. Signed-in watch results need separate account fixtures.
- Map specials come from enabled data sources. The development-only restaurant preview is omitted. People with the same role sort by lowercase name, which can differ from locale-aware order.
- Public data queries read from PostgreSQL directly. Cache lifetimes, empty fields, error text and some malformed request responses may differ. Place counts rely on the existing address index and do not backfill records while serving requests.
- Calendar files must be present under `$CHRONOPIN_ROOT/src/server/data`. The checked-in holiday dates in `src/api/holidays.json` cover 1986 through 2100. They are a snapshot of the existing calendar rules and holiday library. Update this file if definitions or dates change. The Rust server uses the English names as keys for the existing language files.

## Additional routes

The `extra` module registers 88 methods across 72 URL patterns. These include 64 GET, 14 POST, seven PUT and three DELETE handlers. Some share a path with handlers in other modules. The counts describe registrations only. They do not establish feature parity.

| Module in `src/extra/` | Scope | Methods |
| --- | --- | ---: |
| `extra.rs` and helpers | Restaurant guide, autocomplete, calendars, pin series, earnings, trends, trade feed, holdings and Jinsei | 11 |
| `alerts.rs` | Own tickers, move alerts, push subscription and public key | 9 |
| `pins.rs` | Related pins, thread and subthread data, week ahead, hazards, stocks, highlights, sentiments | 8 |
| `weather.rs` | Country, geocoding and weather | 7 |
| `wiki.rs` | People creation and editing, people and user wikis, companies, committees and filings | 13 |
| `people.rs` | Sidebar, trade watch status, recent and individual premium trader feeds | 5 |
| `suggestions.rs` | Feedback, possible duplicates and decisions | 5 |
| `forecasts.rs` | Forecasts, players and the eBay deletion challenge and acknowledgement | 4 |
| `models.rs` | ECI, model performance, parameters and METR time horizon | 4 |
| `stocks.rs` | Stock details, trade volume, outlook and search interest | 4 |
| `commerce.rs` | Pin place, shopping and click tracking | 3 |
| `music.rs` | Playlist, previews and podcast search | 3 |
| `live.rs` | Event stream and subscriptions to stock and odds updates | 3 |
| `sources.rs` | Admin source view, refresh and pin OKF export | 3 |
| `thread.rs` | Author and administrator thread suggestions and acceptance | 2 |
| `transcript.rs` | Signed-in YouTube and verified-email podcast transcripts | 2 |
| `valuation.rs` | Premium stock hurdle and person valuation maps | 2 |

### How to check these routes

Run `cargo test --bin chronopin extra::` from `native/` for local parsing, calculation, scheduling, replay and validation tests. Run `sh native/tests/extra-smoke.sh 13923` from the repository root against a loopback server started with `CHRONOPIN_OFFLINE=1` and a populated development snapshot. The script uses curl and jq and expects the checked-in data files. It opens an SSE connection and changes its in-memory subscriptions. The SQL-backed write tests live in `native/tests/extra_alerts.rs` and run through the disposable PostGIS stack in `native/tests/isolated.sh`. They require the internal host alias `cp-rust-test-db`. Never point them at a persistent database.

The local Rust unit run passed all 60 extra-module tests, including source, thread, transcript, METR and valuation cases. The earlier local smoke run checked 40 JSON responses, HTTP status cases and SSE subscriptions. A later disposable HTTP test found a missing thread suggestion when the duplicate group was null. The corrected SQL returned the expected candidate on the same fixture. The next disposable HTTP run passed the full extra_alerts scenario. Rolled-back SQL checks verified blocked watchers, repeated thread activation, sole-image retention, replacement retirement, the one-hour rewrite grace period, folded update history and unread notice coalescing, private message authorization, withdrawn content removal and the market volume update threshold. No external provider requests or paid generation jobs were used for these checks.

### Behavior and integration limits

- The live stream polls PostgreSQL for pin changes and reports unread counts after rechecking the session. It coalesces multiple changes to a pin and retrieves cards in batches of 100. Direct messages are fetched for the two participants only, after session and block checks. The stream checks watched pins due today every minute and records live market volume after an hour or a move above 2%. Message and alert events are local to the web process. Clients that lag or reconnect should refresh their inboxes. The optional worker described below handles timed starts, reminders and stock or odds threshold alerts.
- Duplicate confirmation rethreads matching pins. The older pin owner or an administrator can import evidence from a newer duplicate by confirming it. Later processing uses the duplicates:feed and suggestions:review jobs. Submitting feedback queues it for review. Thread suggestions use the shared model release parser and AniList prequel data. Acceptance rechecks ownership, candidate versions and descendants before updating. Moving or posting a response subscribes eligible thread watchers, records a bell notification once and dispatches localized SSE and push alerts.
- Wiki reads use stored pages. Explicit rebuilds share the Rust job compilers. Source refresh synchronizes citations and can call the model with cached or retrieved text when an API key is present. It uses a bounded HTTP reader, transcript readers and a different prompt. JavaScript-rendered pages, PDF extraction, multimedia sources and paywalled material may need a manual wiki import. An unsuccessful rebuild can leave the previous summary in place. Regenerated summaries record history and notify watchers. The model does not edit the pin title or description. OKF filenames, Markdown conversion and field order can differ.
- Place details combine stored values with optional Google and Yelp APIs. A recent occupancy reading is available when the refresh job and web server share the optional cache described below. The guide combines venue, pin and dish photos and removes duplicate promotions by normalized title, kind and campaign dates. Menu coverage breaks ties. Branch-specific exclusions are calculated for four California branches, two Japanese branches and two Taiwanese branches. The calendar uses local recurrence rules and the checked-in lunar dates. One-off statutory changes and observed holidays can differ. Other venues with holiday restrictions still require a resolved calendar. Photo selection, ratings and start times at daylight-saving transitions can differ. Country lookup needs a mounted `GEOIP_DIR/dbip-country-lite.mmdb`. Only explicitly trusted proxy addresses in `CHRONOPIN_TRUSTED_PROXIES` supply forwarded IPs.
- Model charts and forecasts depend on upstream data shape and use local name matching. The METR parser accepts its block-mapping schema. Podcast lookup uses the Apple catalog, RSS transcripts and a conservative YouTube title and channel or duration match. Older episodes outside the catalog and region-specific titles may be missed. The local playlist is a deduplicated snapshot. Live previews, feed redirects and caption availability need provider verification.
- Valuation maps combine holdings and published points from `$CHRONOPIN_ROOT/src/server/data` with Nasdaq price history and estimates from annual SEC facts. The score and growth tests use synthetic filings. Issuer matching, currency conversion, share-class fallback and current filing availability have not been cross-checked against live provider data. Missing inputs omit the estimate. Provider credentials, request throttling, cache lifetimes and error responses may differ from the original service.

## Scheduled watch and movement alerts

The worker is off by default. Only an explicit `CHRONOPIN_ALERT_WORKER=1` starts it on a server with `CHRONOPIN_OFFLINE` unset or set to 0. The normal offline mode (`CHRONOPIN_OFFLINE=1`) overrides the worker flag. Enabling it can make outbound provider requests, write notifications and send browser pushes. Delivery needs VAPID keys and subject. When sending is unavailable, saved bell notifications and local SSE events still work.

Timed favorites are checked every 20 seconds with a ten-minute catch-up window. Optional reminders lead the event by 15 minutes. All-day pins, deleted accounts, blocked accounts and blocked companies are excluded. The existing unique notification index suppresses repeat reminders. A separate 60-second task groups eligible premium and administrator move alerts by ticker or market. It fetches at most four subjects concurrently. Stock changes use percentage change from the saved price and market changes use the absolute difference in probability points. An exact threshold match does not fire. New outcomes get their own baseline. A revision check and an atomic notification insert protect concurrent reads and edits. Messages use the existing 16 locales and omit thumbnails.

Run `cargo test --offline --locked --bin chronopin extra::reminders` from `native/` to check opt-in behavior, plural selection, strict thresholds and baseline changes. The isolated `extra_alerts` test runs reminder and movement SQL against temporary tables, including blocked recipients and retry handling. The isolation suite does not contact providers or send real push messages. SSE is process-local and the database claim goes to one worker. Push delivery after commit has no durable retries. Saved searches run every five minutes, up to 60 searches per sweep, three at a time. Each search uses the same Rust search parser and a UTC date context. The worker matches at most 100 newly created pins and records the matches for the digest. It skips blocked accounts and companies. It creates bell entries for opted-in readers except for their own pins. The search query and database watermark are checked before recording the batch. The weekly digest has its own schedule.

Personal ticker alerts keep the news job schedule and admin endpoint. The endpoint sends translated SSE events and Web Push messages only after claiming the stock and trading day in PostgreSQL. The notification uses an ISO session date. The disposable fixture exercises ticker and saved-search claims, duplicate suppression and the separate bell and digest counts.

## Place activity readings

Set `CHRONOPIN_PLACE_CACHE` to a shared directory if the optional activity reading should accompany place results. The web process needs read-only access. `places:refresh --apply` can write a small per-place JSON snapshot when the existing panel reader finds activity data. A configured `CHRONOPIN_CHROME` lets the refresh job read rendered panels. Offline fixture reads do not create current readings. The API does not invoke a browser, and does not return the panel HTML. Records are matched to the stored Google place ID, limited to 4 KiB and ignored at ten minutes old. Their live and typical percentages, wait estimate and trend are validated. Missing or stale activity leaves the remaining place data usable. The refresh job's normal cadence can leave periods without a current reading.

## External sign-in

Configured providers can return to a local page in the selected language. OAuth uses the same destination normalization as the login page. The signup form can pass a requested handle via a 10-minute cookie, which is cleared with the flow state. The callback only uses an available, validated handle for a new account. Without one, an opaque generated handle avoids publishing the email address prefix. Existing profile text and pictures take precedence over provider values. Alibaba role and generic labels are omitted. An Apple form POST may supply the first and last names on initial authorization. Email and verification state come from the verified identity token. Apple's public key set is cached for up to ten minutes and an unknown key can trigger an early refresh after 30 seconds. Tests use generated keys, local payloads and an isolated database. Real sign-ins and provider-specific configuration still require verification in an authorized environment.

The Mac OAuth unit run passed four tests covering account display names and handles, local redirects, Apple client signing and provider identity checks. The separate account-linking scenario requires the disposable database. The updated seasonal advertising fixtures and verification notes are in [advertising parity](../jobs/PARITY-ADS.md).
