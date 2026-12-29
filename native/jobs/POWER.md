# Power and construction jobs

Run `jobs` with `DATABASE_URL` set to a local PostGIS development database and `CHRONOPIN_ROOT` set to the checkout. These commands use local files and PostgreSQL. They never sign in to the site or call external APIs.

The default run prints proposed rows and rolls back. `--dry` and `--dry-run` explicitly request this mode. `--out FILE` writes the row array as JSON to a new file. `--apply` commits the database transaction and is disabled when the CLI detects a production environment. A malformed input can abort the entire transaction. `--ids 12,34` restricts existing pins and disables seeding. The standalone seed command accepts only unfiltered inputs.

## Commands

| Command | Behavior |
| --- | --- |
| `construction:titles` | Reads attached home, room, seat, bed and story counts on tagged construction pins. Ignores capacities below 500 seats, 10 beds and two stories. |
| `construction:apply FILE [--hold IDS]` | Validates reviewed JSON rows with id, positive quantities, basis and HTTPS citation. Skips held IDs and existing projects. |
| `power:titles` | Reads megawatts and gigawatts with unit suffixes, prefers AC over DC, classifies usage, generation and storage and excludes contracts and unknown kinds. Existing power rows are preserved. |
| `power:normalize` | Expands tracker shorthand for cooling, behind-the-meter generation and fuels. Preserves unrecognized wording and clears whitespace-only values. |
| `power:cooling FILE [--hold IDS]` | Accepts pre-reviewed arrays with id, field and value or the checked-in cooling research document. For rows with a status, accepts only `ok` or `applied`. Ignores held rows. Only cooling and powerSource can change. |
| `power:backfill [--file FILE] [--dir DIR]` | Fills missing facility statistics from cited research, site matches and explicit statements in pin text. Existing values take precedence. |
| `power:seed [--file FILE] [--dir DIR] [--author ID]` | Adds missing campuses. Skips existing source URLs, duplicate titles and sites within 1.2 km of a known campus. Requires an active local author or the local @TechDesk account. |
| `power:campuses [--dir DIR] [--file FILE] [--author ID]` | Combines backfill and seeding. When using raw tracker inputs, seeds sites with outlines and imports shapes. |
| `power:epoch --dir DIR [--map FILE] [--as-of YYYY-MM-DD] [--author ID]` | Reads Epoch CSVs, seeds missing facilities and writes construction tables and IT power, compute and capital cost charts. Refuses to replace performance data from other sources. |
| `power:plant-shapes --dir DIR [--tags Solar,Nuclear,Hydropower] [--limit N] [--restore]` | Reads local Overpass replies or saved OpenStreetMap GeoJSON by pin ID. Matches plant fuel, name, designator and a 1 km threshold. Preserves existing outlines. Restore accepts only previously saved shapes. |
| `power:site-shapes --dir DIR` | Matches Epoch and tracker geometry by citation or tracker identifier, then uses one-to-one distance matching within 3 km. Retains route, pipeline, powerline, district and wildfire features. |
| `power:wikis [--file FILE]` | Uses research summaries for cited sources, synchronizes pin links when applied and leaves ready wikis intact. |
| `power:export --out NEW_FILE` | Writes public project, power, energy, datacenter, performance and shape values for local review. |

## Inputs and limitations

The historical facility snapshot is `docs/datacenter-stats-research-2026-10-21.json`. Backfill, seed, campus and wiki jobs use it by default. An explicit `--file` may contain a facilities array directly or under the `facilities` key. For cooling, use `docs/datacenter-cooling-power-research-2026-10-21.json` or a reviewed array. Historical pin IDs must correspond to the local database.

Supplying `--dir` to facility jobs selects local `trackdatacenters.json` and/or `epoch_map_unwrapped.json` plus optional `dct_fights.json`. Include `--file` too to combine sources. The Epoch job accepts `EPOCH_DIR` as an alternative to `--dir`. It reads `data_centers.csv` and `data_center_timelines.csv`, with optional `epoch_map_unwrapped.json` for positions. The reference date is 2026-10-31 unless overridden with `--as-of`. Plant inputs are named `<pinId>.json`. The shape directories default to `.scrape/plant-shapes` and `.scrape/datacenter-stats-2026-10-21`.

These jobs consolidate the standalone TypeScript workflows. The old remote publishing variants now produce local exports. The worker does not fetch Overpass or scrape missing datasets. It uses the reviewed snapshot for historical seed lists, permit evidence and research summaries. It avoids assigning arbitrary default megawatts and does not reproduce every one-off inference or produce the original Markdown report. Stored annual electricity estimates use a 60% utilization factor. Estimated daily gallons follow the tracker formula of MW × 1,000 × 24 × 0.7 × 0.6 × 0.45 × 0.264172. They are labeled separately from published or permitted quantities.

From `native/`, run `cargo test --locked --offline --bin jobs power::`. The ignored `power_sql_cycle` test requires the private test stack. It inserts records only in temporary shadow tables and rolls back the transaction.

## Local construction and nuclear plans

The following eight commands run without a database or API credentials. They reject `--apply`. Each prints a JSON array of proposals to stdout. Use `--out NEW_FILE` for a new file and `--ids 20919,20920` to narrow a catalog. An unknown ID, duplicate identity or invalid evidence aborts the export. The plans are for human review. Historical pin IDs require reconciliation with the destination.

| Command | Default inputs and checks |
| --- | --- |
| `construction:status` | Reads the 68 local entries in `scripts/construction/status.json`. Accepts Proposed, In Progress or Completed. To review the larger queue, use `--manifest scripts/construction/backfill-2026-10-24.json`. |
| `construction:research` | Reads 303 records in the ten October 24 research rounds. Validates the dated source list, allowed patch fields, authors, status and original currency. Produces a summary prefix with citations plus a patch. |
| `construction:power` | Selects the three generation and storage changes from those rounds. Includes expected power values and guards for removing an obsolete calculated energy estimate. |
| `power:nuclear` | Reads the two October 24 catalogs in `docs/research`. Checks parent order and generation evidence for 68 restart events across 13 plants and 11 Three Mile Island timeline entries. The output preserves historical ratings, proposed targets and separate annual figures. |
| `construction:dams` | Exports the eight dam projects with source evidence and dimensions. Six map points use the original reviewed National Inventory of Dams values. |
| `construction:estimates` | Exports five cost calculations. Preserves the three reviewed housing prices separately from midpoint calculations. Accepts approved housing and non-housing arrays with published, estimate or null decisions. Checks comparator units and prices in the source currency. |
| `construction:timelines` | Exports the eight dam timelines, six UC San Diego timelines, Rose Creek Village, the Port Authority terminal and Colossus 2. Requires three distinct metric keys and a milestone for a full timeline. The partial terminal plan requires an existing profile. |
| `construction:media` | Lists the candidates and credits for 18 projects. With `--dir DIR`, validates local image bytes, dimensions and SHA-256 checksums. Absent files stay on hold. Housing selection and the two known data-center rejects use the original review decisions. |

Use `--manifest PATH` to select one existing catalog. For estimates, dams, media and timelines, PATH may also be a project JSON object, array or directory containing numbered drafts such as `20919.json`. Media candidates need credit, sourcePage and a relative filename under `--dir` or a file named by pin ID and zero-based index, for example `20919-0`. The embedded project data in `src/bin/jobs/power/projects.json` comes from the dated construction scripts. The historical draft directories, original images, cached source pages and live profile snapshots were unavailable. No uploads, external quote checks, writes or remote readback are performed.

For status, research and power, `--snapshot FILE` accepts an object with a pins array of complete original Pin rows. Status uses a tags array with id, pinId and name to propose only status-tag changes. Research and power compare sorted JSON row digests with recorded hashes. Timestamp or number serialization differences can prevent a match. Research preserves the original interval and earlier evidence. Power also needs power and energy objects keyed by pin ID, with null for absent records. Without this file, identityChecked remains false.

For research, power, timelines, dams or estimates, `--evidence FILE` accepts an object mapping HTTPS source URLs to local plain text, including text extracted from PDFs. Every quoted fragment must occur in order after punctuation and whitespace normalization. Missing text or a mismatch fails the batch. A recorded citation alone does not establish that its page or quote is still available. The exports omit the original site-specific HTML edits, photo conversions and cloud credentials. The three housing breakdowns need citations from existing factory profiles.
