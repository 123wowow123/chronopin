# Local catalog, research and media jobs

Use a disposable copy of the data. The jobs CLI needs DATABASE_URL and reads the explicit input files shown here. Archive IDs refer to the original ChronoPin snapshot. Inspect the selected records before applying an update to a different snapshot.

The data imports below preview by rolling back their transaction unless you pass `--apply`. PostgreSQL sequences can advance even when a transaction rolls back. File exports create a new file. The photo import writes content-addressed objects to the supplied local directory and verifies them before it updates the database. If the transaction fails, unreferenced objects may remain.

| Command | Behavior |
|---|---|
| `products:batch --batch ciders --user-id 150` | Imports the reviewed product records with a local author ID. Other seed batches are awards, mainland and innovation. Matches existing products by source and exact title. Stores tags, merchants, references, awards, blurbs and taste profiles where supplied. Reuses matching companies. Creating new company accounts and publishing to remote servers are outside this command. |
| `products:batch --batch KEY --out NEW.json` | Exports the selected original batch for inspection. The update sets snacks, curate-cider, curate-ice, shelves and exceptional require `--local-ids` to use the old local IDs. The media batch exports candidate URLs for credit review. |
| `products:blurbs --file FILE` | Imports an array of pinId, blurb, optional sourceUrl and optional rating with score, max, source and url. Rejects invalid scores and rolls back the whole batch on failure. |
| `products:review-audit --out NEW.json` | Reports missing, unscored and undated reviews by rubric and lists released pins missing critic reviews. |
| `products:review-replay --file FILE` | Replaces reviews from entries containing table, pinSourceUrl and reviews. Requires an unambiguous live match and preserves existing sentiment for matching URLs. Include expectedReviews for an exact revision check. Existing hand-entered rows are protected. Raw investigation logs and automatic review date research need separate review. |
| `products:pictures-load` | Upserts the bundled competitor catalog. Use `--file FILE` to select a different map of key to name, imageUrl, sourceUrl and pageUrl. |
| `products:picture-upload`, `markets:outcome-photos` | Pass `--file FILE --input DIR --dir STORE --public-url URL`. The URL is the HTTPS base that will serve the thumbnail store. Competitor input is an array with key, name, pageUrl, sourceUrl and file. Outcome input has pinId and photos with file, label, person, authorName, authorUrl and optional kind. Local file paths must stay under the input directory. These commands do not transfer objects to cloud storage. |
| `sales:rows --file FILE` | Imports a map from pin ID to sales figures using the HTTP collection validator. `sales:cars --dir DIR` imports .out.json files, checking each quote and URL against chk.json and requiring two checked figures. |
| `tags:product-lifecycle` | Adds Announced and Released tags for eligible goods and clears premature user-supplied Released tags. |
| `hardware:perf`, `factories:capability`, `hotels:prices` | Apply the bundled hardware, factory and nightly-rate datasets. Optional `--file` selects substitute input. Factory updates check identity and retain hand-entered profiles. Nightly rates skip the two known project budget pins. |
| `models:personality --out NEW.json` | Exports the archived model panels, including 15 translations. With `--apply` the job replaces only panels beginning with AA-PersonalityBench on the five original local pin IDs. |
| `summarize:dump --out NEW.json`, `summarize:set --pin ID --file FILE` | Exports non-deleted pin summaries or updates a reviewed summary from a file. |
| `jobs:thin-drafts --file FILE --ids 1,2` | Checks a minimum of 900 text characters, three sources and citation coverage. Prioritizes cited references up to five references. Preserves credit bullets and an existing series catalog. |
| `jobs:restore-credits`, `jobs:restore-series` | Pass `--file FILE --ids 1,2` with archived pins. Recovers dropped credit bullets or matching Nintendo series catalog entries. |

The integration script `native/jobs/test-entertainment.sh` uses a private PostGIS instance. It includes product replay, rubric evidence, preservation of credits and sentiment, model panels, sales, hardware, nightly prices, photo storage, and invalid-input rollback.

## Photo review

These commands operate on files without a database connection.

1. Run `jobs products:picture-gather --file candidates.json --input DIR` with an existing working directory. The input is an object keyed by competitor. Supply a name and an ordered candidates array with HTTPS image, page and title fields. Alternatively supply a relative file, source and page for a local photo. The tool uses at most the first ten supplied candidates for each missing file. It writes found.json and upload.json in DIR. Keep a separate copy of edits to those generated files.
2. Run `jobs products:picture-sheets --input DIR` to draw up to 30 labeled tiles per JPEG. Add `--only keys.json` with an array of keys for a partial redraw. Numbers refer to sheets/index.json and remain stable across redraws. Set whole to true in the manifest to avoid cropping text. The Rust image encoder and lettering differ from Sharp and Helvetica.
3. Check every crop and source credit. Remove rejected rows from upload.json before passing it to `products:picture-upload`. The image is stored as a 320 × 216 WebP. The gather step expects existing leads. It does not recreate the original search ranking service.

## Evidence and snapshot jobs

- `jobs products:review-dates --audit audit.json --output evidence.json` reads the undated rows from the review audit. It checks metadata and article or review JSON-LD, normalizes quoted text, and records conflicts. A date in the URL or a modification date is insufficient. This is a research report. It does not change reviews or certify publication dates.
- `jobs earnings:annual --out annual.json` reads the local earnings catalog, retains manual entries and looks up eligible companies through Wikipedia and Wikidata. It requires at least three usable years in the current reporting currency. Network failures stop generation. Inspect changes before replacing src/server/data/earningsAnnual.json.
- `jobs models:perf-tiles --file telemetry.json` validates a pinId and tables using the API rules. On apply, it preserves existing charts and replaces the tables. The historical example is in native/src/bin/jobs/imports/telemetry.json. Verify its pin ID in the target database.
- `jobs industry:ornn-row --out plan.json` selects exactly one rental price record. The plan omits other forecasts and BTOS data. Remote publication uses the same options as industry:forecasts:prod and requires explicit apply.
- `jobs markets:contenders --batch eurovision|jayz|spotify` previews archived November 2026 odds, music previews and credits. Use `--pin ID` to remap a pin, which must have the exact market URL. Linked candidates and newer odds are protected. Add `--input DIR --dir STORE --public-url URL` for licensed photos with the names in contests.json. Missing source images are not included. Candidate replacement and photo attachment require explicit apply. A database rollback cannot remove files already saved to storage.
