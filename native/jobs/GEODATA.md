# Geodata jobs

Run the Rust `jobs` binary from the checkout root with `DATABASE_URL` set to the deployment being managed. Boundary fetch commands work without a database. `CHRONOPIN_ROOT` overrides the checkout location. Commands on this page preview changes by default. Use `--out path.json` to capture the preview and `--apply` to write. The aliases `--dry` and `--dry-run` reject `--apply`. With `CHRONOPIN_OFFLINE=1`, use saved inputs. Offline mode blocks network traffic. Database writes are still possible with `--apply`.

## Courses, circuits and utility lines

- `jobs routes:course-line --pins 21,22 --file course.json --source "Race organizer" --url https://example.org/race --profile profile.json` validates an array of WGS84 longitude and latitude pairs. The optional elevation profile contains pairs of distance in km and altitude in metres. The final profile distance determines the length. Without a profile, the job estimates the length from the coordinates.
- `jobs routes:osm-route --pins 21 --relation 123` joins connecting OpenStreetMap ways in either direction. Disconnected segments remain separate lines.
- `jobs routes:osm-line --pins 21 --kind powerline --way 123,456 --relation 789 --tol 0.0005` simplifies a power line or pipeline. Set `--kind pipeline` for pipelines. At least one way or relation is required when using Overpass. For either OSM job, pass `--file response.json` with a saved Overpass JSON response containing geometry to avoid the network.
- `jobs routes:race-circuits --file circuits.geojson` matches Formula 1 and Grand Prix pins to the nearest circuit within 1.5 km. By default the job reads `.scrape/routes/f1-circuits.geojson` if present, falling back to the bacinger/f1-circuits public dataset. Existing outlines are skipped. `--refresh` also considers circuits previously assigned by this job.
- `jobs routes:prod --out routes.json` exports route shapes with local pin IDs and source URLs. Sending requires `--apply --base HTTPS_ORIGIN` with `CHRONOPIN_ADMIN_TOKEN` or `--token-file FILE`. The transfer matches active pins by exact source URL and skips missing or ambiguous matches. It uploads batches of 25 shapes and reports omissions. A transfer can partially succeed.

Course and OSM route jobs replace the full shape. OSM utility lines and reviewed boundaries replace features of their own kind and preserve other features. Local shape writes run in a transaction and store original shapes under `.scrape/geodata/before-*.json` before commit. Preview files contain incoming features before merging.

## Agency download cache

`jobs boundaries:fetch --group NAME` previews the exact URLs and cache status of the reviewed sources. Each group also has a direct alias, such as `jobs boundaries:fetch-spain`. This download stage runs before database initialization. A preview never contacts a provider. The inventory is version-specific. A provider changing the expected count triggers a new review.

| Group | Files | Reviewed inputs |
| --- | ---: | --- |
| `angola` | 4 | World Bank 21-province snapshot, the separate historical 18-province geoBoundaries map and two metadata files |
| `ballot-jurisdictions` | 8 | TIGERweb state, place and county queries with the original detail levels, three Statistics Canada cities, 2024 Census states archive and Bosnia and Herzegovina overview |
| `large2` | 5 | Taiwan city and village ZIPs, CEC district descriptions, Peru's 196 provinces and Australia’s NIAFED layer |
| `large4` | 4 | US Electoral College state and district datasets and five Bay Area counties |
| `spain` | 85 | IGN municipality index, INE workbook and 83 IGN pages. A full run verifies 8,213 distinct IDs and checks membership against the index. |
| `us-redraws` | 6 | Census 119th and 120th Congress snapshots with 435 unique districts each and four official state downloads. Uses `scripts/boundaries/us-redraw-sources-2026-10-25.json` or `--catalog FILE`. Confirm current plan status before use. |

- `--out FILE` saves an inventory with file names, source URLs, expected feature counts, missing-file count and SHA-256 digests of available files. Without it, records print to standard output.
- `--only FILE,FILE` restricts the selection to exact cache basenames. Subsets omit the whole-inventory check for Spain.
- `--fixtures DIR` reads the named source files from disk and never uses the network. Missing fixtures fail explicitly. For instance, `jobs boundaries:fetch-large2 --only taiwan-districts.csv --fixtures .scrape/review` validates a saved CEC table.
- `--apply` caches validated fixture bytes or downloads missing files via HTTPS. The default cache is `.scrape/boundaries`. `--dir DIR` selects another cache. Existing snapshots are revalidated and retained. Use a fresh directory when refreshing data. The process can resume after a failed download. Each file is limited to 256 MiB.
- `CHRONOPIN_OFFLINE=1` blocks remote reads. No download stage writes to the database or publishes any pins.

The checkout supplies the source recipes, including dated state metadata. It omits large raw agency files. The Rust tests use synthetic fixtures to check source URLs, geometry types, counts, ID membership, CSV columns, archive structure, workbook detection, cache preservation and duplicate Spanish municipality IDs. These checks do not establish whether a live source has changed since review. The existing Python preparation scripts under `scripts/boundaries` still handle GIS reprojection, polygon operations and statutory crosswalks. Run the relevant preparation before importing the results.

## Reviewed boundaries

`jobs boundaries:import --manifest source.json --out preview.json` reads a nonempty array of pin matches. Each requires an exact `pinTitle`, positive integer `pinId`, boundary `kind`, `name`, `source`, HTTPS `sourceUrl`, and either a GeoJSON `file` or an HTTPS `url`. Relative paths resolve from the working directory. To replay URL inputs offline use `--fixtures DIR` containing `PINID-KIND.json`.

- `district` requires a plan `vintage`. An optional `redrawFile` provides comparisons with unique IDs, names, before and after plans, credited polygon features, and statuses `inEffect`, `superseded`, `proposed` or `blocked`.
- `wildfire` requires `observedAt` as an ISO year, month, day or UTC timestamp.
- Optional `match` selects an exact feature property using `field` and `value`. Optional `preserveFeatureCredits` validates each feature's own attribution. All geometry must be complete WGS84 Polygon or MultiPolygon data with closed rings.

The preview validates input data. Applying checks exact live pin titles and writes directly to the selected database. The Rust importer uses database access in place of the original boundary script's admin API token.

### Centre coordinates and research articles

`jobs boundaries:centres --manifest FILE [--out FILE] [--apply]` reads reviewed `pinId`, `pinTitle`, `address` (including explicit null), `latitude`, `longitude` and HTTPS `sourceUrl` records. It checks the title and address against the selected database. Matching coordinates are idempotent. A conflicting location aborts the batch. The two historical manifests are in `scripts/boundaries/backfill-centres*.json`. Their IDs must match the database.

`jobs boundaries:research-wikis [--file FILE] [--out FILE] [--apply]` defaults to the five reviewed entries in `scripts/boundaries/research-pin-wikis-2026-10-25.json`. It appends or updates a dated block within each pin's long-form summary, preserving surrounding content, and adds missing source references by URL. It leaves existing source confidence and attribution unchanged. Ambiguous markers and missing active pins halt the operation. This publishes research limitations, without assigning any electoral geometry.

Both commands default to preview. They lock affected pins in ID order, use a single database transaction, verify all changed fields and back up the relevant original row data and references to `.scrape/geodata/research-before-*.json` before committing. An optional report is written to a new file. The commands do not contact an external API.

## Natural events

The following jobs publish through the curator API with `CURATOR_EMAIL` and `CURATOR_PASSWORD`. Supply `--base` for the same deployment as `DATABASE_URL`. The default is `http://localhost:3000`. The curator account is the author. An existing active source URL prevents duplicate event creation.

- `jobs events:storms --days 30 --min-kts 64 --fixtures DIR` reads NASA EONET storm tracks from `storms.json`, sorts observations and derives the peak sustained winds. Stored track coordinates use latitude first.
- `jobs events:storm-imagery --days 45 --min-kts 64 --pin 21` prepares NASA Worldview links for the first, peak and last observations on distinct days. The pin filter is optional. Apply checks the local and remote pin identity and skips pins with existing media. The fixture name is `storms.json`.
- `jobs events:gdacs --days 90` reads GDACS orange and red flood alerts, keeps the newest episode of each event and adds the affected-area polygon when available. Fixtures use `gdacs.json` plus `gdacs-EVENTID.json` for each geometry response. The API creates the pin before the database stores its shape. If the shape step fails, inspect the pin before retrying.
- `jobs events:volcanoes` uses the two reviewed reports and references migrated from the volcanic eruption script.
- `jobs events:earthquakes` calls the [calendar discovery job](CALENDAR.md) with its existing filters, media and threading options. This namespaced command adds the preview default and requires `--apply`. The standalone `earthquakes` spelling retains its existing write default.

## Verification

Run `cargo test --locked --bin jobs geodata` from `native/` for offline shape validation, attribution, route joining, elevation, flood episode, storm track and report tests. The private PostGIS suite also runs `geodata_sql_cycle` and `research_sql_cycle` inside a transaction with temporary tables. No live delivery is needed for either test.
