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

- This module serves reads. It does not implement the author, administrator or moderation writes sharing those paths. Other features such as live Steam readings, model charts, weather and marketplace integrations require separate ports.
- Search filters share the Rust search implementation and its 50,000-ID limit. The map recognizes `within:me` and `within:local` with a 100-mile radius. Other location expressions, nested queries and unusual quoting may differ. Tests here use an anonymous viewer. Signed-in watch results need separate account fixtures.
- Map specials come from enabled data sources. The development-only restaurant preview is omitted. People with the same role sort by lowercase name, which can differ from locale-aware order.
- Public data queries read from PostgreSQL directly. Cache lifetimes, empty fields, error text and some malformed request responses may differ. Place counts rely on the existing address index and do not backfill records while serving requests.
- Calendar files must be present under `$CHRONOPIN_ROOT/src/server/data`. The checked-in holiday dates in `src/api/holidays.json` cover 1986 through 2100. They are a snapshot of the existing calendar rules and holiday library. Update this file if definitions or dates change. The Rust server uses the English names as keys for the existing language files.
