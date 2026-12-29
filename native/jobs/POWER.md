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
