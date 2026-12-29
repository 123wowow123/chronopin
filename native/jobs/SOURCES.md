# Source and pricing jobs

Run these commands with the native `jobs` binary. Database commands use the CLI's configured PostgreSQL connection. Use a disposable database for testing. Set `CHRONOPIN_OFFLINE=1` to disable network reads, API writes and paid generation calls. This flag still permits database and file writes.

## Wiki maintenance

| Command | Behavior |
| --- | --- |
| `wiki:sync [--pin ID] [--limit N] [--all] [--retry-failed] [--refetch] [--rebuild] [--dry-run]` | Selects pending, retryable and stale citations. A pin filter syncs the current links on that pin. An unfiltered run with `--all` first synchronizes every live pin. Dry runs only count existing records. |
| `wiki:transcripts [--limit N] [--delay SECONDS] [--dry-run]` | Reads missing YouTube captions and adds a transcript to the stored text. Successful changes put the wiki back in the pending queue. Default delay is four seconds. |
| `wiki:refetch-blocked [--id ID] [--offset N] [--limit N] [--apply]` | Selects failed or blocked web and social links that have no wiki. Only `--apply` fetches and stores replacement text. |
| `wiki:recover-dead [--id ID] [--offset N] [--limit N] [--archive-only or --live-only] [--delay SECONDS] [--concurrency N] [--force] [--apply]` | Checks cited sources that have no wiki and little usable text. With `--apply`, reads live pages first, then asks the Internet Archive for the nearest capture. The job skips unresolved archive requests. `--force` includes apparently readable sources. |
| `okf:export [--pin ID] [--out NEW_DIRECTORY]` | Exports live pins that cite stored sources as a Markdown bundle. The default path is `okf-bundle`. The destination must be new so an export cannot delete unrelated files. |
| `okf:lint --dir DIRECTORY` | Checks Markdown frontmatter in an existing local bundle. No database connection or external requests are needed. |
| `okf:lint [--pin ID] [--check NAME] [--viewed] [--recheck-days N] [--orphan-days N] [--limit N] [--fix]` | Runs selected checks and updates saved lint findings. Checks include conformance, quality, orphan, stale, contradiction, imprecise and cluster. Stale checks need `--viewed` or `--recheck-days`. `--fix` can delete unreferenced sources, queue wiki rewrites and regenerate summaries. |

Repeat `--pin`, `--id` or `--check` to select multiple values. An API key in `ANTHROPIC_API_KEY` enables generation and contradiction checking. `JOBS_MODEL` overrides the model name. Network calls can incur charges. Without a key, link synchronization remains available and existing summaries stay intact. For manual review use `wiki:export`, `wiki:apply` and `wiki:mark-unusable` as described in the main jobs guide.

## Draft and remote wiki exchange

- `wiki:prod export --out NEW_DIRECTORY --links FILE` accepts a JSON list of URLs, objects with a URL and optional text, or one URL per line. Replace `--links FILE` with repeated `--drafts PATH` arguments for drafts, or `--pending [--pin ID] [--limit N]` for a remote queue.
- Write each answer under `results/wikis/` using the exported prompt and schema. Keep the matching `index.json` and `text/` next to the results.
- `wiki:prod attach --dir DIRECTORY --drafts PATH [--by ACTOR] [--dry-run]` updates matching draft JSON files. It keeps unmatched drafts unchanged.
- `wiki:prod push --dir DIRECTORY [--by ACTOR] [--rewrite] [--dry-run]` validates answers, then sends batches of up to 25 to the configured admin API. A dry run performs local validation only.

Remote operations need an explicit `--base` or `CHRONOPIN_URL` and a bearer token in `CHRONOPIN_ADMIN_TOKEN`. The production origin also supports its existing local admin token file. The CLI never attempts a password login. Use a local test origin for integration tests.

## Podcast references and trading data

| Command | Behavior |
| --- | --- |
| `references:podcasts --id ID [--dry-run]` or `references:podcasts --since YYYY-MM-DD [--dry-run]` | Searches Apple Podcasts and checks a maximum of four relevant episodes per pin using notes and transcripts. A model can judge the evidence. The fallback checks date and title proximity. At most two references are added per pin. Dry runs still read providers. |
| `markets:volume [--ids ID,ID] [--stale 6h] [--pause MS] [--apply]` | Reads Kalshi and Polymarket citations and totals available volume. An exchange failure leaves the existing value in place when no other market answered. The default is a read-only comparison. |
| `stocks:sync [--pin ID] [--dry-run]` | Reconciles company tickers and noncompetitor relations. Preserves manual removals. Stores a posted price and a snapshot per start date when prices are available. Dry runs list outstanding company lookups. |
| `stocks:sync --company NAME [--about TEXT] [--relate SYMBOL=NAME:supplier:NOTE] [--dry-run]` | Stores an explanation and/or one or more manually checked ticker relations. Relation names are `supplier`, `related` and `competitor`. |
| `duplicates:suggest [--id ID] [--dry-run]` | Compares exact source URLs and optional FAISS similarity, pruning stale undecided pairs. |
| `duplicates:verify [--id ID] [--all] [--dry-run]` | Records advisory model decisions for undecided pairs. Existing verdicts are skipped unless requested. |
| `duplicates:feed [--id ID] [--dry-run]` | Imports evidence from confirmed duplicates posted at least one hour later. Run only for pairs trusted by an administrator. Updates reference dates and records the change once. |
| `suggestions:review [--id ID] [--limit N] [--retry-failed] [--dry-run] [--export FILE or --apply FILE]` | Exports open feedback to a new private JSON file, accepts review arrays keyed by numeric id, or sends pin context, feedback and reachable media previews to the configured model for review. |

Review exports contain reader feedback and should remain private. Verify the pin and media labels still match the export before applying a manual review. Automatic reviews use hosted web search and fetch tools. They retain URLs returned by these tools and flags for successfully attached pictures only. Flags reduce weights or retire unsuitable links while retaining a last picture. For a flagged picture, the worker gathers lead images from new evidence, official forum posts, dated citations, Wikipedia and optional Google image search. It excludes retired URLs and near-duplicates, requires a second model review of the actual pixels and verifies an immutable thumbnail before updating the pin. If generation or storage is unavailable the review can still demote media. A sole picture stays until a replacement is ready. All four review commands support dry runs that list candidates without provider calls or database changes.

The web and CLI source refreshers share HTML sanitization, citation validation and history. Rewrites within the first hour of posting do not generate alerts. A later rewrite folds into the most recent non-summary edit within 72 hours if eligible. Unread watch notifications are refreshed in place. The server also delivers new notices through private live streams and configured push providers. The CLI only updates the database.

## Verification and differences

Use `cargo test --offline --locked --bin jobs sources::` from `native/` after dependencies have been fetched. The tests exercise local input and result handling. API tests in `extra::` cover the shared readers, Markdown export, quote and exchange responses.

Text collection uses bounded HTTP and verified public destinations. Pages that require browser execution, paywalls, PDFs or old podcast episodes may still require a manual import. Archive recovery uses the availability lookup. Caption retries and provider pacing can differ. The remote exporter supports inline text and fresh fetches, without a separate local database cache lookup. The Markdown checker accepts the project’s generated field layout and checks basic headers. It does not implement a general YAML or OKF validator. Bundle ordering, quality heuristics, source comparison prompts, finding messages, cache invalidation and follow-up notifications can differ. Real provider credentials and remote writes were excluded from migration tests.
