# Chronopin public pages

Axum renders the timeline, pin details and search results on the server. CSS, browser scripts, the logo and the Leaflet distribution are embedded at compile time. Rebuild the binary after editing assets. The server and asset build need no Node runtime.

## Routes and behavior

- `/` accepts timeline filters and renders pin cards grouped by day. The date picker, refresh interval, watched pins filter and previous and next links work without JavaScript. On mobile the controls stay under the header as the timeline scrolls. With JavaScript, `/timeline-fragment` loads more rows on either side. The browser keeps measured slots and serialized markup for offscreen cards. Active DOM and media use stay small, while retained markup grows with scroll distance.
- `/pin/{id}` and `/pin/{id}/{slug}` use canonicalized titles. The card view includes source links, metadata and social actions.
- `/search`, `/api/pins/search` and `/api/search` share a parameterized PostgreSQL query. See `/search-guide` for filters. Results use offset pagination. The JSON response counts pins in the returned page. Watch searches require a session and include predicted releases from followed companies.
- `/map` uses local Leaflet code, localized pins and marketplace listings from the application and remote basemap tiles. Search, layer selection, dates and watched pins are available in the map form. Filtered search pages link to the map with their terms. A shared pin or listing link opens the selected result, including a seller contact link for marketplace listings. An accessible result list loads 30 rows at a time. Pin media may depend on external hosts.
- Pin details provide a map when the pin has a location, track, site geometry or related stops. Readers can compare district boundaries, inspect route elevations, toggle feature groups and measure distances. The thread list and map share stop numbers. The list shows up to 250 visible related pins in date order and includes a thread watch control.
- Additional pages include company, person and tag directories and details, forecasts, day in history, category feeds, login, profile, contact, about, privacy and terms.

## Search configuration

Set `FAISS_URL` to the base URL of the existing embedding service to enable semantic matches. The server sends free text to `/faiss/search` using model `both`. Set `FAISS_MAX_HITS` to control the candidate count, default 100 and range 1–500. Without a configured service or on connection, timeout or decoding failure, PostgreSQL still matches literal text. The HTTP timeout is eight seconds. PostgreSQL applies structured filters and excludes deleted pins. Relevance adds a literal title bonus to the vector score. Date ordering is available separately. Search candidates, scoring and pagination can differ from the legacy service, especially for mixed OR queries whose text shares one embedding.

## Page coverage

The router covers all 80 original page patterns, including account, admin, guide, profile, election, industry and marketplace routes. The isolated HTTP test requests a concrete path for each and checks either an HTML document or the expected local redirect. This measures routing and rendering. Individual workflows need separate tests.

- Account pages support registration, profile updates, email verification and the configured OAuth sign-in providers. Sign-in carries a local return path across login, registration, OAuth and profile completion. Account forms use JavaScript and same-origin API requests. Registration checks username availability and confirms it at save time. Search alerts, notification preferences and birth details use same-origin requests.
- Pin pages include references, ratings, comments, replies, reactions, review and photo controls. Creating, editing and responding to pins share a form. Editing submits changed groups to preserve unedited metadata. Listing forms cover items, jobs, homes and vehicles and reuse the API's field definitions.
- The pin editor includes a visual toolbar, HTML source mode, image files and URLs, drag and drop and paste. The editor preserves table spans, captions, nested lists and reference URL markers. The citation tool inserts a link to an existing source. Pin details number the citations and link them to the sources. Legacy media embeds stay inert while editing and appear as outbound media links in the reader. The editor keeps unsupported block types in HTML mode. Pasted markup is rebuilt with an allowlist and server rendering independently sanitizes the result. Coordinates can be typed or selected on the map. Tracks accept 2–5,000 ordered points, including crossings of the date line. The editor offers undo, clear, source attribution and an estimated flag.
- Pin detail reports use the public API projections in the existing discussion database request. Nine rubrics show the scores on a five-point scale with source notes. Missing values break the filled area. Sales bars share a scale only within a metric, currency and scope. Forecasts, ratings, comparisons, performance tables and reported technical details render on the server. Time series and stock price history load on request with a keyboard-controlled cursor.
- The header preview requests a private list of eight notification groups for a session. The full inbox supports type filters, paging, direct links to comments, grouped pin links, trades and committee overlaps, follow back and marking all read. Notification settings include managing personal tickers, turning off movement alerts and opting in to browser push when configured. Premium members can set stock alerts in percent or market odds alerts in percentage points on the relevant pin. The market key uses the same parser as the API.
- Model training pins compare up to 400 visible releases by parameter count, training compute and duration from the local database. AI pin readers can load cost vs. quality, capabilities, parameter estimates and 50% or 80% task horizons from the Rust chart APIs. These latter metrics depend on upstream availability. Use the year, scale and model controls to inspect individual results. Every comparison expands into a modal chart that retains the selected model and filters. Intervals appear where supplied. IKP shows an exponential least-squares fit with a band of one residual standard deviation in log space. METR fits only record horizons, separately for each success threshold, when at least three records are available. Year filters restrict the visible dates while preserving the full-history fit.
- The browser subscribes to the Rust event stream for quotes on visible timeline cards and pin details. It respects the card price preference and disconnects when the tab is hidden. Pin details can show odds for up to four supported market sources. New quote data depends on external feeds, which may be delayed or unavailable.
- The region and activity catalogs are compiled from the original guide data. The restaurant directory includes 1,286 regions. The activity catalog contains 20 cities and 1,265 outings. Restaurant and activity lists use 24-card pages. The restaurant sitemap uses the same offset pagination.
- Sixteen explicit language prefixes preserve internal navigation and select pin translations. Each non-English language has 323 labels, including navigation, filters, notifications, chart controls and editor actions. The catalog combines the original message files with labels for the new controls. Arabic pages use right-to-left layout. Translation coverage remains partial, especially for longer copy, forms and dashboards.
- The daily horoscope uses the UTC day. Personal readings match up to three transit aspects calculated locally using the Rust astro-engine-core ephemeris. Missing birth times use noon UTC and omit the Moon and ascendant. Small differences in planetary positions near an aspect threshold can yield a different reading from the previous engine. Missing transit readings fall back to the stored sun-sign text.

## Administration and publishing

The dashboards use filtered, paginated reports, session checks and private responses. Moderators can dismiss reports and restore flagged photos. Settings include an editor for the supported configuration groups.

The restaurant editor at `/admin/restaurants` validates profile data, source URLs, operating windows and photo credits. It uses revision checks and writes the audit row in the same transaction. Archiving retains the source key. Seed previews read the JSON catalogs under `CHRONOPIN_ROOT/src/server/data` and never download images. A real import measures missing catalog photos before acquiring the database lock, then checks for existing pins again.

The translation editor at `/admin/settings/translations` lists missing or stale pin and tip translations. It also handles 15 additional content tables and seven audit checks. Saving compares the submitted source hash with the locked source. For compatibility with legacy callers, the pin endpoint accepts a missing source hash and uses the current one. The browser always sends the exported hash. The standalone translation job shares pin hashing and merge logic with the HTTP API.

The advertiser area at `/profile/ads` supports drafts, images, billing links, delivery limits, campaigns and 30-day statistics. The administrator queue at `/admin/sponsored` can approve, reject, translate and manage ads. Rejected paid campaigns require a manual refund and cancellation where applicable. Confirm settlement in the payment provider before clearing the refund flag in Chronopin. The rejection endpoint does not refund or cancel payments automatically.

The admin settings page also handles activity catalog imports, source wikis, company hubs and financial conflicts. Activity previews validate local JSON. Indexing uses FAISS and is disabled in offline mode. Source wiki imports only accept URLs cited by active pins. Each import runs in a separate savepoint, normalizes tags and records an author. Unattributed imports use `process:manual-import`. A hub update validates the replacement product tree before saving it in a transaction. Replacing products also removes existing product translations. Conflict overrides rebuild affected wiki categories. Refreshing congressional memberships or SEC codes needs network access.

Scheduled weekly digest delivery requires `CHRONOPIN_SEND_DIGEST=1`, `CHRONOPIN_ENV=production`, a secure HTTPS origin, a session secret, `RESEND_API_KEY`, the enabled weekly digest setting and online mode. Offline mode disables both scheduled delivery and test mail. A weekly claim per user prevents duplicate sends across replicas. The worker starts Monday at 13:00 UTC and checks every five minutes for 24 hours. Delivery failures remain in the admin report. Test mail goes only to the signed-in administrator and omits tracking. The isolated suite uses synthetic recipients and tests the disabled path.

Pin views and impressions use the signed-in ID or an HTTP-only random visitor cookie. The database counts a pin once per viewer per UTC day. The timeline batches impressions after a full second of visibility and flushes on page exit. Only combined searches qualify for the popular queries list. Pin lists and crawler traffic are excluded. Set `CHRONOPIN_TRUSTED_PROXIES` explicitly when deploying behind a proxy.

## Remaining differences

Category pages share cards and filters. The pin reports use common layouts for many technical profiles. In-page playback of legacy third-party embeds and a complete translation of all page copy remain gaps. The visual editor uses browser editing commands, so formatting and undo behavior can vary by browser. The ad selector uses regional storefronts and affiliate tags, with country lookup from a local GeoIP database when configured and language fallback. Holiday ranking, external live product previews and automated ad translation scheduling still differ from the original. External delivery of email, remote image storage, OAuth providers, tile servers and payment services requires separate deployment testing. The page tests never charge a payment method.

## Local verification

From the native crate, run `CHROME_BIN=/path/to/chrome cargo test --bin chronopin pages_browser -- --ignored` to load the Rust form and local browser assets into a temporary headless Chrome profile. The fixture blocks outbound connections and replaces API, notification and subscription calls. It covers rich text, mocked image upload, date line wrapping, measurement, boundary comparisons, thread markers, chart controls, ticker edits, market and stock alerts, simulated event streams and notification read state. The HTTP test in `tests/pages.rs` additionally exercises the guarded database fixture via `tests/isolated.sh`.

Run `cargo test --bin chronopin pages::` from the native crate for slug, escaping, timezone, cursor, parser and semantic candidate tests. A local Chromium smoke test against the development database exercised both timeline directions, scroll restoration, 390-pixel layout, search, pin detail, forecasts and the map with external requests blocked. The test grew from 30 to 230 slots with 12 mounted cards at the final scroll position. This is a functional observation on one dataset and viewport. It does not measure production performance. Verify external media, tiles and signed-in behavior separately.

### Throttled mobile smoke test

A separate local run on Chrome 156.0.8078.47 used a 390 × 844 CSS pixel mobile viewport at device scale factor 3, touch emulation, 4× CPU slowdown, 150 ms network latency and 200,000 bytes per second in each direction. Chrome's cache was disabled. The server had already received requests. The test allowed local GET requests including images and blocked all other traffic. Measurements came from Navigation Timing, Paint Timing and a buffered Largest Contentful Paint observer before scrolling.

| Single homepage navigation | Observed |
| --- | ---: |
| Time to first byte | 364 ms |
| First contentful paint | 872 ms |
| DOMContentLoaded finished | 898 ms |
| Largest contentful paint before scrolling | 936 ms |
| HTML transfer size | 15,566 bytes |

After three jumps to the bottom, the timeline grew from 30 to 105 slots. Seven cards were mounted at the end and the document width remained 390 CSS pixels. Returning to the first slot restored its card. Searching for `company:Apple` returned 25 cards and the first result opened its pin detail. No uncaught page exceptions occurred. The figures cover a single emulated navigation with third-party media excluded. Real devices and production network conditions may produce different times.

On the same release build, 25 page and asset requests, a pin detail and 11 structured filter requests succeeded. The relevance query `/api/pins/search?q=Apple&sort=relevance` returned pin 20732 first with a score of 1.701846, matching the local FAISS score of 0.701846 plus the literal title bonus on the test snapshot.

## Account settings

A signed-in viewer can open `/profile/preferences` or `/profile/notifications` to edit the default refresh interval, language for pin translations, theme, card price preference, reminders, digest and location. The profile links to these settings and `/profile/password`. Each page requires a session, sends private no-store headers and uses same-origin JSON PUT requests to the existing authenticated API. The password form checks confirmation locally. The homepage applies saved language and refresh defaults for signed-in viewers and honors explicit query overrides.

The theme updates in the current browser after saving. Cross-device theme synchronization, automatic device positioning and delivery to a real push endpoint require separate verification. Saving settings requires browser JavaScript. A Chrome test used simulated form values and replaced fetch to check validation, request fields, password clearing and theme application. It made no changes to real accounts. Rust tests check the form markup, selected preferences, escaping and password field defaults.

### Following and blocked accounts

Signed-in users can manage people and companies from `/profile/following` and `/profile/blocked`. Following has a dedicated page linked from notification settings. The legacy route redirected to notifications. Pin details offer follow, unfollow, block and unblock actions when signed in. The browser asks before blocking because blocking ends existing follows. The controls use the authenticated social API. The isolated tests verify that user and company blocks remove affected pins from the timeline and search, and that unblocking restores them. Other feeds require separate checks.

`GET /api/users/{id}/following` requires the caller's own ID. It returns `following`, `total` and `next`, accepts a literal case-insensitive handle substring in `q`, a positive cursor in `after` and a page size in `limit` (default 20, maximum 100). `GET /api/users/{id}` requires sign-in and selects only the original seven public fields. Account deletion is outside these read routes.

All five read queries ran against the isolated test database in a read-only transaction. Synthetic follow records verified cursor behavior, literal underscore matching, exclusion of deleted users and follows and stable totals on an empty page. A Chrome test with simulated requests checked block cancellation, confirmation, methods and failed-action feedback. No real accounts changed.

## Messages

The signed-in inbox at `/messages` renders conversations and handle search results in Rust. A conversation shows the most recent 30 messages and links to earlier pages. Browser actions mark a conversation read, send text or photos, quote replies, report messages and unsend the sender’s own messages. Messages can link to listings. Live events refresh the relevant list, preserve the draft and attachments, and show read receipts. Earlier pages retain their cursor. Presence remains outside this UI.

## Further checks

The disposable database suite in `native/tests/pages.rs` exercises access controls, localization, timeline and search blocks, campaign and translation workflows, stale restaurant edits, previewing the complete catalog, source wiki revisions, offline digest guards, view deduplication, hub replacement rollback and manual conflict edits. It checks the dedicated container hostname before inserting fixtures. Chrome tests with intercepted requests covered registration, pin edits, marketplace images, admin settings, campaign drafts, restaurant edits, catalog previews, translation submission, detail view counts, company hubs, sector overrides, activity previews and source wiki imports. They exercise validation and request construction without changing real accounts or contacting payment services.
