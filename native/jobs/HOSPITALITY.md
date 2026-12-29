# Restaurant and resort jobs

Use the Rust `jobs` binary with `DATABASE_URL` set to the intended database and `CHRONOPIN_ROOT` set to the checkout. These commands preview changes unless explicitly given `--apply`. Reports supplied with `--out FILE` always create a new file. A report may contain unpublished restaurant research. Keep it private.

## Review catalogs

* `hotels:resort-rubrics` validates the four reviewed resort scorecards and upserts active pins, preserving hand-scored records.
* `hotels:resort-reviews` enriches existing hotel scorecards from 33 source lists. It preserves existing scores, attribution and per-URL sentiment.
* `restaurants:dining-reviews [--file FILE] [--out FILE]` merges 18 review lists into the dining catalog. Only those 18 receive updates and must each have at least three reviews. The expanded catalog contains other restaurants with fewer reviews. The output includes all catalog records. Hand-scored rows are preserved. The separate `restaurants:dining:prod` job handles publication.

The scorecard jobs share the API validator and run in a database transaction. Supplying `--out` exports the inputs after enrichment, including rows skipped because the corresponding pin is absent. The hotel sources are checked into the Rust module as JSON.

## Restaurant guide administration

Use `--base URL` (default `http://localhost:3000`) and either `CHRONOPIN_ADMIN_TOKEN` or `--token-file PATH`. External API origins require HTTPS. For offline previews supply `--snapshot FILE` containing `{"content":[],"specials":[],"pins":[]}` with the corresponding admin response rows. Snapshots cannot be used for publication. Profile writes use revisions and create-only operations. An interrupted sequence of HTTP writes may have partially succeeded. Reload current data before retrying.

* `restaurants:menu-reviews [--file FILE] [--out FILE]` joins the dish review catalog to enabled menus by normalized branch URL and exact dish name. An unmatched review aborts planning. The report contains previous profiles and proposed changes, and is required when applying. Readback checks each edited profile.
* `restaurants:import-guide [--file FILE]` reads `docs/restaurant-china-guides.json` by default. Existing profiles take precedence over new ones. Gallery, tile and special images are deduplicated by URL. Publication checks all photo sources, credits, supplied hashes and dimensions before creating pins, profiles or media links.
* `restaurants:repair-specials [--file FILE]` reads the reviewed San Diego opening evidence. It requires enabled venues, quoted sources and estimated confidence for approximate dates. Archived pins, conflicting dates and ambiguous branches need manual review.
* `restaurants:audit-guides [--region SLUG] [--out FILE]` checks missing pins and suspected verification dates. API mode also paginates five public sections per selected region and reports duplicates, external links, missing photos and failed regions. Snapshot mode covers the record checks only. The audit does not independently recalculate local offer schedules or suggest alternate pin matches.
* `restaurants:check-fallback` runs eight timeline cases using temporary PostGIS tables and rolls back. Use a local database. The isolated test suite invokes the same code.

## Image and catalog jobs

* `restaurants:backfill-media [--file FILE]` checks the reviewed image list, protects unrelated media and updates attributed images and summaries under a transaction advisory lock.
* `restaurants:upload-dishes --input FILE_OR_DIRECTORY [--prefix auto|PREFIX]` prepares WebP images up to 1200 pixels and 240, 640 and 1280 pixel variants. Auto mode uses the containing directory for each venue.
* `restaurants:upload-pins --out FILE` scans local restaurant WebP images and generates updated catalogs. With remote storage and `--apply`, it also rewrites matching local paths in the configured database's Medium rows. There is no separate production database connection.
* `restaurants:upload-specials --out FILE` selects local images referenced by the menus and specials catalogs.
* `restaurants:merge-guides --input DIR --out FILE` reads region directories with optional `openings.json`, `top-photos.json`, `specials.json` and `details.json`. It merges by source URL or top-pick slug and validates special venues. Failed photo downloads stop the merge.

For upload and merge jobs, `--dir DIR` selects an existing local object-store directory. Otherwise the shared media configuration selects Azure or R2. Set `--public-url URL` to the public thumb prefix when it differs from the default Azure origin or the dish CDN. Remote writes verify stored and public bytes. Uploads are content-addressed. The Rust encoder uses lossless WebP, so digests can differ from old lossy encodings. The original image files and repository catalogs are retained. The reports contain the proposed catalogs, and preview URLs are provisional until the uploads have passed readback.

For offline photo checks, `--fixtures DIR` reads each image from a file named by the lowercase SHA-256 of its exact source URL, without an extension. Set `CHRONOPIN_OFFLINE=1` to block outbound requests and require local storage. Local object storage verifies the encoded bytes independently of the public CDN.

Run `cargo test --locked --bin jobs hospitality` in `native`. The offline tests cover source catalogs, branch and revision matching, date evidence, escaping, catalog updates and local rendition readback. The ignored `hospitality_sql_cycle` runs in the isolated test network.

## Menu conversion, activities, locations and travel

* `restaurants:import-special-menu --file FILE [--out FILE]` converts a reviewed branch menu into items, completeness and conditions. The converter respects explicit promotional prices, portions, price reductions, service restrictions and surcharge notices. It drops unpublished prices, excludes regular-only items in mixed menus and limits the item names to 140 words in total.
* `activities:sync-fixes --file FILE [--remove KEY,KEY] [--out FILE]` accepts a JSON object mapping city/slug keys to previous source URLs. Changes use the current activities catalog, city time zone and season window. Only active pins tagged Activities qualify. A removal is a soft delete and accepts a mapped key or an exact URL. All changes share one transaction.
* `places:geocode-missing [--cities Nagoya,Fukuoka,Sapporo] [--country jp] [--suffix Japan] [--snapshot FILE] [--out FILE]` groups active pins with no location by exact address. Offline snapshots map full queries to Nominatim results or use a prior report's `found` map. An online run sends addresses to Nominatim, caches duplicate queries and waits at least 1.1 seconds between requests. Only `--apply` writes locations. The database rechecks the address, ID and missing location. `--cities all` uses multi-part addresses and `--country all` removes the country filter. The address selector checks the last four comma-separated components for named cities. It lacks the full multilingual province and postcode inference of the TypeScript utility.
* `hotels:expand-travel-shelves [--catalog FILE] [--base URL] [--state DIR] [--out FILE]` previews the default 2026-11-22 catalog or a specified batch. Use `--snapshot FILE` with a `pins` array for offline matching. A live run uses one API origin, admin token and the TravelDesk account. Publication requires `--apply`, a private state directory dedicated to that batch and API origin, and a fresh output path. It verifies photos, source identity, attribution links, scorecards, milestones and selected pin fields. It resumes an existing pin only if its recorded origin, source URL and allocated ID match. The output contains proposed `travelResorts` data. The runtime catalog is kept intact. New image uploads use the configured object store. Each API write takes effect separately.
* `hotels:seed-budget-friendly-resorts` preserves the retired seed's failure response. The original fixed IDs collided with unrelated pins and its data was unverified. Use reviewed, source-matched batches instead.
