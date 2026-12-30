# Historical Rust migration verification

This report records a past migration build. For current checks see the [CI workflow](../.github/workflows/rust.yml) and [local test instructions](README.md#verification).

The Rust-only branch contains a self-contained web server, jobs process and five workstation commands. This report covers the **80581b9** application build. Data from the earlier **4713f69** release remains available as a baseline.

## Results

| Check | Observed result |
| --- | --- |
| Unit tests | All 504 passed on macOS ARM64 and Linux ARM64. The count is 200 web, 275 jobs, nine rollout, three login, five crop, three mention scanner and nine translation tests. |
| PostgreSQL and PostGIS | Applied all 291 migrations. All 14 service-backed tests passed with the Linux dev binaries after an overlapping release build exhausted compiler memory. The release image ran the unit and browser suites separately. These comprise five SQL workflows, two Apple tests, three pool, cache and throttle scenarios and four HTTP scenarios. The isolated shell check also exercised the login limit across two processes. |
| [Router inventory](COVERAGE.md) | 441 API methods on 273 paths and all 80 original page paths matched. The inventory intercepts requests before handler execution. |
| [Pages](PAGES.md) | The HTTP page exercise passed. Two additional headless Chrome tests passed for editing, maps, alerts, model charts and live messaging. The chat test covered the current conversation, an earlier page and the inbox. |
| [Apple sign-in](README.md#sign-in-with-apple) | A loopback OAuth provider verified the signed client assertion and one-use code exchange. New and returning accounts, rejected state, nonce and audience, subject conflicts, session cookies and account linking passed. |
| [Jobs](jobs/INVENTORY.md) | The isolated command recorder saw 248 distinct jobs names. The authenticated page test ran restaurants:specials, covering the 249th. The tests include all 142 job names from the former package. Some exercise dry runs or refusal paths. |
| [Daily tools](jobs/DAILY.md) | The inventory checks 89 original tool names. The offline runner exercises scheduling, event evidence, forecasts, run limits, edits and duplicate decisions. The authenticated HTTP test covers pin creation and update through the running server. |
| [Operator tools](OPERATORS.md) | Tested the login and rollout controls locally. Exercised a generated crop, an invalid crop and a translation review file through the actual commands. No credentials or production systems were used. |
| Release image | Verified the build stamp against Git, checked a fresh challenge against a fixture pin and confirmed non-root execution. The image passed the runtime checks for health, signup, local mail verification and Redis. No node, nodejs, npm, npx, pnpm or yarn commands were installed. |
| [Browser performance](bench/browser-80581b9.json) | Chrome ran against the release on a disposable database with 751 regular pins and 121 dense fixtures. Same-day prepend moved the visible pin 0.45 px at 390 px and 0.13 px at 1600 px. No page errors were recorded. The headless Mac logged display-link warnings, so these are local measurements. |
| [Uncached scale benchmark](bench/README.md#same-database-comparison-at-ten-million-pins) | The first 9,975 responses and a further 36,575 in the paired run passed. At ten million synthetic pins and 1,000 clients the updated image had 1.3% lower median throughput. |
| [Mixed benchmark](bench/MIXED.md) | With 48 concurrent clients and 24 connections, the new image served 4,037 requests per second at 25.66 ms p95. See the report for cache rates and scope. |
| [Release checks](ROLLOUT.md) | Tests exercised proxy challenge handling, wrong release, wrong replica, stale responses, retry limits and leaving standby running on failure. Local processes handled SIGTERM and SIGINT and exited on the 15-second deadline for a stalled request. |

## External services

All five [provider checks](README.md#provider-checks) passed on macOS. Only disposable data was written.

| Provider | Verified | Limit |
| --- | --- | --- |
| Apple and Google | Read live OpenID metadata, matched the configured endpoints and parsed the public Apple signing keys | Production redirected to the unavailable page before user authorization |
| Stripe | Read the sandbox balance through the billing adapter and checked that live mode was false | No charge or settlement |
| Azure Blob Storage | Wrote and read a unique test blob using the storage adapter on local Azurite, removed it and verified absence | Local emulator |
| FAISS | Queried the running local index with a fixed test phrase and parsed valid matches | No hosted index or index writes |
| Web Push | Verified the configured public and private keys matched and constructed a signed request for a generated subscription | Used an example contact address and did not send the request |

### Production Apple check

After the other checks finished, an anonymous request to [production login](https://www.chronopin.com/login) returned HTTP 200 with Next.js assets and no Apple sign-in control. The public Apple entry point returned HTTP 302 to the login page with `oauth=unavailable`. There was no redirect to Apple to authorize a user. This checked the live site's availability only. The Rust release was tested locally and was never deployed. No production credentials, accounts or configuration were changed.

A live round trip needs an enabled Services ID and signing credentials on a deployment with the registered HTTPS callback. The [Apple configuration guide](README.md#sign-in-with-apple) lists the settings. The public response alone does not identify which setting is missing.

## What remains

- [The job map](jobs/COMMANDS.tsv) records all 153 original package entry points. The [script map](jobs/SCRIPTS.tsv) relates 346 former files to shared workflows, helper functions and data inputs. Tests do not establish identical output for every historical batch, provider or flag. See the [data provider differences](jobs/PARITY-DATA.md), [advertising](jobs/PARITY-ADS.md) and [publishing limits](jobs/DAILY.md).
- Remaining user-facing differences include some specialized page layouts, untranslated prose, live presence, and in-page playback for old external embeds. Browser JavaScript remains part of the client. The project needs no Node.js runtime or package manager.
- Live Apple and Google account sign-in remains unverified. Live mail and push delivery, cloud storage, payment settlement, other identity providers and live research feeds remain unverified. Local services and the read-only checks below cover selected paths only.
- Production readiness still requires transport review, monitoring and recovery tests. The release checks exercise a local proxy fixture, failure sequencing and process shutdown. No production rollout was performed.
- The [paired measurements](bench/comparison.md) against Next.js used a different dataset and an earlier build. The new synthetic benchmark measures timeline throughput and latency on local hardware. It cannot establish a production speedup.

Use the [local setup](README.md) with disposable data. The source archive leaves private snapshots and runtime credentials out.
