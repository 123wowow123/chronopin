# Market outcome photo review

The CLI lists missing outcomes, finds possible images and prepares a manifest for human review. It reads current pins instead of assuming old market IDs still identify the same events. None of these three commands uploads pictures or updates the database.

- `markets:photo-ids [--out FILE]` reports pin IDs, counts and the highest kind in lexical order, matching the archived inventory script.
- `markets:photo-gaps [--kind person|logo|cover] [--ids 1,2] [--skip 3,4] [--limit 5] [--odds FILE] [--wiki FILE] [--no-hints] [--out FILE]` checks cited Kalshi and Polymarket markets. It prioritizes pins with existing pictures, then greater dollar volume. Only open markets with at least three outcomes qualify. It considers ten leaders, ignores dates, thresholds and generic options and skips markets with a majority of unusable labels. Existing pictures match across casing, spacing, accents and initials. Chances are percentages rounded to one decimal or null. The result includes remaining qualifying markets after the requested limit.
- `markets:photo-leads --file PLAN [--wiki FILE] [--provider FILE] [--out FILE]` accepts a single pin and up to 500 labels without a database. The resulting `photos` array includes suggested local filenames and credits. Labels without a candidate appear under `unresolved`. Output files must be new.

A live scan sends market identifiers to the relevant providers and, for person hints, missing labels to English Wikipedia. `--no-hints` suppresses Wikipedia lookup during a scan. A matching article is a lead only. Verify the identity, copyright, source URL and credit before use. Unavailable markets are skipped, and missing Wikipedia replies leave hints empty.

For offline operation set `CHRONOPIN_OFFLINE=1`. Pass `--odds FILE` with a JSON object keyed by exact cited URL. Its values contain `title`, `closed` and `outcomes`, each with a `label` and a probability from 0 to 1 or null. Cached odds disable live requests. Optional `--wiki FILE` contains a saved MediaWiki query response with `normalized`, `redirects` and `pages` under `query`, including each article's `title`, `fullurl` and `original.source`.

## Candidate files

An example person plan follows.

```json
{"pinId":123,"kind":"person","labels":["Anna Bell",{"label":"Alex","title":"Alex Example"}]}
```

The optional `title` identifies a different Wikipedia page or provider name. Use one kind per plan. For logo or cover candidates these label objects also work.

- `{"label":"Finland","flag":"fi"}` uses Flagcdn.
- `{"label":"Brand","icon":"brand","color":"FFAA00"}` uses Simple Icons.
- `{"label":"Game","steam":123}` selects Steam library art.
- `{"label":"Montreal","title":"Montréal Canadiens","team":true}` matches the full team name against a saved ESPN teams response supplied with `--provider FILE`.
- `{"label":"Album","artist":"Artist"}` checks the album and artist against a saved iTunes response supplied with `--provider FILE`.
- Supply `label`, `imageSource`, `authorName` and `authorUrl` for an independently researched candidate. Source and credit links must use HTTPS.

A provider file disables live Wikipedia lookup. Supply a separate wiki response if needed. The command never fetches image bytes. Place authorized copies in the input directory under the suggested filenames and review the manifest. Preview with `markets:outcome-photos --file plan.json --input DIR --public-url HTTPS_URL`. Add `--dir STORE --apply` for a local import. The importer preserves a supplied HTTPS imageSource for attribution. Re-uploading the same picture without a source keeps the existing attribution. These commands consolidate the archived market scripts' recurring workflows. Session-specific substitutions, image download retries, automatic approvals and production publishing are excluded.

Public and full seed exports include outcome photo rows, forecasts and market impact assessments. Back up the corresponding image files separately.

## Mirror reviewed photos

`jobs markets:mirror-photos --ids 123,456 --input LOCAL_THUMB_DIR --public-url https://img.example.org/thumb --cache saved-pins.json --out plan.json` checks local JPEGs and produces a plan. Use the existing publishing cache format with a pins object mapping each source URL to an array containing exactly one remote id. Each request carries at most 30 photos.

For publication replace the cache with `--base URL --token-file FILE` and pass `--apply`. The configured object store receives the files under their existing names. The job reads them back and checks the bytes before sending the rows. Use the same public thumbnail prefix configured on the receiving server. A failure may leave files or earlier batches in the destination. No cloud account keys are looked up automatically. The original ad hoc batches that relied on private scratchpad files still require reviewed source media.

## Historical batches

The Rust command uses [saved data](../src/bin/jobs/sources/photo_batches.json) from the original market scripts. No absolute workstation paths or executable scripts are required. It checks the database for existing labels, preserving accents for display. It returns candidate plans with credits and filenames. The separate outcome-photo importer accepts a reviewed plan and corresponding local files.

~~~sh
jobs markets:photo-batch --batch flags --ids 21047 --out flags.json
jobs markets:photo-batch --batch teams --ids 1957 --provider espn.json
jobs markets:photo-batch --batch all --odds odds.json --wiki wiki.json
~~~

| Batch | Inputs |
| --- | --- |
| flags, logos, lima, infobox | Stored credits and links. Infobox images may have restrictions. Confirm reuse rights before importing. |
| covers | Steam identifiers and album names. Supply iTunes JSON with --provider to replay a search. |
| teams | ESPN leagues and aliases. --provider takes a teams response or an object keyed by league path. |
| wiki | The archived title and label mapping with Wikipedia image hints. |
| people, gaps, all | Recompute missing labels from market data, using the relevant archived pin selections or exclusions. |

Transient provider replies absent from the repository need a fresh lookup or saved fixture. No image is downloaded or published by these research commands.
