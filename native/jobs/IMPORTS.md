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
