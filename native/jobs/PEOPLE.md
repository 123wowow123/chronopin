# Reviewed people imports

The five commands in this guide cover the standalone holdings, districts, fullProfiles, autopilot and ptrProbe scripts. They accept local files and use no external APIs. The PTR probe and holdings refresh with `--refresh-dir` run without a database. For other commands set DATABASE_URL to a development database. Set CHRONOPIN_ROOT to the checkout when running elsewhere. Updates default to preview. Pass `--apply` to write the requested changes transactionally. All commands print JSON or write a new file with `--out FILE`. Save reports outside version control, especially reports containing financial records. A failed command can leave an empty report file.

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
