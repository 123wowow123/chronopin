# Rust migration verification

The application source tested here is from `perf/rust-only` commit `4ef6e56`. Later commits added test drivers, fixtures, packaging checks, and documentation. The reference application is preserved at `6765693`. No migration or rollout was performed on production.

## Results

| Check | Result |
| --- | --- |
| macOS with the extracted source | 173 web and 221 job unit tests passed. |
| Linux with PostgreSQL and PostGIS | 394 unit tests passed. The harness then ran the six database tests that are skipped in a normal unit run, plus four HTTP integration tests. All 404 passed. |
| [Route inventory](COVERAGE.md) | 441 API method and path pairs across 273 paths, and 80 page paths matched the router. The inventory intercepts requests before handler execution. |
| [Page checks](PAGES.md) | The isolated page suite passed, including ad attribution. The account scenario reached a third notification page. |
| [Apple sign-in](README.md#sign-in-with-apple) | Local signing and verification, redirect, rejected callback, and account linking checks passed. There was no exchange with a real Apple account. |
| [Job fixtures](jobs/INVENTORY.md) | The general and entertainment suites passed, including database restore, local publishing previews, company data replay, market candidates, image attribution, music and disclosure imports. |
| Runtime | Both release executables built from the archive. A non-root container passed health, migration, homepage cache, missing Apple configuration and Node tool absence checks. |
| [Performance](bench/README.md) | All 9,975 synthetic timeline requests passed. The headless browser test passed with a 751-pin fixture and external page requests blocked. |

## What still needs verification

- [Command inventory](jobs/INVENTORY.md) tracks 142 original package job names. Of these, 106 have documented differences or missing functions. [Script inventory](jobs/SCRIPTS.tsv) maps the 346 files in the former scripts directory to jobs, helpers, fixture families and related documentation. Historical image and research batches may need the original local inputs and reviewed identity mappings.
- Specialized UI, ad selection, editing, notifications and localization still have differences. Neither route registration nor a successful render checks every interaction or output against the original.
- External login providers, email and push delivery, cloud storage, live data sources, production search infrastructure and live payments were not verified against production. The local tests use isolated services, saved responses or test signatures.
- The benchmark measures a specific timeline workload on local hardware. The [paired measurements](bench/comparison.md) against the earlier Next.js reference used a different dataset and build. The large synthetic run does not provide a speedup ratio against that reference.

Use the [local setup](README.md) and disposable data for evaluation. Keep the reference branch until the remaining production workflows have been checked.
