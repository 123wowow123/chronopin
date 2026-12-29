# Native jobs CLI

From the repository root, build the Rust executable and set the database explicitly. The CLI reads the environment without loading .env files. Only use it on a trusted local network. Its PostgreSQL client uses NoTls. Most commands require DATABASE_URL, including search commands that read a seed file. Help, `warm`, `restaurants:specials`, activity photo jobs, `images:prepared`, `favicon:build`, `on-this-day:build`, specialty day tools, `okf:lint --dir` and `wiki:prod` run without a database connection.

```sh
cargo build --locked --release --manifest-path native/Cargo.toml --bin jobs
export CHRONOPIN_ROOT="$PWD"
export DATABASE_URL='postgres://postgres@127.0.0.1:5432/chronopin_test'
native/target/release/jobs --help
```

The following commands run as arguments to the jobs executable. Never run development operations on a live database. Set CHRONOPIN_ENV=production on production hosts. A value of production or prod in CHRONOPIN_ENV, APP_ENV or NODE_ENV blocks schema resets, snapshot restoration, estimated-location checks and e2e operations.

## Database maintenance

| Command | Behavior |
| --- | --- |
| `create:db` | Runs numbered files in scripts/db/schema in filename order under an advisory lock. Commits each migration together with its schemaMigrations entry and any PinBaseCache rebuild. Migration 0148 loads 5 restaurant JSON files from src/server/data, preserving existing records. |
| `db:reset` or `create:db --reset` | **Drops the public schema and its contents** and applies all migrations. A failure can leave a partially rebuilt development database. |
| `db:check-pin-cache` | Compares the tag and base caches against their views and fails on drift. Use `--fix` to refresh affected IDs or `--rebuild` for both full tables. Checks the repaired result. |
| `db:check-estimated-location` | Exercises the installed function using a temporary table and rolls back. It does not replace the function or the live trigger. |
| `backup:tables [--dir PATH] [--only Pin,User]` | Saves a consistent database snapshot, excluding generated caches and PostGIS reference data. The default folder is scripts/backup/tables. In containers use a writable mounted directory via `--dir`. Treat the contents as secrets because they include credentials and private messages. Each run writes new timestamped gzip JSON Lines files, then replaces manifest.json. An incremental run updates just the named tables. Retire older files separately when safe. |
| `backup:tables --restore [--dir PATH] [--only Pin,User]` | For a migrated development database and a trusted snapshot. Requires permission to set session_replication_role. Reads the existing manifest format, skips schemaMigrations, rejects missing explicit selections, merges common writable columns, preserves conflicting rows, adjusts sequences and rebuilds caches. Foreign keys and triggers are disabled during insertion, so restore related tables together. |

## Curated development data

These commands are disabled in production. Imports default to `scripts/backup`. In a container, mount the input directory and pass its path with `--dir`. Use trusted data in a freshly migrated disposable database. Inserts run with normal triggers and constraints. A database error rolls back data changes, although PostgreSQL sequences may still advance.

| Command | Behavior |
| --- | --- |
| `create:data [--dir PATH]` | Imports the calendar and core datasets, preferring seedUsers.json when present, followed by available private, source, stock, person and translation files in one transaction. |
| `db:refresh [--dir PATH]` | Migrates first, then performs the full import. An existing populated database fails the emptiness check. |
| `init:shebang [--dir PATH]` | Runs db:refresh and then **resets and repopulates FAISS** from seedPins.json. A failed index update leaves the database import committed. |
| `create:data --only calendar [--dir PATH]` | Adds US federal holiday markers for 1986–2100, excluding substitute dates, plus the five astronomy and religious marker JSON files. Matches existing rows by title and instant. Holiday names use fixed English labels. |
| `create:data --only public [--dir PATH]` | Requires empty User, Company and Pin tables. Loads seedUsersPublic.json using a public field allowlist without passwords, seedCompanies.json and seedPins.json. Handles nested media with per-pin weights (default 1 for older files), merchants, ratings, references, likes and favorites. Loads available comments, reactions, follows, blocks, watches, disinterest, duplicate pairs, AI feedback, updates, tags, paths, places, series, event details, candidates, competitors, sentiments, product pictures and executives. Rebuilds pin caches. |
| `create:data --only translations [--dir PATH]` | Imports contiguous seedTranslations.001.json.gz parts, or the older single compressed or plain JSON file. Existing translations win on conflict. |
| `backup:data --only translations --dir NEW_DIRECTORY` | Exports a repeatable-read snapshot of PinTranslation rows for retained pins in gzip JSON arrays of up to 20,000 rows. Choose a new output folder. A failed export may leave incomplete files. |
| `create:data --only sources\|stocks\|people\|private [--dir PATH]` | Loads one group into an existing database. Sources includes optional gzip text, source wikis and lint history. Stocks covers relations, tickers and their price snapshots. People includes earnings, contributions, properties, trips, matters, phases, notes, links, holdings, districts, committee seats, trades and campaign records. Older exports omit some groups. Private loads listings and messages against existing accounts. |
| `backup:data [--only public\|sources\|stocks\|people\|private] --dir NEW_DIRECTORY` | Creates a private directory and a repeatable-read export. Without --only it includes all scopes, seedUsers.json, translations and calendar files from scripts/backup (override with `--calendar-dir DIR`). Private alone exports listings and messages. A .incomplete marker prevents imports of failed exports. |

The four seed commands accept the original per-file options. Explicit paths are relative to the working directory. Plain JSON and gzip are recognized by the extension. On export choose a new directory and fresh filenames. Calendar overrides select inputs for the full export. It writes those five files under their standard names. Translation series require a name ending in .json or .json.gz, such as `--translationfile /exports/words.json.gz` for words.001.json.gz and following parts. Reuse the same overrides on restore. The output directory’s .incomplete marker covers the entire export, including overrides.

<details>
<summary>Per-file seed options</summary>

| Flag | Default filename |
|---|---|
| `--pinfile` | seedPins.json |
| `--userfile` | seedUsers.json |
| `--publicuserfile` | seedUsersPublic.json |
| `--commentfile` | seedComments.json |
| `--commentreactionfile` | seedCommentReactions.json |
| `--followfile` | seedFollows.json |
| `--companyfollowfile` | seedCompanyFollows.json |
| `--userblockfile` | seedUserBlocks.json |
| `--threadwatchfile` | seedThreadWatches.json |
| `--messagefile` | seedMessages.json |
| `--listingfile` | seedListings.json |
| `--notinterestedfile` | seedPinNotInterested.json |
| `--companyblockfile` | seedCompanyBlocks.json |
| `--duplicatefile` | seedPinDuplicates.json |
| `--aifeedbackfile` | seedAiFeedback.json |
| `--updatefile` | seedPinUpdates.json |
| `--sourcefile` | seedSources.json |
| `--sourcetextfile` | seedSourceTexts.json.gz |
| `--stockfile` | seedStocks.json |
| `--tagfile` | seedTags.json |
| `--flightpathfile` | seedFlightPaths.json |
| `--placefile` | seedPlaces.json |
| `--eventinfofile` | seedEventInfo.json |
| `--candidatefile` | seedCandidates.json |
| `--competitorfile` | seedCompetitors.json |
| `--seriesfile` | seedSeries.json |
| `--translationfile` | seedTranslations.json.gz |
| `--sentimentfile` | seedPinSentiments.json |
| `--productpicturefile` | seedProductPictures.json |
| `--executivefile` | seedCompanyExecutives.json |
| `--personfile` | seedPeople.json |
| `--companyfile` | seedCompanies.json |
| `--aphelionfile` | aphelion.json |
| `--equinoxfile` | equinox.json |
| `--perihelionfile` | perihelion.json |
| `--solsticefile` | solstice.json |
| `--religiousfile` | religiousDays.json |

</details>

Treat **all exports as sensitive**. Full exports include credentials, private information and conversation contents. Public exports omit account credentials but include social activity and editorial metadata. Never publish the directory. Exports exclude e2e accounts and associated data. Public user imports never create default passwords. Supply seedTags.json for category metadata. Inserts preserve conflicting rows. The people import recompiles derived wikis from stored facts and sources. Input files are parsed in memory, so allow space for the largest JSON file or source text archive. A full synthetic export and import and a 200-pin sample from the repository have passed. Compatibility with the entire checked-in dataset remains unverified.

## Daily jobs

- `jobs:run --job news --prepare --out PATH` opens a manual JobRun and writes its instructions and MCP configuration. Use a fresh output path. The config launches this binary and inherits DATABASE_URL from the MCP host. It contains no credential. For one prepared run use `jobs:run --finish ID [--report PATH]` to close it.
- `jobs:run --all [--jobs midnight,news] --prepare --out PATH` prepares one prompt and config. The session calls begin_job and finish_job for each selected job. The configured order wins. The CLI checks for another open run, and closes runs older than three hours as failed on the next claim.
- `jobs:mcp --run ID` serves one open job over newline-delimited JSON-RPC. Use `--follow` to follow the latest open run, or `--all [--jobs A,B]` to control a batch. Local clients have database privileges through these tools, so use only with trusted clients.
- `jobs:run --job ID [--driver auto|api|session]` or `jobs:run --all [--jobs A,B] [--driver auto|api|session]` initiates real external model calls. Those may incur charges and send job prompts, documents and tool results to the provider. The API driver uses ANTHROPIC_API_KEY, JOBS_MODEL and the original cost estimate with JOBS_MAX_USD (default 20, checked between turns). The session driver uses CLAUDE_CODE_BIN or the native claude command and the current login. Auto tries a configured key first. Tests avoid all external model calls.
- [Daily runner](DAILY.md) lists configuration and replay fixtures for the 89 job tools, two full-session controls and one-shot scheduler. The driver processes calls serially. Offline mode allows local preparation, fixture reading and manual completion. It disables paid model and session drivers.

## Search

Set FAISS_URL to the intended service base. CHRONOPIN_OFFLINE=1 blocks index writes. The CLI adds /faiss. Every search operation accepts `--dry-run` to count inputs without making a request. Seed commands use scripts/backup/seedPins.json or `--pinfile PATH`. Mount the file explicitly in a container.

| Command | Behavior |
| --- | --- |
| `create:search` | Upserts the seed pins. |
| `search:index:db` | Upserts live database pins. |
| `delete:search:pins` | **Clears the entire index.** |
| `search:refresh` | Clears and repopulates from the seed. |
| `search:refresh:db` | Clears and repopulates from live rows. |

Index changes are not transactional. Retry a failed refresh with the appropriate upsert command. FAISS remains a separate service.

## People

- `people:apply FILE... [--dry-run]` validates JSON arrays of profiles and replaces the supplied child collections in one transaction. Omitted collections stay in place. An explicit empty collection clears it. Existing impact assessments survive matching contribution refreshes. The dry run validates rows without checking database constraints.
- `people:gap FILE... [--dry-run]` fills missing education and appends sourced earnings for matching IDs and names. `people:radar FILE... [--skip-hosts A,B] [--dry-run]` adds checked matters and fills missing phase axes. Both rebuild the profile locally. Dry runs count matched profiles. These importers omit notifications and external enrichment.
- `people:link-pins [--dry-run]` matches exact person names to tags on live pins, ignoring case. The preview includes existing links.
- `people:notes FILE... [--topic legal] [--date YYYY-MM-DD] [--coverage partial] [--dry-run]` reads JSON arrays of research notes. It matches id and name, normalizes whitespace, detects weak coverage, and upserts one note per person and topic.
- `people:add-assessed FILE... [--dry-run]` adds hand-researched contributions with HTTPS sources and impact evidence. `people:assess FILE... [--dry-run]` updates existing ones by person name or wiki URL and contribution reference or title. Both skip ambiguous matches and unusable evidence. Changed profiles are recompiled in the same transaction.
- `people:wiki [--id ID | --all] [--dry-run] [--out PATH]` compiles missing or selected profiles and can export a Markdown bundle. It retains dates for existing citations. It uses stored phases, without generating missing overview scores. Its Markdown layout differs from the original. Add `--sources [--limit N]` to process pending cited URLs across all people. The default limit is 100,000. It counts missing pages first, uses ANTHROPIC_API_KEY for model drafts and rebuilds profile pages after saving sources. This can incur model charges. Use `--dry-run` to count without calling providers or `wiki:export` and `wiki:apply` to review manually.
- `people:oge-transcribed [--person NAME] [--file PATH] [--dry-run]` loads an array of transcribed executive disclosure reports. Defaults to the original local transcription file and person name. The local loader keeps identical filings and refuses shorter replacements. It sends no watcher notifications.
- `people:apply --prod --base HTTPS_ORIGIN [--only SLUG,SLUG] --dry-run` validates the selected local profiles and prints their slugs. Without `--only` it selects every local profile. Remove `--dry-run` to send each validated profile to the destination. The command uses a consistent local snapshot and leaves local rows untouched.
- `people:terms` and `people:oge-transcribed` accept `--prod --base HTTPS_ORIGIN`. Term corrections compare the remote directory to local IDs and names before posting. Disclosures use the remote ID of an exact, unique name match. The terms job requires `--apply` to send. The disclosure job sends unless `--dry-run` is present. For a disconnected preview replace the origin and credentials with `--people-file FILE --dry-run`, where FILE holds a saved array of people with id, name and optional leftOfficeDate.
- Remote people requests require `--token-file FILE` or CHRONOPIN_ADMIN_TOKEN. Each request commits independently. A failure may leave a partially published batch. Remote writes were not tested.

## Thumbnails and prepared images

Use `--dir DIRECTORY` for an existing, trusted local folder containing original thumbnails. Without it the jobs use the existing Azure `thumb` container from `AZURE_STORAGE_CONNECTION_STRING`, or the R2 bucket under `thumb/` with the same environment variables as the web process. Set `CHRONOPIN_OFFLINE=1` to require local files and prohibit downloads. All uploads are read back and verified against storage. Public CDN delivery is untested.

- `thumbs:pull [--restaurants] [--dry-run]` copies missing originals, small copies and avatars from public Azure into Azurite or the local directory. Restaurant mode restricts the pin set and excludes avatars. A dry run checks the destination only.
- `thumbs:small [--dry-run]` makes missing 160×108 JPEGs in `s/`. `thumbs:cards [--pin-ids A,B] [--dry-run]` creates missing 960×600 JPEGs in `card/v1/`. Both honor EXIF orientation and flatten onto white. Portrait cards use the label detector. Landscape crops are centered. The cards query checks live pins and links because Medium has no deletion timestamp.
- `images:prepared [--prefix root,restaurant-dishes/city] [--limit N] [--concurrency 1] [--prune] [--dry-run]` writes missing or stale WebP sizes at 240, 640 and 1280 pixels wide without enlargement. It needs no database. Defaults to root and all supported restaurant and landing folders. It reports orphans and deletes them only with `--prune`. The limit applies separately to originals and removals. Choose 1–4 concurrent operations.

Encodings differ from Sharp. WebP output is lossless. AVIF input is unsupported and reported as a failure. Image limits are 32 MiB, 16,000 pixels per side and 40 megapixels. These jobs expect preconfigured storage. They do not provision containers or fetch credentials from Azure CLI.

## Forecast panels and pin tags

- `industry:forecasts [--dir DIRECTORY] [--dry-run]` reads `forecasts.json` and optional `btos.json` in `scripts/industry`. It validates labels, sources, projections and dated editions before committing the batch. A dry run validates without changing database rows or sequences.
- `industry:ramp [--file JSON_PATH] [--dry-run]` refreshes volume, spend and Sunday prices in one transaction. Local input has `tokenVolumes` and `tokenPrices` arrays from the two feeds. Maker totals exclude per-model records.
- `industry:ornn [--file JSON_PATH] [--dry-run]` merges daily GPU rental prices, retaining older observations. Input maps the Ornn model name to a response with a `data` array of `timestamp` and `index_value` fields. Launch links use live local pin IDs.
- `industry:btos [--file National.xlsx] [--dry-run]` reads the national workbook and extracts the two AI-use survey questions by reference date.
- The three refresh commands fetch their respective public datasets when no file is supplied. Use `CHRONOPIN_OFFLINE=1` to require files. They reject all-zero series with three or more points, and changes outside 1/20 to 20 times the previous nonzero value. They update only the configured database. No remote admin writes occur. Live provider responses were not tested.
- `tags:sync [--pin ID]... [--dry-run]` detects award names, nominations and market links on live pins and replaces only the non-category auto tags. A dry run prints derived names and counts. User tags survive. Each batch of 200 pins commits separately.

## Translations and sponsored listings

- `translations:sync [--pin ID [--force]] [--locale fr,es] [--limit N] [--dry-run | --export NEW_PATH]` selects live pins missing current, complete translations. The JSON export includes source hashes and per-language states. After an edit, `changed` lists fields to translate again if previous field hashes exist.
- `translations:sync --apply PATH` consumes an array of objects with `pinId`, `locale`, `sourceHash` and translated fields. The hash is mandatory. The importer keeps omitted fields if their source hashes and content structure still match. It rejects stale rows. The CLI does not clear web caches.
- `ads:pin list PIN_ID`, `ads:holiday list HOLIDAY` and `ads:products list` print local listings. Pin and holiday commands support `remove ID ASIN`. See [advertising jobs and verification](PARITY-ADS.md) for listing checks, stocking, archived fixtures, daily tools and translation routing.
- `ads:pin titles` and `ads:holiday titles` support `--locale fr,es`, `--limit N` and `--export NEW_PATH`. `titles --apply PATH` consumes arrays with `pinAdId` or `holidayAdId`, `locale`, `title` and `sourceHash`. A renamed listing needs a fresh translation.
- With no dry run, export or apply flag, the translation commands request structured output from Anthropic using `ANTHROPIC_API_KEY` and optional `JOBS_MODEL`. This may incur charges. `CHRONOPIN_OFFLINE=1` disables model calls. Live model calls have not been tested. No remote publishing is performed.

## Committees and legal research

- `people:committees [--seats] [--sectors] [--names] [--dir PATH] [--dry-run]` refreshes all three groups by default. Seats load congressional committee membership matched by Bioguide ID. The replacement is transactional and aborts if no memberships match. Manual sector overrides take priority. Sectors load SEC SIC data for missing tickers. Each successful ticker commits independently so failed submissions can be retried. Names classify holdings by ticker or asset name. This step can update prior asset classifications.
- To run offline supply a directory containing `committees-current.json`, `committee-membership-current.json`, `company_tickers.json` and each matched submission as `CIK0000000123.json`. Otherwise seats and sectors use public feeds even during dry runs. Configure `SEC_USER_AGENT` with contact information for online SEC access. The live endpoints were not tested.
- `people:sweep --out DIRECTORY [--date YYYY-MM-DD] FILE... [--dry-run]` matches official-list JSON records to database names, resolving names by nickname, state and full spelling where possible. It produces five review files for matches, unmatched names, ambiguous names, matters and notes. A charged case is included only in `doj.json`. Notes identify the actual input files and explicitly mark partial coverage. No database edits occur. The job refuses to overwrite existing output.

## Activities and restaurant catalogs

- `activities:seed [--cities austin,chicago] [--dir PATH] [--dry-run]` validates the full seasonal activity catalog and photo manifest from `src/server/data`, then imports the selected cities under the existing `@TravelDesk` user. It resolves local dates in each city, preserves live pins matching the activity URL and attaches photos only to pins without media.
- `restaurants:seed [--regions san-diego] [--user-id ID] [--no-specials] [--dry-run]` uses the same importer as the Rust admin route. It requires a live curator account and defaults to `FoodDesk`. The CLI operates with database credentials. Missing image dimensions are fetched from trusted storage before insertion. No media fetches occur in a dry run.
- `restaurants:specials:seed [--dir PATH] [--dry-run]` validates the specials and menu catalogs, adding only new venue keys. The import keeps edited and disabled venues. `restaurants:special-pins [--region SLUG] [--dry-run]` always reports branches whose opening evidence needs review. It never invents dates or creates pins.
- `restaurants:specials list|get|create|update|enable|disable` manages venues with `CHRONOPIN_ADMIN_TOKEN` via the authenticated Rust API. Use `--url BASE` (default http://localhost:3000), `--region SLUG` to filter, `--id ID` except for list and create, `--file JSON_PATH` for create and update, and `--revision N` for enable and disable. Remote URLs must use HTTPS. API calls are disabled in offline mode. Only URL and request validation have been tested for remote management.

## Trader positions and reference wikis

- `user-wiki:build [--user ID]... [--out NEW_DIRECTORY]` builds private preference profiles. Default selection covers active users with pin interactions. An unfiltered export includes every stored page for active users. The output contains private viewing history. Use a new directory in a private location. The command requests owner-only directory permissions and refuses existing paths. Markdown wording and sorting may differ from the original.

- `traders:seed [--file PATH] [--prices] [--dry-run]` imports the 29 archived disclosures for three followed traders, or a JSON array of positions. It validates dates, sources, actions, tickers and instruments. Existing moves are skipped. Prices quoted in the original research take priority. Optional `--prices` looks up missing entries using the prior 30 days of Nasdaq data. A dry run validates inputs only. Daily tools `trader_positions_status` and `save_trader_positions` list recent disclosures and add up to 30 local positions per call. No push notifications or production requests occur.
- `companies:wiki [--id ID] [--dry-run]` compiles company profiles from the local facts, including leadership, sector data, disclosures and oversight links. `gov:wiki [--committees] [--filings] [--dry-run]` compiles committee and disclosure pages, both by default. The pages contain Markdown and OKF metadata. The wording and formatting differ from the previous implementation. Oversight matches use current committee seats and identify questions for review.

## Model release threads

Run `threads:models` for a preview, then `threads:models --apply` to update parent IDs in one serializable transaction. It finds predecessor pins from the same company and model line, ordered by time, version and ID, excluding later versions, descendants and confirmed duplicates. It preserves replies to other lines and leaves cached pages to expire. Preview before applying because title matching is heuristic. The Rust patterns can differ on punctuation and unusual aliases, and skip existing parents appearing later in chronological order. Re-run the preview after a serialization conflict.

## References and job history

- `references:list [--below 2]` selects active pins with fewer references than the threshold. `references:reasoning:list` selects references with missing reasoning. Both support `--batch 0 --of 1` for zero-based round-robin partitioning and `--out PATH` for JSON output.
- `references:apply --id ID --file PATH` accepts an array of candidates with url, confidence and optional title, publishedDate, startDate, endDate and reasoning. Use `--refs JSON` instead of a file for inline input. Deduplicates URLs, keeps scores from 70 through 100, limits the total to five references and resolves source and reference dates transactionally. Timed events use `--time-zone America/Los_Angeles`, TZ or UTC in that order. This port preserves existing reference IDs. It does not invoke the web application's downstream notifications.
- `references:reasoning:apply --file PATH` or `--items JSON` accepts an array of objects with id and reasoning, filling missing values only.
- `wiki:mark-unusable --dir PATH [--dry-run]` reads results/wikis/ID.json verdicts with an unusable field. It marks links failed only while their wikiVersion is still zero.
- `jobs:export ID` prints a run's actions and attributable sentiment rows to stdout.

## Disposable end-to-end fixtures

Use a test database and disposable credentials only.

- `e2e:product-pin` prints a suitable product pin ID.
- `e2e:setting get KEY` returns a setting's full value, author and time, or null. `e2e:setting put KEY JSON` restores the captured row, deleting it when JSON is null.
- `e2e:admin EMAIL` promotes a test account. `e2e:verify-link EMAIL` generates its confirmation link using SESSION_SECRET. Both require the e2e-...@example.com pattern.
- `clean:e2e [--dry-run]` removes test accounts and related rows. FAISS cleanup runs after commit. A missing or unavailable FAISS service leaves a warning and requires later reindexing.

## Verification and remaining work

```sh
cargo test --locked --release --manifest-path native/Cargo.toml --bin jobs
docker build -t chronopin-postgis:17 Docker/postgis
# Point to a Linux-musl binary suitable for the local Docker architecture
JOBS_BINARY=/absolute/path/to/linux/jobs sh native/jobs/test.sh
JOBS_BINARY=/absolute/path/to/linux/jobs sh native/jobs/test-entertainment.sh
```

The integration script also accepts a Cargo volume containing target/release/jobs through CARGO_VOLUME (default cp-native-build). It creates a private network, scratch data volume and tmpfs PostgreSQL instance, then removes them. It ignores the caller's database URL and never contacts a live search service. Tests cover migration replay, model thread selection and idempotence, cache repair, reference edits, wiki safeguards, fixture cleanup, job export, index dry runs and backup restoration of numeric, BC date, spatial, generated and serial fields. The congressional fixtures check duplicate disclosure rows with missing minimum amounts, a filing replay, FEC committee and opponent data, a Senate report and a quarterly deadline that has already run. The separate entertainment suite checks offline media and commerce jobs.

See the [command inventory](INVENTORY.md) for the exact migration scope. The inventory separates names from behavior coverage. Some jobs support reviewed files only. Deployment remains outside this binary.

## Company enrichment

Use `companies:marketcap`, `companies:local-names`, `companies:describe` and `companies:logos` with optional `--all`, `--id ID`, `--file FILE` or `--dry-run`. The dry run counts eligible rows without contacting providers. By default the market cap job reads Nasdaq summaries for listed companies checked at least seven days ago or never checked. Other jobs check each company once. The CLI processes records individually, leaving failed network lookups eligible for retry. Use `--all` to override the age or previous lookup filter.

Supply a JSON object keyed by company ID to replay responses instead of using the network. Unlisted IDs are skipped. Each record can include these fields.

- `marketCap` contains the Nasdaq response with `data.summaryData.MarketCap.value`. Missing or invalid values preserve the previous market cap.
- `wiki` is the English Wikipedia page with `title` and `extract`. The first two sentences are limited to 300 characters. Abbreviation handling differs from the earlier splitter.
- `entity` is the Wikidata object with `labels`, `aliases` and `claims`. Set it to null when no entity exists. Local names use the twelve language variants in the original importer.
- `image` is the Commons imageinfo item with thumbnail dimensions and URL. Logo lookup prefers the existing website or the official site from Wikidata, then a square or near-square Commons image. It builds a favicon URL without fetching arbitrary home pages or verifying that the favicon exists. A missing result preserves an existing logo.

## Source wiki exchange

- `wiki:export --out NEW_DIRECTORY [--pin ID]... [--limit N] [--retry-failed]` exports pending, cited source pages with cached text. The directory contains the editorial prompts, one JSON file per source under `wikis/` and a matching `results/wikis/` directory. Export skips missing text and does not fetch sources, sync links, write summaries or run contradiction checks.
- `wiki:apply --dir DIRECTORY [--by ACTOR] [--rewrite] [--dry-run]` validates result files from `results/wikis/`. Use a producer and version separated by a slash, `human:NAME`, or `process:NAME`. The default is `process:manual-import`. Only cited pages can be saved. Unusable results are left for `wiki:mark-unusable`. By default existing versions are skipped. A batch is applied in one transaction. Dry runs check the schema and actor without writing. Separate summary and contradiction results are unsupported and stop the import.

## Activity photos

- `activities:photos` looks for Open Graph or Twitter preview images on activity source pages. It checks the original and redirect addresses before fetching. Automatic picks require at least 700 by 400 pixels. Repeated image URLs are discarded from the new batch to avoid shared banners. Existing manifest entries are preserved.
- `activities:photos:import FILE...` handles JSON arrays with `key` (city/slug), HTTPS `imageUrl`, HTTPS `pageUrl` and `credit`. It accepts a local `file` path for an already downloaded image. Imported pictures require at least 800 by 450 pixels. The job skips duplicated WebP hashes.
- Both commands accept `--catalog DATA_DIR` for activities.json and activityPhotos.json, `--dir LOCAL_DIR` for local storage, and `--prefix PUBLIC_URL` for the public thumbnail directory. The defaults use src/server/data, configured thumbnail storage, and NEXT_PUBLIC_THUMB_URL_PREFIX or the Azure public thumb URL. Set an explicit prefix for local fixtures. A `--dry-run` still reads and decodes input images, including network downloads where required, without uploading or changing the manifest. Use CHRONOPIN_OFFLINE=1 with local files to prevent network access.
- The packaged catalog is read-only. Use a writable directory with `--catalog` when applying. Imports reserve activityPhotos.json.part before uploading. If an interrupted run leaves that file behind, verify that no other import is running and inspect it before removing it.
- The jobs resize to a maximum width of 1,600 and use lossless WebP. They validate stored bytes through the configured storage backend, without checking public CDN delivery. Automatic lookup is sequential and omits provider-specific retries. Review failed downloads and the new manifest before running `activities:seed`.

## Threads and public directories

- `threads:prequels [--ids ID,ID] [--apply] [--file FILE]` finds earlier pins for the same MyAnimeList work or one of its prequels. It looks up AniList relationships in pages of 50 with a 12-step limit and preserves unrelated replies. The file option accepts a combined array of AniList media records with relation edges or the GraphQL response object. Only `--apply` updates parent IDs.
- `people:terms [--dir PATH] [--apply]` reads legislators-current.json and legislators-historical.json from the supplied folder or the congress-legislators project. It corrects leave dates more than 30 days early and adds absent former legislators who left in 2015 or later. See the people publishing flags above for remote comparisons.
- `people:netizens [--file FILE] [--save]` matches the curated creator list against English Wikidata search results. The optional file is an object keyed by search name, with each entry containing the provider's `search` array and `entities` map. Only creators with an English Wikipedia link qualify. The default prints matches without saving.
- `people:netizen-avatars [--save] [--dir LOCAL_DIR] [--prefix PUBLIC_URL] [--file FILE]` reads public profile images from YouTube and the two configured Substack sources. To run offline, provide a JSON object keyed by person slug, with a local `file` path and a `credit` per avatar. The default downloads and checks the images without storing them. Saving uses content-addressed filenames and verifies storage bytes before updating the person. It does not check CDN delivery.
- `threads:predicted [--apply] [--all] [--ids ID,ID]` checks confirmed duplicate groups, then uses model releases, known subjects and title terms for predictions. It keeps an external parent or the best-ranked duplicate and moves replies to it when safe. Without `--all` only predictions lacking parents are candidates. The ID filter does not narrow duplicate-group repair. Run `threads:prequels` separately for anime. Cache eviction and production mirroring are omitted.

## Sentiment exchange and daily research

- `companies:sentiment`, `comments:sentiment` and `reviews:sentiment` count unscored rows or export the requested batch and rubric to `--export NEW_FILE [--limit N]`. Use `--apply FILE` for a JSON array of scored items. Each needs a numeric sentiment from −1 to 1. Include the original pin ID and textHash for company pins, the comment ID and exact text for comments, and the table, pinId and URL for reviews. Optionally supply a product string for pins. Company mode also supports `--products` to fill product labels without altering scores. A dry run with `--apply` rolls back its transaction. Without a preview or file option, these commands send pending text to Anthropic with ANTHROPIC_API_KEY and JOBS_MODEL (default claude-opus-5) and write successful scores. This can incur charges. `--workers N` controls parallelism across companies or independent comments and reviews. `--responses FILE` replays a JSON array of score objects or Messages envelopes in pending order without network access. Failed items remain pending.
- `companies:sentiment --prod [--base URL] [--token-file FILE ...]` reads missing scores via the pins API, checks the local hash and previews the match count. Use `--needed FILE` with a saved GET reply for an offline comparison. `--export FILE` writes the matching rows privately. A live lookup with `--send` publishes batches of 200, retrying ownership refusals only with the next supplied token.
- `pending_sentiment` and `record_sentiment` share those checks with daily drivers. `active_user_places` and `traffic_places` report location coverage from saved coordinates. Traffic groups require at least three viewers and omit address lookup. `company_coverage` reports company matches, activity and common tags. `thin_pins` ranks short or under-sourced pins. `horoscopes_needed` reports missing readings for the next two UTC dates including today. `save_horoscope` stores a reading for a transit key or fallback sun sign locally.

## Steam data

- `players:backfill --plan PATH|--apply PATH [--cache PATH]` prepares or applies a player history backfill.
- `games:info` and `merchants:steam` take `[--apply] [--pin ID] [--cache PATH]`. They use linked Steam pages and skip games without a Steam link.
- `merchants:prices`, `media:video-thumbs` and `media:dedupe` take `[--apply] [--limit N] [--pin ID]`. All preview by default. Price checks support `--all` and `--file PATH` with HTML keyed by URL. Video thumbnail checks accept `--dir PATH`. Deduplication compares exact image URLs.

## Product and dining imports

`products:taste`, `products:carperf` and `restaurants:dining` read the corresponding files from scripts/products or scripts/restaurants, with `--file PATH` to override the source. Taste imports preview unless `--apply` is supplied. **Car performance and dining write by default**. Use `--dry` for previews. `--out NEW_FILE` exports request bodies. The jobs reuse HTTP rubric validation, preserve hand-edited scores and skip unmatched or ambiguous pins. Invalid entries abort the transaction. Dining can add citations and prewritten wiki pages, records the local importer as the producer, and uses exact URL comparison for pin references. The jobs omit automatic cache invalidation and remote publishing.

See [calendar, holidays and eclipses](CALENDAR.md) for the discovery, translation and favicon commands.

See [sources and markets](SOURCES.md) for the wiki, podcast, stock and market jobs.

## Corporate records

- `companies:parents [--all] [--company ID_OR_NAME] [--dry-run] [--out FILE]` resolves current Wikidata P749 claims for companies with a Wikipedia article. Missing entities are skipped. A resolved entity without a parent clears its parent. Use repeated `--set CHILD=PARENT` for a manual relationship, or `--set CHILD=` to remove it. `--apply FILE` accepts an array with company, parent (string or null) and optional wikiUrl. Changes are transactional. Company cycles are rejected.
- `companies:executives [--all] [--company ID_OR_NAME] [--delay SECONDS] [--out FILE]` looks up SEC DEF 14A compensation tables. It extracts simple single-header tables with separate name and title columns or a combined name and title cell. More complex reports, pay breakdowns and multi-year histories need manual review. Automatic lookup in local mode only prepares results. After reviewing them, use `--apply FILE` to replace the roster from a JSON array of company and executives fields. Each company needs one to 30 people with name and title. `--dry-run` previews the entries.
- Both jobs support explicit `--prod --base HTTPS_ORIGIN --token-file PATH` writes by company name. In production mode, parents default to the existing local relationships. Executives default to automatic SEC lookup and replacement. Use `--dry-run` for a preview or `--apply FILE` for reviewed input. Both commands use destination IDs matched by name and skip missing companies. Offline previews can use `--prod --companies-file FILE --dry-run` with a saved array of company IDs and names and the relevant reviewed input. Duplicate directory entries are rejected. Requests commit individually and failures can leave some changes published. No connection to a production system was used for testing.

## Publishing

`industry:forecasts:prod`, `reviews:sentiment:prod`, `reviews:critic:prod`, `hotels:rubric:prod`, `restaurants:dining:prod` and `products:competitors:prod` preview changes by default. `--out NEW_FILE` writes the proposed requests. Use `--base HTTPS_ORIGIN` or JOBS_PROD_BASE and `--token-file PATH` or CHRONOPIN_ADMIN_TOKEN for authenticated use. Only loopback development servers support HTTP. `--apply` enables writes. Each request is independent, so a failed batch can leave some rows published. An explicit bearer token replaces the old interactive login. Live publication remains unverified.

The jobs match pins by exact source URL and skip ambiguous or missing matches. Critic imports preserve hand-set reviews and append new URLs. Sentiment fills empty ratings only. Supply `--file FILE` to override the dining catalog or `--dir DIRECTORY` for forecasts. To plan without a network connection, `--cache FILE` provides a JSON object with pins keyed by source URL and values like `[{"id":88}]`. Include remote review rows under the relevant table keyed by remote pin ID. Cached plans cannot be applied. Forecast previews use the local input files only.

See [media and commerce](ENTERTAINMENT.md) for additional provider and file import commands.

## Congressional profiles and disclosures

- `people:import --congress [--file JSON] [--limit N] [--dry-run]` reads current GovTrack roles. A fixture should contain an object with an `objects` array of roles, each with a nested `person`. Nonmembers and records without a Bioguide ID are skipped. `--former [--dir DIR]` runs the former-member and term corrections described under `people:terms`. Both modes write unless `--dry-run` is present. See [people enrichment](PEOPLE.md) for additional salary, education, law, tenure and former-officeholder modes, their provider settings and offline replay.
- `people:campaigns [--cycles 2022,2024,2026] [--dir DIR]` reads the FEC bulk data and matches members by Bioguide-backed profile, state, chamber, seat and name. For offline imports place `weball24.txt`, `cm.txt` and `itpas2.txt` under `DIR/2024/` or use their original `weball24.zip`, `cm24.zip` and `pas224.zip` files. Adjust year suffixes for each cycle. Reads Latin-1 data, aggregates direct committee contributions and saves up to 10 PACs and 12 rivals. Missing files abort the run. Review ambiguous names before use, as the match favors higher receipts.
- `people:trades --senate-file FILE` accepts an array of exported Senate disclosures with first, last, filed, href and html fields. Unmatched and ambiguous names are skipped. The parser reads HTML transaction tables. For provider retrieval, select --house, --executive or --senate. See [source options and saved examples](PEOPLE.md#disclosure-reports).
- Both filing commands accept `--file JSON` instead of source data. Pass arrays of admin API entries or wrap them under `people` for campaigns or `filings` for trades. Each campaign entry needs bioguideId and cycles with rivals and pacs arrays. Each disclosure needs bioguideId or a local personId, chamber, filingId, HTTPS sourceUrl and trades. See [integration fixtures](test.sh) for examples. Local writes use one transaction without notifications. `--dry-run` rolls back local changes. `--prod` writes through the admin API using Bioguide IDs only and defaults to the Chronopin production origin. Supply an alternative with `--base` and use `--token-file` or CHRONOPIN_ADMIN_TOKEN. Remote requests commit independently. Remote publication was not tested.

## Product images

`products:pictures [--company-id ID] [--retry] [--export NEW_FILE] [--dry-run]` looks for product images on Wikipedia and optionally uses Google when GOOGLE_SEARCH_API_KEY and GOOGLE_SEARCH_ENGINE_ID are configured. Exported misses can be reviewed and filled using `--apply FILE` with an array of companyId, product, pictureUrl and optional pageUrl values. Use `--prod --base URL --token-file FILE` to target an admin API. Online search and publication have not been verified against live providers.

See [research and automated imports](RESEARCH.md) for model, market, series and trend jobs.

Local daily drivers also expose `person_campaigns_update` and `person_trades_update`. The first refreshes the current and previous FEC cycles starting three days after a quarterly deadline and records success in the same transaction. Set CHRONOPIN_FEC_DIR to load the two cycles offline. Missing files and empty matches leave the quarter open for retry. The second defaults to Senate reports. CHRONOPIN_DISCLOSURE_SOURCES accepts a comma-separated list of house, senate and executive. Set CHRONOPIN_DISCLOSURES_DIR for saved reports. CHRONOPIN_SENATE_FILE overrides the Senate provider with a browser export. Only enable live Senate access with CHRONOPIN_EFD_AGREED=1 after accepting the terms. Neither daily tool sends notifications or publishes to another server.

## Cache warm-up and transfers

- `warm --base URL [--dry-run]` accepts an explicit HTTPS origin or HTTP loopback. Preview prints all 16 paths without connecting. A run checks readiness, then requests the tag counts, search pages, sitemaps and robots file one at a time. It waits half a second between paths and retries non-200 responses three times. Redirects are disabled. A failed warm-up exits unsuccessfully.
- `thumbs:push [--dir SOURCE] (--to TARGET | --azure ACCOUNT) [--apply]` reads Medium thumbnail names, their small copies and user avatars. Use two separate existing directories for an offline transfer. Without `--dir`, the source must be Azurite configured through AZURE_STORAGE_CONNECTION_STRING. An Azure destination uses the account named on the command line, the existing thumb container and CHRONOPIN_THUMB_TARGET_KEY. Preview checks for missing objects. Applying creates only absent names, verifies bytes after each write and uses immutable caching on Azure. Absent source files are counted. Partial uploads can be resumed. Live storage transfers were not tested.

### Private PostgreSQL archives

Run from the repository root with a trusted PostgreSQL installation on loopback, the PostgreSQL client utilities on PATH and a database user with permission to create databases and extensions. Set DATABASE_URL to the intended local database with an explicit user. Both commands require its database name again as `--target`. System databases, host overrides and production environments are refused. Use a private directory **outside the checkout** with Unix file permissions. Archives can contain account details and password hashes. Only restore trusted dumps because PostgreSQL restores can execute SQL.

- `db:dump-local --target NAME --file NEW_DUMP` exports a custom-format archive with pg_dump, creates a new owner-only file and checks its archive list. It never replaces an existing dump.
- `db:pull-prod --target NAME --file DUMP` validates the supplied archive list. **Adding `--yes` replaces the named local database without keeping a backup.** Stop clients connected to that database first. The job restores into a new scratch database, handles pre-0114 translation functions, applies pending migrations and checks pin and user counts. A transaction renames the databases only when those steps succeed. It then removes the old local database. A failed restore leaves the original database intact. The input archive is retained.

These operations use a supplied archive and explicit storage targets. They do not fetch backups via SSH or Azure, delete older archives or run post-restore synchronization automatically. Run `search:refresh:db`, `backup:data --dir NEW_DIRECTORY` or `thumbs:pull` separately if needed. The disposable test in [test.sh](test.sh) checks both a failed restore and a full round trip with PostgreSQL 17. The server and client processes share a temporary loopback network.

### Deployment scope

The separate [Rust rollout client](../ROLLOUT.md) handles the four deployment commands. A preview has no remote effects. No deployment target is configured here.

## Company hubs and archived photography

- `company:hub-draft NAME [rules.json]` prints a reviewable product tree and writes coverage counts to standard error. Rules are ordered product names mapped to arrays of keywords. First match on title or product name wins. Other collects unmatched pins. Existing company hub pins are excluded.
- `company:media --batch founding|cisco --input DIR --prefix HTTPS_URL [--ids N,N] [--map FILE | --alternate] [--dir DIR] [--apply]` imports the November 2026 founding-site and Cisco product photo batches. [The embedded inventory](../src/bin/jobs/corporate.json) lists three founding images and 24 Cisco images with original filenames, credits and sources. The downloaded images lived in temporary folders. Supply your own authorized copies in the input folder.
- Select original inventory IDs with `--ids`. The historical IDs differ between databases. Check the preview and use a JSON object mapping original IDs to reviewed local IDs, for example `{"20751":350001}` with `--ids 20751`. The Cisco-only `--alternate` selects the second archived ID set. The command verifies company and product names and rejects conflicting credits or mappings.
- The command defaults to preview. For a development database use `--apply` to create content-addressed JPEGs at quality 90, verify the stored bytes and append credited media links. Supply an existing local object folder with `--dir` for offline operation. Without it the CLI uses configured object storage. Use `--prefix` or NEXT_PUBLIC_THUMB_URL_PREFIX for the public thumbnail directory. An interrupted run may leave unreferenced blobs. Repeating the same batch preserves existing links and avoids duplicates. The command does not publish to remote APIs or request cache invalidation.

See [market outcome photo review](MARKET_PHOTOS.md) for odds scans, Wikipedia hints, saved provider responses and local photo manifests.
