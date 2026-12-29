# Reviewed people imports

The first five commands in this guide cover the holdings, districts, fullProfiles, autopilot and ptrProbe scripts. They accept local files and use no external APIs. The PTR probe and holdings refresh with `--refresh-dir` run without a database. For other commands set DATABASE_URL to a development database. Set CHRONOPIN_ROOT to the checkout when running elsewhere. These five commands default to preview. Pass `--apply` to write the requested changes transactionally. All commands print JSON or write a new file with `--out FILE`. Save reports outside version control, especially reports containing financial records. A failed command can leave an empty report file.

## Profiles

- `people:autopilot [--file FILE] [--apply]` defaults to scripts/people/data/autopilot.json. Profiles match exact names. The job creates missing people, fills absent scalar values and adds contributions. Existing contributions are matched by kind, title and reference, preserving previous work. Aliases do not determine identity. Reviewed photos must use the public Chronopin Azure host.
- `people:full-profiles [--file FILE] [--apply]` defaults to scripts/people/data/autopilot-full-profiles.json. The reviewed expansion is specific to 54 people with IDs 1275 through 1328. Every identity must already exist. Mismatches stop the transaction. On a freshly seeded database those IDs can differ, so this command may reject the expansion. It checks descriptions and audited HTTPS citations and merges contributions, earnings, legal matters and notes. Unsupplied details and existing impact assessments are preserved.
- Both jobs append distinct research notes by topic. A combined note beyond 4,000 UTF-16 units requires manual review. Changed profiles are read back, their wikis are rebuilt and the resulting citations are checked. Reports list actions and fields. Local row locks replace the original remote check for concurrent edits. These commands do not publish or create remote backups.

## Holdings

`people:holdings [--file FILE] [--apply]` reads src/server/data/personHoldings.json by default. Use `--file` for the Primary, Insiders, Reported or newly reviewed version. Portfolios use the same input validation and date checks as the web API. Catalog data and stored rows merge by portfolio key, with stored rows taking precedence. Older snapshots and stale performance dates are rejected. The report includes before and proposed values.

`people:holdings --refresh-dir DIR [--date YYYY-MM-DD] --out NEW_FILE` prepares a candidate catalog from archived strategy responses. Supply one `autopilot-N.json` file per strategy referenced in scripts/people/data/autopilot.json, where N is the numeric portfolio key. The importer checks the strategy host and key and records the SHA-256 digest of each file. The date defaults to today in UTC. Review the output before using `--file`. Strategy holdings and returns describe a public portfolio and do not establish an individual's personal holdings or returns.

## Boundaries and filings

- `people:districts --dir DIR [--date YYYY-MM-DD] [--apply]` expects two WGS84 Census TIGERweb GeoJSON files. In states.geojson include the NAME and two-digit STATE properties. In districts.geojson use four-digit GEOID values with state FIPS followed by the district number or 00 for at-large. Provide the 119th Congress boundaries before 2027-01-03 and the 120th thereafter. The command assigns the vintage from the date, which defaults to today in UTC. It checks polygon rings, coordinate ranges and duplicate identifiers. Senators use state boundaries. House seats require a district or at-large office label. The report contains mapped boundaries and skipped slugs. Only matched seats are updated. The importer does not download or simplify boundaries.
- `people:ptr-probe --file REPORT.txt [--out FILE]` parses layout-preserving House disclosure text. It handles wrapped dollar ranges, page headers, owner and asset codes, tickers and prior-year date corrections. The output contains trade rows only. Review the rows before adding the filing identity and source metadata required by `people:trades` in [the CLI guide](README.md).

## Tests

Run `cargo test --locked --manifest-path native/Cargo.toml --bin jobs people_extra::` from the repository root. When the original data directories are available, the unit tests check both reviewed profile catalogs and the four holdings catalogs. [test-people.sh](test-people.sh) runs within [test.sh](test.sh) against an isolated database and synthetic profiles.

## People enrichment

`people:import` writes by default. Add `--dry-run` to preview or `--limit N` to cap the eligible people processed per enrichment mode. Omit `--file` to retrieve current public records. A dry run still contacts providers. Use `CHRONOPIN_OFFLINE=1` with a saved file for disconnected testing. Salary estimates for the current or last year need only the database. For multiple modes, supply one JSON object keyed by the flag names without leading dashes, as in [test-people.sh](test-people.sh). For a single mode supply its data directly. A combined archive runs in one transaction. A live run commits one mode at a time and commits complete legislation and Wikipedia results person by person. A preview validates proposals without saving, so a newly proposed Wikipedia URL will only match later modes after saving.

- `--salary-current` adds the statutory member rate to sitting senators and representatives missing this year's salary. `--salary-former` fills the last salary for members who left since 2015 with no salary entries. Departures through January 3 use the prior year. Both skip deceased people. These are the archived CRS rates, not a new pay determination.
- `--salary --file FILE` takes a complete GovTrack role history with an objects array. It keeps the highest applicable rate on July 1 of each year from 2009 through the current year, including leadership premiums. Only rows from the same CRS salary source are replaced. Supply all pages for each member.
- `--laws --file FILE` maps Bioguide IDs to complete Congress.gov sponsoredLegislation responses. Supply a complete result per member or a pages array per member. A truncated sequence stops the import. A completed lookup is recorded even if no law was enacted. Hand-entered contributions remain intact.
- `--enrich`, `--education`, `--tenure` and `--former` with `--file FILE` read Wikidata SPARQL results.bindings with each field under value. Enrichment joins bio to p, article, image and religionLabel. Education matches article and degreeLabel to a source entity p. Tenure uses bio, pos, start and optional end, taking the current chamber's latest continuous service with gaps of at most 120 days. Former profiles use p, pLabel, pos, start and end with optional bio, seatLabel, birth, death, partyLabel and the enrichment fields. Include all terms, especially open terms, to avoid misclassifying current officials. Existing identities are skipped. Former presidents and vice presidents qualify along with members leaving Congress since 2015.
- `--education-wiki --file FILE` fills missing degrees from a map of English Wikipedia article URLs to lead-section wikitext. It reads the education and alma mater fields of the infobox. It skips unknown qualifications.

### Live sources

- `--congress` and `--salary` read GovTrack roles in pages of 500. Current roles use the current filter. The historical query selects terms ending in 2009 or later. Both request all pages even with a smaller profile limit.
- `--laws` reads the Congress.gov sponsored-legislation endpoint for each unchecked member. Set CONGRESS_API_KEY to use your own quota, otherwise the command uses DEMO_KEY. Pages contain up to 250 records. The importer checks the next offset, member identity and host, then constructs a new request on the Congress.gov origin. A failed member remains eligible for a later run. Completed members stay saved.
- `--enrich`, `--tenure` and `--education` retrieve Wikidata records in batches. `--former` retrieves former presidents and vice presidents, then congressional service in three-year windows starting in 2015. Populate sitting members first so prior terms for known identities are excluded. For local Congress Legislators files use `--former --dir DIR` as a separate mode.
- `--education-wiki` reads English Wikipedia lead sections, follows at most one wikitext redirect and skips unavailable articles. It does not overwrite an existing education level.

The live client limits responses to 16 MiB and retries transient failures up to twice. Individual requests time out after 45 seconds. A GovTrack or Congressional sequence stops at 512 pages or 250,000 records. Provider availability and live quota behavior have not been tested here.

### Offline pagination

For GovTrack place the original response objects in a top-level pages array. Preserve each page’s objects, meta.offset and meta.total_count fields. For Congress.gov place the pages array under each Bioguide ID and keep the original pagination.count and pagination.next information, removing API keys. The last page must have no continuation. Missing records, unexpected offsets and changing totals cause an error before the batch is saved. A single complete object still works for either provider. See [the two-page replay](test-people.sh) for valid examples. Unit tests for these importers use the filter `people::directory::history::`.

## Reviewed assessments and official lists

Both commands use local JSON and the selected database. The original scripts rely on supplied research as well. Set `CHRONOPIN_OFFLINE=1` for fixture runs.

- `jobs people:assess assessments.json --dry-run` checks each person's wiki URL or name and a contribution reference or title. Each impact requires at least one recognized score from −2 to 2, high, medium or low confidence, and an HTTPS evidence link. The report shows up to 40 rejected rows and their reasons. Omit `--dry-run` to save accepted rows and rebuild the affected wikis in one transaction.
- `jobs people:sweep --date 2025-01-05 --out review ethics.json doj.json` writes five JSON reports into a fresh directory. Each input record has a name, optional state and matter. Review unmatched names and ambiguous candidates before importing any findings. Only `doj.json` may contribute a charged case without a final outcome. Open notices are counted separately. The generated notes preserve earlier individual research and mark coverage partial. This command leaves database records unchanged.

See [the disposable fixtures](test-people.sh) for complete inputs, including a nickname shared by two representatives, an ambiguous contribution title and duplicate source records.

## Disclosure reports

The jobs command accepts one or more disclosure sources. Use a disposable database, enable CHRONOPIN_OFFLINE=1 and provide saved responses during development. All examples below preview local rows. Omit the dry-run flag only when reviewed records should be saved.

~~~sh
native/target/release/jobs people:trades --house --year 2026 --fixtures saved-reports --dry-run
native/target/release/jobs people:trades --executive --fixtures saved-reports --dry-run
native/target/release/jobs people:trades --senate --fixtures saved-reports --dry-run
native/target/release/jobs people:trades --senate-file browser-export.json --dry-run
~~~

- The House importer reads the Clerk's annual index from YYYYFD.xml or YYYYFD.zip. Transaction reports are DocID.txt in layout order, or DocID.pdf. Names must resolve to one representative in the filing state.
- The executive importer reads the combined PAS response from pas.json. Reports use the uppercase 32-character document ID as a basename. Review any unparsed rows and unmatched identities.
- The Senate importer reads senate-0.json, senate-100.json and later pages with senate-ID.html reports. The browser export format remains available. Live requests require the operator to accept the site's agreement first and explicitly select the --agree-efd option. Keep this option off in offline mode.
- Without a fixtures directory, configured sources use the live providers. PDF conversion requires pdftotext from Poppler, included in the release image. The --replace option replaces a filing only after validation. Reports with fewer rows cannot remove existing trade lines. Remote publishing requires a Bioguide ID and explicit --prod.
- [House and Senate checks](test-disclosures.sh) and [executive checks](test-executive.sh) use synthetic records and inspect the database after repeat imports.
