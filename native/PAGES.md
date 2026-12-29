# Chronopin public pages

Axum renders the timeline, pin details and search results on the server. CSS, browser scripts, the logo and the Leaflet distribution are embedded at compile time. Rebuild the binary after editing assets. The server and asset build need no Node runtime.

## Routes and behavior

- `/` accepts timeline filters and renders pin cards grouped by day. The previous and next links work without JavaScript. With JavaScript, `/timeline-fragment` loads more rows on either side. The browser keeps measured slots and serialized markup for offscreen cards. Active DOM and media use stay small, while retained markup grows with scroll distance.
- `/pin/{id}` and `/pin/{id}/{slug}` use canonicalized titles. The card view includes source links, metadata and social actions.
- `/search`, `/api/pins/search` and `/api/search` share a parameterized PostgreSQL query. See `/search-guide` for filters. Results use offset pagination. The JSON response counts pins in the returned page. Watch searches require a session and include predicted releases from followed companies.
- `/map` uses local Leaflet code, GeoJSON from the application and remote basemap tiles. Pin media may depend on external hosts.
- Additional pages include company, person and tag directories and details, forecasts, day in history, category feeds, login, profile, contact, about, privacy and terms.

## Search configuration

Set `FAISS_URL` to the base URL of the existing embedding service to enable semantic matches. The server sends free text to `/faiss/search` using model `both`. Set `FAISS_MAX_HITS` to control the candidate count, default 100 and range 1–500. Without a configured service or on connection, timeout or decoding failure, PostgreSQL still matches literal text. The HTTP timeout is eight seconds. PostgreSQL applies structured filters and excludes deleted pins. Relevance adds a literal title bonus to the vector score. Date ordering is available separately. Search candidates, scoring and pagination can differ from the legacy service, especially for mixed OR queries whose text shares one embedding.

## Remaining differences

This covers a subset of the original pages. Category feeds use shared card listings. Dedicated analytics, rich editing, admin screens, full account management, saved searches, map drawing, full localization and advanced query recipes still need parity work. The page chrome is English. Pin translations depend on the requested language and stored translations. Full parity of authenticated workflows and responsive layouts requires further verification.

## Local verification

Run `cargo test pages::` from the native crate for slug, escaping, timezone, cursor, parser and semantic candidate tests. A local Chromium smoke test against the development database exercised both timeline directions, scroll restoration, 390-pixel layout, search, pin detail, forecasts and the map with external requests blocked. The test grew from 30 to 230 slots with 12 mounted cards at the final scroll position. This is a functional observation on one dataset and viewport. It does not measure production performance. Verify external media, tiles and signed-in behavior separately.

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

The theme updates in the current browser after saving. Cross-device theme synchronization, automatic device positioning and full notification delivery remain outside this page implementation. Saving settings requires browser JavaScript. A Chrome test used simulated form values and replaced fetch to check validation, request fields, password clearing and theme application. It made no changes to real accounts. Rust tests check the form markup, selected preferences, escaping and password field defaults.

### Following and blocked accounts

Signed-in users can manage people and companies from `/profile/following` and `/profile/blocked`. Following has a dedicated page linked from notification settings. The legacy route redirected to notifications. Pin details offer follow, unfollow, block and unblock actions when signed in. The browser asks before blocking because blocking ends existing follows. The controls use the authenticated social API. These controls alone do not hide pins in every feed.

`GET /api/users/{id}/following` requires the caller's own ID. It returns `following`, `total` and `next`, accepts a literal case-insensitive handle substring in `q`, a positive cursor in `after` and a page size in `limit` (default 20, maximum 100). `GET /api/users/{id}` requires sign-in and selects only the original seven public fields. Account deletion is outside these read routes.

All five read queries ran against the isolated test database in a read-only transaction. Synthetic follow records verified cursor behavior, literal underscore matching, exclusion of deleted users and follows and stable totals on an empty page. A Chrome test with simulated requests checked block cancellation, confirmation, methods and failed-action feedback. No real accounts changed.

## Messages

The signed-in inbox at /messages renders conversations and handle search results in Rust. Opening a conversation shows the last 30 messages and links to earlier pages. Scripted actions mark the latest page read, send text, report messages and unsend the sender's own text. Refresh to see new messages. Presence and push events, media upload and display, reply composition, and listing cards remain open. The HTTP API can return reply context and listing data, accept authorized existing image references and clear them on unsend. Removing an underlying object from storage is separate work.
