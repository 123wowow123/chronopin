# Native jobs CLI

From the repository root, build the Rust executable and set the database explicitly. The CLI reads the environment without loading .env files. Only use it on a trusted local network. Its PostgreSQL client uses NoTls. All commands except help expect DATABASE_URL, including search commands that read a seed file.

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
| `backup:tables [--dir PATH] [--only Pin,User]` | Saves a consistent database snapshot, excluding generated caches and PostGIS reference data. The default folder is scripts/backup/tables. Treat the contents as secrets because they include credentials and private messages. Each run writes new timestamped gzip JSON Lines files, then replaces manifest.json. An incremental run updates just the named tables. Retire older files separately when safe. |
| `backup:tables --restore [--dir PATH] [--only Pin,User]` | For a migrated development database and a trusted snapshot. Requires permission to set session_replication_role. Reads the existing manifest format, skips schemaMigrations, merges common writable columns, preserves conflicting rows, adjusts sequences and rebuilds caches. Foreign keys and triggers are disabled during insertion, so restore related tables together. |

## Curated development data

These commands require an explicit scope and are disabled in production. Imports default to `scripts/backup`. In a container, mount the input directory and pass its path with `--dir`. Use trusted data in a freshly migrated disposable database. Inserts run with normal triggers and constraints. A database error rolls back data changes, although PostgreSQL sequences may still advance.

| Command | Behavior |
| --- | --- |
| `create:data --only calendar [--dir PATH]` | Adds US federal holiday markers for 1986–2100, excluding substitute dates, plus the five astronomy and religious marker JSON files. Matches existing rows by title and instant. Holiday names use fixed English labels. |
| `create:data --only public [--dir PATH]` | Requires empty User, Company and Pin tables. Loads seedUsersPublic.json using a public field allowlist without passwords, seedCompanies.json and seedPins.json. Handles nested media, merchants, ratings, references, likes and favorites. Loads available comments, reactions, follows, blocks, watches, disinterest, duplicate pairs, AI feedback, updates, tags, paths, places, series, event details, candidates, competitors, sentiments, product pictures and executives. Rebuilds pin caches. |
| `create:data --only translations [--dir PATH]` | Imports contiguous seedTranslations.001.json.gz parts, or the older single compressed or plain JSON file. Existing translations win on conflict. |
| `backup:data --only translations --dir NEW_DIRECTORY` | Exports a repeatable-read snapshot of all PinTranslation rows in gzip JSON arrays of up to 20,000 rows. Choose a new output folder. A failed export may leave incomplete files. |

The public loader expects matching IDs in all input files. It reads one JSON file at a time and holds nested pin data in memory. Supply seedTags.json for category metadata. It never creates default admin passwords, contacts external services or imports private users, chats or listings. Sources, stocks and person profiles are outside this loader. Use `backup:tables` for full private snapshots. Only the translations scope supports curated export. Integration tests use small fixtures, so compatibility with every version and the entire checked-in dataset remains unverified.

## Search

Set FAISS_URL to the intended service base. The CLI adds /faiss. Every search operation accepts `--dry-run` to count inputs without making a request. Seed commands use scripts/backup/seedPins.json or `--pinfile PATH`. Mount the file explicitly in a container.

| Command | Behavior |
| --- | --- |
| `create:search` | Upserts the seed pins. |
| `search:index:db` | Upserts live database pins. |
| `delete:search:pins` | **Clears the entire index.** |
| `search:refresh` | Clears and repopulates from the seed. |
| `search:refresh:db` | Clears and repopulates from live rows. |

Index changes are not transactional. Retry a failed refresh with the appropriate upsert command. FAISS remains a separate service.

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
```

The integration script also accepts a Cargo volume containing target/release/jobs through CARGO_VOLUME (default cp-native-build). It creates a private network, scratch data volume and tmpfs PostgreSQL instance, then removes them. It ignores the caller's database URL and never contacts a live search service. Tests cover migration replay, model thread selection and idempotence, cache repair, reference edits, wiki safeguards, fixture cleanup, job export, index dry runs and backup restoration of numeric, BC date, spatial, generated and serial fields.

These 24 commands are a subset of the original tooling. The remaining curated import and export workflows, deployment scripts, daily job orchestration and MCP tools, translation and scraping pipelines, media processing and most topic-specific importers remain outside this binary. A complete database snapshot has a different format from curated seeds.
