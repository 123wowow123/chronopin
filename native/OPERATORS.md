# Workstation tools

Run `make build` in the Rust checkout. The binaries live under `native/target/release/`. The server image ships only `chronopin` and `jobs`. Use the other five commands on an operator workstation.

| Command | Purpose |
|---|---|
| admin_login | Read a password from a pipe, sign in to an explicit origin, verify administrator access, and save the token privately. Use the operating system's secure credential source. A production origin needs the explicit production switch. |
| recenter | [Preview and verify an image crop](RECENTER.md). Uses WebP. Applying a crop requires the freshness hash from a preview. |
| scan_mentions | Read pins.tsv and tags.tsv from a supplied directory and produce pairs2.json for manual review. Does not change pins. |
| translate | Prepare and check translations, audit a configured server, or submit reviewed batches. |
| rollout | [Preview an image rollout](ROLLOUT.md). No target is configured on this branch. The original production authorization rules continue to apply. |

## Translation review

Use a single locale per file. The initial export contains the source records and a cache mapping fragments to translation strings. Fill in the cache, then use the saved file as both input and cache. A different output path is required. This local example reads a saved pro-tip queue without sending content anywhere.

~~~sh
export CHRONOPIN_OFFLINE=1
native/target/release/translate --kind tip --locale es --input tips.json --out review.json
native/target/release/translate --kind tip --locale es --input review.json --cache review.json --out checked.json
~~~

- Pin queues use a pins array, tips use tips, and performance data uses panels. Secondary content uses a table name, kinds describing text and JSON fields, and a rows array. Pass --kind content --table NAME for these tables. Exported files can contain private data.
- The tool preserves markup, validates source hashes when available, and leaves incomplete records under review. A human reviewer must check context, omissions and attribution. Panel translations are returned as a merged copy for comparison with current chart data. They require manual application.
- For authorized online work, omit offline mode and supply an explicit --base instead of --input to read one page of the pin, tip or content queue. Use --limit and --after to control the page. The API accepts a loopback origin or the configured production origin. Set CHRONOPIN_ADMIN_TOKEN privately. Use --audit --base ORIGIN --out FILE to fetch the server's translation checks and content coverage.
- Only --google sends source fragments to a third party. It uses the Google web translation endpoint for uncached text. The service can change or limit requests. The offline tests do not contact Google.
- Only --publish REVIEWED.json --base ORIGIN --apply sends translations. Recheck the destination and review every row first. The server revalidates the source and returns skipped records on stale input. A failure can leave earlier batches or accepted rows saved. Fetch the queue again before retrying. No automated production cleanup runs from this command.

See [jobs](jobs/README.md) for database-local translation exports and other commands. Legacy instructions referencing package scripts, Python helpers or a VM rollout describe the reference checkout. Use the [command map](jobs/COMMANDS.tsv) for current entry points.
