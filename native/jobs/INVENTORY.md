# Original command inventory

Compared the 153 package commands from commit `3fc7838` with `jobs --help`. The jobs executable exposes 61 command names. See [behavior, options and limitations](README.md).

## Jobs commands covering the principal workflow (22)

`create:db`, `db:reset`, `db:check-pin-cache`, `backup:tables`, `clean:e2e`, `search:refresh`, `search:refresh:db`, `search:index:db`, `create:search`, `delete:search:pins`, `people:link-pins`, `activities:seed`, `restaurants:specials:seed`, `restaurants:specials`, `restaurants:special-pins`, `jobs:export`, `tags:sync`, `industry:forecasts`, `references:list`, `references:reasoning:list`, `references:reasoning:apply`, `wiki:mark-unusable`

## Jobs commands with known differences or missing functions (33)

`db:refresh`, `ads:pin`, `ads:products`, `ads:holiday`, `thumbs:pull`, `thumbs:small`, `thumbs:cards`, `images:prepared`, `create:data`, `backup:data`, `init:shebang`, `people:apply`, `people:assess`, `traders:seed`, `gov:wiki`, `companies:wiki`, `people:committees`, `people:oge-transcribed`, `people:wiki`, `people:radar`, `people:add-assessed`, `people:notes`, `people:sweep`, `people:gap`, `restaurants:seed`, `jobs:run`, `jobs:mcp`, `industry:ramp`, `industry:ornn`, `translations:sync`, `threads:models`, `references:apply`, `user-wiki:build`

## Pending Rust job ports (84)

`companies:logos`, `companies:describe`, `companies:marketcap`, `companies:local-names`, `companies:sentiment`, `products:pictures`, `companies:executives`, `companies:parents`, `people:import`, `people:trades`, `people:netizens`, `people:netizen-avatars`, `people:terms`, `people:campaigns`, `media:video-thumbs`, `media:screen`, `media:manga-scores`, `earthquakes`, `launches:upcoming`, `tv:premieres`, `health:trials`, `spacex:launches`, `media:awards`, `media:studio-locations`, `media:top-up`, `media:dedupe`, `media:videos`, `media:twitch`, `media:alt-videos`, `media:score-markets`, `markets:volume`, `merchants:prices`, `merchants:steam`, `players:backfill`, `merchants:movies`, `games:info`, `products:taste`, `products:carperf`, `restaurants:dining`, `restaurants:dining:prod`, `hotels:rubric:prod`, `games:markets`, `places:resolve`, `places:refresh`, `activities:photos`, `activities:photos:import`, `events:refresh`, `ai:retirements`, `sports:tournaments`, `astronomy:eclipses`, `trends:discover`, `jobs:prices`, `models:frontier-tag`, `series:attach`, `industry:forecasts:prod`, `threads:prequels`, `threads:predicted`, `commodities:oil`, `references:podcasts`, `duplicates:suggest`, `duplicates:verify`, `duplicates:feed`, `comments:sentiment`, `reviews:sentiment`, `reviews:sentiment:prod`, `reviews:critic:prod`, `products:competitors:prod`, `suggestions:review`, `wiki:sync`, `wiki:transcripts`, `wiki:refetch-blocked`, `wiki:recover-dead`, `okf:export`, `okf:lint`, `stocks:sync`, `wiki:export`, `wiki:apply`, `wiki:prod`, `specialty-days:build`, `on-this-day:build`, `specialty-days:translate`, `specialty-days:traditions`, `specialty-days:traditions-generate`, `favicon:build`

## Existing shell entry points outside the jobs executable (7)

`deploy`, `deploy:vm`, `deploy:image`, `deploy:faiss`, `warm`, `db:pull-prod`, `thumbs:push`

## Application and test infrastructure outside the jobs executable (7)

`dev`, `build`, `start`, `lint`, `typecheck`, `test`, `test:e2e`

## Additional jobs commands

`db:check-estimated-location`, `e2e:admin`, `e2e:product-pin`, `e2e:setting`, `e2e:verify-link`, `industry:btos`

The inventory counts command names, including aliases. It excludes standalone scripts without a package command and does not imply that every API, plugin, external service or job tool has a native implementation.
