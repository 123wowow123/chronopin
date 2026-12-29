# Original command inventory

Compared the 153 package commands from commit `6765693` with `jobs --help`. The jobs executable lists 249 command names, including 142 from the original package. See [behavior, options and limitations](README.md).

## Jobs commands covering the principal workflow (36)

`create:db`, `db:reset`, `warm`, `db:check-pin-cache`, `backup:tables`, `clean:e2e`, `search:refresh`, `search:refresh:db`, `search:index:db`, `create:search`, `delete:search:pins`, `companies:marketcap`, `companies:local-names`, `people:link-pins`, `people:netizens`, `activities:seed`, `restaurants:specials:seed`, `restaurants:specials`, `restaurants:special-pins`, `astronomy:eclipses`, `jobs:export`, `tags:sync`, `industry:forecasts`, `threads:prequels`, `references:list`, `references:reasoning:list`, `references:reasoning:apply`, `duplicates:suggest`, `duplicates:feed`, `wiki:mark-unusable`, `specialty-days:build`, `on-this-day:build`, `specialty-days:translate`, `specialty-days:traditions`, `specialty-days:traditions-generate`, `favicon:build`

## Jobs commands with known differences or missing functions (106)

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
