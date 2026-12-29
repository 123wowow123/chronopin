# Rust migration verification

The Rust-only branch contains a self-contained web server, jobs process and five workstation commands. The release image was built from **4713f69**. The only later Rust files through **604cc50** are workstation programs. The web, jobs, CSS and browser code in the image match the checkout. The original application is available at **6765693** for comparison. No production rollout or live database migration was performed.

## Results

| Check | Observed result |
| --- | --- |
| Unit tests | All 489 passed on macOS ARM64 and Linux ARM64. The count is 191 web, 275 jobs, three rollout, three login, five crop, three mention scanner and nine translation tests. |
| PostgreSQL and PostGIS | The isolated suite applied 290 migrations. Five job database tests, one Apple account test and four HTTP scenarios passed. These ten tests require services and are separate from the unit count. |
| [Router inventory](COVERAGE.md) | 441 API methods on 273 paths and all 80 original page paths matched. The inventory intercepts requests before handler execution. |
| [Pages](PAGES.md) | The HTTP page exercise passed. Two additional headless Chrome tests passed for editing, maps, alerts, model charts and live messaging. The chat test covered the current conversation, an earlier page and the inbox. |
| [Apple sign-in](README.md#sign-in-with-apple) | Local client signing, identity verification, state and nonce handling, redirects, rejected callbacks and account linking passed. Real sign-in requires Apple's registered HTTPS callback and credentials. |
| [Jobs](jobs/INVENTORY.md) | The isolated command recorder saw 248 distinct jobs names. The authenticated page test ran restaurants:specials, covering the 249th. The tests include all 142 job names from the former package. Some exercise dry runs or refusal paths. |
| [Daily tools](jobs/DAILY.md) | The inventory checks 89 original tool names. The offline runner exercises scheduling, event evidence, forecasts, run limits, edits and duplicate decisions. The authenticated HTTP test covers pin creation and update through the running server. |
| [Operator tools](OPERATORS.md) | Tested the login and rollout controls locally. Exercised a generated crop, an invalid crop and a translation review file through the actual commands. No credentials or production systems were used. |
| Release image | The non-root container includes the web and jobs binaries, PostgreSQL utilities and PDF text extraction. Checks found no node, nodejs, npm, npx, pnpm or yarn commands. The runtime passed health, local signup and verification, Redis cache, and missing Apple configuration checks. |
| [Browser performance](bench/README.md) | A fresh 751-pin database and isolated Chrome profile exercised the release server. Initial render had 30 anchors. The final wide viewport had 255 anchors and 44 mounted articles. No page errors were recorded. |
| [Timeline load test](bench/release-4713f69.txt) | All 9,975 HTTP responses passed validation across 100,000, one million and ten million synthetic pins. |

## What remains

- [The job map](jobs/COMMANDS.tsv) records all 153 original package entry points. The [script map](jobs/SCRIPTS.tsv) relates 346 former files to shared workflows, helper functions and data inputs. Tests do not establish identical output for every historical batch, provider or flag. See the [data provider differences](jobs/PARITY-DATA.md), [advertising](jobs/PARITY-ADS.md) and [publishing limits](jobs/DAILY.md).
- Remaining user-facing differences include some specialized page layouts, untranslated prose, live presence, and in-page playback for old external embeds. Browser JavaScript remains part of the client. The project needs no Node.js runtime or package manager.
- Apple and other external identity providers, mail and push delivery, cloud storage, payment settlement, live research feeds and external search infrastructure still require verification against configured test services. Fixtures and isolated services exercise their local paths. The optional FAISS container requires a compatible image.
- Production readiness requires a transport and operational review, including database connections, multi-instance throttling, monitoring and recovery. [Rollout tests](ROLLOUT.md) simulate the command sequence and failure handling. The rollout client is not an approval to deploy.
- The [paired measurements](bench/comparison.md) against Next.js used a different dataset and an earlier build. The new synthetic benchmark measures timeline throughput and latency on local hardware. It cannot establish a production speedup.

Use the [local setup](README.md) with disposable data. The source archive leaves private snapshots and runtime credentials out.
