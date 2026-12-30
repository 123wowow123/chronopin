# Advertising in the Rust port

The web binary owns serving, clicks, campaign editing and sponsored copy. The jobs binary owns inventory checks, stocking, title translations, audit reports and the daily tools. Both use the same PostgreSQL schema. The browser still runs scripts for viewport detection, map interaction and campaign forms.

## Serving

- Sponsored campaigns come first in US slots. Daily and lifetime limits, unique viewer preference, admin exclusions and impression updates are checked in PostgreSQL. Paid placements can be paused and moderated. External checkout, cancellation and refunds depend on the billing integration.
- One seasonal product follows when eligible. A pin page uses the pin's UTC date even for past or future holidays. Other slots use 45 days before the event through seven days after its last day. Another seasonal draw fills empty slots. The picker weighs proximity, quality and freshness, shuffles price tiers and excludes duplicate products and variants. The checked-in calendar has year keys from 1986 to 2100. Festival data coverage varies by holiday.
- Regular candidates include the regional programs, pin ads, standalone products and merchant listings. Selection considers relevant tags, brand, chosen products, category diversity, age targeting, permitted profile preferences, relative reward, rating, review count and the slot's trailing 30 days of results. Related choices can reappear when fresh inventory runs out. Map contexts combine up to 40 pins. The performance cache expires in 30 minutes. Inventory is read on demand.
- The browser renders timeline rows, timeline and pin side panels, the pin strip, menu, map strip and guide grids. It uses the existing 16 language catalogs and disclosures. Placement sizing, browser layout, fill counts, refresh timing, button text and navigation differ from the React components. API title translations for chosen and seasonal products require the current title hash. Merchant ads can use matching translated pin titles and pin images.
- eBay watch and sneaker tiles use the original search links. Live previews require the eBay Browse credentials. A miss, blocked request or timeout falls back to the original tile. Requests share a 30-minute cache and can finish after the 1.2-second display deadline. No database connection is held while waiting.
- The original publisher ID and ad unit settings are retained. Google units require an administrator-configured unit, an eligible viewer, an enabled placement and explicit deployment opt-in through `CHRONOPIN_ADSENSE_ENABLED=1`. Offline mode, Global Privacy Control and Do Not Track suppress the integration. The default is off. The original unconditional Google script is omitted. This implementation does not supply a consent manager. Verify consent arrangements before enabling Google units.
- `CHRONOPIN_OFFLINE=1` also suppresses outbound preview and model requests. When enabled by the campaign owner and configured with `ANTHROPIC_API_KEY`, a background task translates missing sponsored copy after create and edit. It rechecks the source text and opt-in before saving and preserves existing edits. It uses `JOBS_MODEL`. It is an in-process task. Interrupting the server can defer completion until the next edit or pending-translations run.

## CLI operations

All write operations below use the configured jobs database unless the translation routing described below explicitly selects an API. The product inputs are canonicalized to amazon.com links and verified against the listing before insertion.

| Command | Function |
| --- | --- |
| `ads:pin list PIN`, `ads:holiday list HOLIDAY`, `ads:products list` | Inspect local inventory |
| `ads:pin add PIN URL`, `ads:holiday add HOLIDAY URL`, `ads:products add URL [CATEGORY ...]` | Validate availability, brand, ratings, reviews and applicable image requirements, then upsert |
| `ads:pin remove PIN ASIN`, `ads:holiday remove HOLIDAY ASIN` | Delete one selected product |
| `ads:pin check [--all]`, `ads:holiday check [--all]`, `ads:products check [--all]` | Read up to 40 listings. Normally selects items older than 11 hours and pin items missing pictures. Confirmed failures are marked broken. Unreadable listings retain their previous facts. |
| `ads:products stock` | Recheck and stock the reviewed snapshot in `src/bin/jobs/ads/products.json` |
| `ads:pin movies [--ids ID,ID] [--max N]` | Look for film merchandise on movie pins needing ads |
| `ads:holiday coverage`, `ads:holiday fill [--holiday ID]` | Count and replenish two entries per budget tier. Includes a 14-day stocking lead and off-season holidays with live pins. |
| `ads:pin titles`, `ads:holiday titles` | Translate pending titles through the model or use `--export FILE` and `--apply FILE` for offline review. Supports locale filtering and limits. |
| `ads:audit-relevance` | Deterministic read-only relevance and count check using the shared US ranking logic |

Listing operations accept `--dir DIR`. This selects archived HTML exclusively. Use `ASIN.html` for a product page, `ASIN.404` to represent a confirmed missing listing, and `search-HEX.html` for search results, with HEX the lowercase SHA-1 of the exact UTF-8 query. A missing page counts as unreadable. Daily tools use `CHRONOPIN_AD_FIXTURES` to select the equivalent directory. When the autoTranslate setting is enabled, successful pin and holiday updates also translate missing titles into the languages configured in multilingual. This step runs after the listing transaction commits. A translation failure leaves the listing eligible for the next titles run. The Rust transport does not shell out to curl. Legacy `--curl` prints a compatibility notice. Search matching, malformed pages, retries, movie title cleanup, HTTP redirects and provider availability can produce different shortlists. The 38 shop definitions and reviewed product list are bundled snapshots. Automated shortlists still require human review for relevance and restrictions.

## Daily tools and translation routing

The inventory tool implementations include `pin_ads`, `holiday_ads`, `add_pin_ad`, `add_holiday_ad`, `remove_pin_ad`, `remove_holiday_ad`, `pin_ads_check` and `holiday_ads_check`. The pin check additionally refreshes products, tries up to six movies and lists upcoming pins needing placements. The holiday check also stocks and reports coverage.

`pending_ad_translations` and `save_ad_translations` use the local database by default. `CHRONOPIN_JOBS_ORIGIN` selects an authenticated API with `CHRONOPIN_ADMIN_TOKEN`. Production publishing requires `CHRONOPIN_PUBLISH_AD_TRANSLATIONS=1`, `JOBS_PROD_BASE` and the separately configured `CHRONOPIN_PUBLISH_TOKEN`. The tools send only source hash and translations and cannot re-enable an opted-out campaign. Remote updates and local run logging are separate operations. Offline mode prevents both API paths.

## Verification

The Mac Rust test run passed 12 web advertising tests and seven jobs advertising tests. Browser assets passed JavaScriptCore syntax checks. The isolated HTTP test in `tests/ads_season/mod.rs` covers a Christmas pin, locale fallback after a title edit, click and impression attribution. The disposable jobs test in `jobs/test-ads.sh` covers archived products, coverage reports, listing refresh, unreadable pages, confirmed 404s and removal. Both integration scenarios passed in the disposable stack. The supplemental title cleanup and automatic translation logic has unit coverage for movie title selection and was not exercised against a live model. Unit tests and syntax checks do not establish live provider compatibility or end-to-end payment behavior.
