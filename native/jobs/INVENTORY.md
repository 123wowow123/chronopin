# Original command inventory

The [command map](COMMANDS.tsv) lists every package command at revision *6765693* and the Rust entry point or replacement. Of the 153 commands, 142 are invoked through the jobs executable. Four are handled by the workstation rollout tool and seven by Cargo, Make or a built binary. The jobs help text lists 249 names including new utilities.

## What the tests exercise

The [combined shell runner](test-suite.sh) records only the command name on invocation. It checks 248 distinct names against the help output, including 141 original commands, using disposable services and saved inputs. The HTTP page test runs restaurants:specials through the authenticated API. The tests include ordinary calls, local writes, output checks, dry runs, and negative cases such as refusing init:shebang in production mode. The rollout tests use a recording command runner. Command coverage alone cannot verify live services or every option.

The [file map](SCRIPTS.tsv) relates the 346 former scripts to replacement commands, shared helpers and data inputs. See [behavior and options](README.md), [scheduled jobs](DAILY.md), [data providers](PARITY-DATA.md) and [advertising](PARITY-ADS.md) for current behavior and limitations.

## Original behavior review

The initial review classified 36 principal workflows and flagged 106 for differences in options, sources, publishing or outputs. The following lists preserve that baseline for follow-up. Some differences have since been addressed, including missing daily tools, profile import flags, company enrichment, predictions, advertising and Steam. A complete comparison with production remains open.

### Principal workflow covered in the first review (36)

`create:db`, `db:reset`, `warm`, `db:check-pin-cache`, `backup:tables`, `clean:e2e`, `search:refresh`, `search:refresh:db`, `search:index:db`, `create:search`, `delete:search:pins`, `companies:marketcap`, `companies:local-names`, `people:link-pins`, `people:netizens`, `activities:seed`, `restaurants:specials:seed`, `restaurants:specials`, `restaurants:special-pins`, `astronomy:eclipses`, `jobs:export`, `tags:sync`, `industry:forecasts`, `threads:prequels`, `references:list`, `references:reasoning:list`, `references:reasoning:apply`, `duplicates:suggest`, `duplicates:feed`, `wiki:mark-unusable`, `specialty-days:build`, `on-this-day:build`, `specialty-days:translate`, `specialty-days:traditions`, `specialty-days:traditions-generate`, `favicon:build`

### Commands flagged in the first review (106)

`db:refresh`, `ads:pin`, `ads:products`, `ads:holiday`, `db:pull-prod`, `thumbs:push`, `thumbs:pull`, `thumbs:small`, `thumbs:cards`, `images:prepared`, `create:data`, `backup:data`, `init:shebang`, `companies:logos`, `companies:describe`, `companies:sentiment`, `products:pictures`, `companies:executives`, `companies:parents`, `people:import`, `people:apply`, `people:assess`, `people:trades`, `traders:seed`, `people:netizen-avatars`, `gov:wiki`, `companies:wiki`, `people:committees`, `people:terms`, `people:oge-transcribed`, `people:campaigns`, `people:wiki`, `people:radar`, `people:add-assessed`, `people:notes`, `people:sweep`, `people:gap`, `media:video-thumbs`, `media:screen`, `media:manga-scores`, `earthquakes`, `launches:upcoming`, `tv:premieres`, `health:trials`, `spacex:launches`, `media:awards`, `media:studio-locations`, `media:top-up`, `media:dedupe`, `media:videos`, `media:twitch`, `media:alt-videos`, `media:score-markets`, `markets:volume`, `merchants:prices`, `merchants:steam`, `players:backfill`, `merchants:movies`, `games:info`, `products:taste`, `products:carperf`, `restaurants:dining`, `restaurants:dining:prod`, `hotels:rubric:prod`, `games:markets`, `places:resolve`, `places:refresh`, `restaurants:seed`, `activities:photos`, `activities:photos:import`, `events:refresh`, `ai:retirements`, `sports:tournaments`, `trends:discover`, `jobs:prices`, `jobs:run`, `jobs:mcp`, `models:frontier-tag`, `series:attach`, `industry:forecasts:prod`, `industry:ramp`, `industry:ornn`, `translations:sync`, `threads:models`, `threads:predicted`, `commodities:oil`, `references:apply`, `references:podcasts`, `duplicates:verify`, `comments:sentiment`, `reviews:sentiment`, `reviews:sentiment:prod`, `reviews:critic:prod`, `products:competitors:prod`, `suggestions:review`, `wiki:sync`, `wiki:transcripts`, `wiki:refetch-blocked`, `wiki:recover-dead`, `okf:export`, `okf:lint`, `user-wiki:build`, `stocks:sync`, `wiki:export`, `wiki:apply`, `wiki:prod`

## Deployment commands in the [Rust rollout client](../ROLLOUT.md) (4)

`deploy`, `deploy:vm`, `deploy:image`, `deploy:faiss`

## Application and test infrastructure outside the jobs executable (7)

`dev`, `build`, `start`, `lint`, `typecheck`, `test`, `test:e2e`

See [the daily runner](DAILY.md), [data job evidence](PARITY-DATA.md) and [advertising](PARITY-ADS.md) for differences by operation.

## Additional jobs commands

The following names include consolidated batch workflows and new utilities. A command name does not establish equivalence with a legacy script. See [the file inventory](SCRIPTS.tsv) for the original entry points, including helper modules and tests. Read the linked workflow guides before running an import.

- `activities:sync-fixes`
- `ads:audit-relevance`
- `boundaries:centres`, `boundaries:fetch`, `boundaries:import`, `boundaries:research-wikis`
- `company:hub-draft`, `company:media`
- `construction:apply`, `construction:dams`, `construction:estimates`, `construction:media`, `construction:power`, `construction:research`, `construction:status`, `construction:timelines`, `construction:titles`
- `data:china-ranges`
- `db:check-estimated-location`, `db:dump-local`
- `e2e:admin`, `e2e:product-pin`, `e2e:setting`, `e2e:verify-link`
- `earnings:annual`
- `events:earthquakes`, `events:gdacs`, `events:storm-imagery`, `events:storms`, `events:volcanoes`
- `factories:capability`
- `hardware:perf`
- `hotels:expand-travel-shelves`, `hotels:prices`, `hotels:resort-reviews`, `hotels:resort-rubrics`, `hotels:seed-budget-friendly-resorts`
- `industry:btos`, `industry:ornn-row`
- `jobs:check-outlook`, `jobs:restore-credits`, `jobs:restore-series`, `jobs:thin-drafts`, `jobs:tick`
- `markets:contenders`, `markets:mirror-photos`, `markets:outcome-photos`, `markets:photo-batch`, `markets:photo-gaps`, `markets:photo-ids`, `markets:photo-leads`
- `models:perf-tiles`, `models:personality`
- `music:catalog`, `music:drafts`, `music:media`, `music:seed`, `music:wikis`
- `people:autopilot`, `people:districts`, `people:full-profiles`, `people:holdings`, `people:ptr-probe`
- `places:geocode-missing`
- `power:backfill`, `power:campuses`, `power:cooling`, `power:epoch`, `power:export`, `power:normalize`, `power:nuclear`, `power:plant-shapes`, `power:seed`, `power:site-shapes`, `power:titles`, `power:wikis`
- `products:batch`, `products:blurbs`, `products:picture-gather`, `products:picture-sheets`, `products:picture-upload`, `products:pictures-load`, `products:review-audit`, `products:review-dates`, `products:review-replay`
- `restaurants:audit-guides`, `restaurants:backfill-media`, `restaurants:check-fallback`, `restaurants:dining-reviews`, `restaurants:import-guide`, `restaurants:import-special-menu`, `restaurants:menu-reviews`, `restaurants:merge-guides`, `restaurants:repair-specials`, `restaurants:upload-dishes`, `restaurants:upload-pins`, `restaurants:upload-specials`
- `routes:course-line`, `routes:osm-line`, `routes:osm-route`, `routes:prod`, `routes:race-circuits`
- `sales:cars`, `sales:rows`
- `summarize:dump`, `summarize:set`
- `tags:product-lifecycle`

[Calendar](CALENDAR.md) · [China Ranges](CHINA_RANGES.md) · [Entertainment](ENTERTAINMENT.md) · [Geodata](GEODATA.md) · [Hospitality](HOSPITALITY.md) · [Imports](IMPORTS.md) · [Market Photos](MARKET_PHOTOS.md) · [Music](MUSIC.md) · [People](PEOPLE.md) · [Power](POWER.md) · [Research](RESEARCH.md) · [Sources](SOURCES.md)
