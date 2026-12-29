# Research and market data jobs

Use the Rust jobs executable with a development database. These commands print JSON. Review the output before adding `--apply`. Passing `--dry-run` prevents writes. An API target requires `--base` with its HTTPS origin or a local development origin and `--token-file` or CHRONOPIN_ADMIN_TOKEN for authenticated writes. Use the same database for discovery and the destination API for announcements because the job looks up existing pin IDs locally.

| Command | Operation and scope |
|---|---|
| `models:frontier-tag` | Reads a model chart from the local server on port 3080, `--base` or a JSON `--file` containing points with year, price, elo and pinId. Uses the chart's annual price and score ranking. Adds missing tags and preserves existing tags. |
| `series:attach --source fred --series CPIAUCSL --id 123` | Checks provider data and links a pin or every match for `--tag NAME`. Sources include eia, fred, ornn and epoch. Optional `--marked YYYY-MM-DD`, `--label TEXT` and `--remove`. Changes only the connected database. |
| `trends:discover --geo US,GB --min-traffic 200` | Scores trending RSS content, consolidates matching terms and searches existing titles and sources. `--all` includes nonpositive scores. A supplied XML file is attributed to the first region. Discovery is read only. |
| `ai:retirements --from 2026-01-01 --limit 40` | Parses the OpenAI deprecations page or HTML from `--file`. Uses the last shutdown day per announcement. Preview proposed pins or send with `--base` and `--apply`. |
| `commodities:oil` | Reads Kalshi WTI and Brent data or JSON from `--file` with a markets array. Previews proposed pins. With `--apply` and `--base`, publishes through the pin API. Existing confirmed settlement updates are eligible, otherwise specify `--refresh` to update previously imported events. |
| `jobs:prices` | Uses dated component price histories and product pages. Limit to `--feed cpu`, rtx, radeon, ram or ssd. `--file` with a feed accepts a cached history table and disables product requests. Merges by model and day. Writes locally with `--apply`. Adding `--base` also merges with the destination snapshot and checks the readback. |

The local fixture suite in `test-entertainment.sh` runs without external connectivity. It checks the database after repeated imports. Live source formats, remote writes, chart availability, scheduling and legacy output equivalence still need verification. For price feeds, a failed feed stops the run. Previously committed feeds remain saved.
