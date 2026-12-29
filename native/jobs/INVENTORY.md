# Original command inventory

Compared the 153 package commands from commit `6765693` with `jobs --help`. The jobs executable exposes 143 command names. See [behavior, options and limitations](README.md).

## Jobs commands covering the principal workflow (35)

`create:db`, `db:reset`, `db:check-pin-cache`, `backup:tables`, `clean:e2e`, `search:refresh`, `search:refresh:db`, `search:index:db`, `create:search`, `delete:search:pins`, `companies:marketcap`, `companies:local-names`, `people:link-pins`, `people:netizens`, `activities:seed`, `restaurants:specials:seed`, `restaurants:specials`, `restaurants:special-pins`, `astronomy:eclipses`, `jobs:export`, `tags:sync`, `industry:forecasts`, `threads:prequels`, `references:list`, `references:reasoning:list`, `references:reasoning:apply`, `duplicates:suggest`, `duplicates:feed`, `wiki:mark-unusable`, `specialty-days:build`, `on-this-day:build`, `specialty-days:translate`, `specialty-days:traditions`, `specialty-days:traditions-generate`, `favicon:build`

## Jobs commands with known differences or missing functions (102)

`db:refresh`, `ads:pin`, `ads:products`, `ads:holiday`, `thumbs:pull`, `thumbs:small`, `thumbs:cards`, `images:prepared`, `create:data`, `backup:data`, `init:shebang`, `companies:logos`, `companies:describe`, `companies:sentiment`, `products:pictures`, `companies:executives`, `companies:parents`, `people:import`, `people:apply`, `people:assess`, `traders:seed`, `people:netizen-avatars`, `gov:wiki`, `companies:wiki`, `people:committees`, `people:terms`, `people:oge-transcribed`, `people:wiki`, `people:radar`, `people:add-assessed`, `people:notes`, `people:sweep`, `people:gap`, `media:video-thumbs`, `media:screen`, `media:manga-scores`, `earthquakes`, `launches:upcoming`, `tv:premieres`, `health:trials`, `spacex:launches`, `media:awards`, `media:studio-locations`, `media:top-up`, `media:dedupe`, `media:videos`, `media:twitch`, `media:alt-videos`, `media:score-markets`, `markets:volume`, `merchants:prices`, `merchants:steam`, `players:backfill`, `merchants:movies`, `games:info`, `products:taste`, `products:carperf`, `restaurants:dining`, `restaurants:dining:prod`, `hotels:rubric:prod`, `games:markets`, `places:resolve`, `places:refresh`, `restaurants:seed`, `activities:photos`, `activities:photos:import`, `events:refresh`, `ai:retirements`, `sports:tournaments`, `trends:discover`, `jobs:prices`, `jobs:run`, `jobs:mcp`, `models:frontier-tag`, `series:attach`, `industry:forecasts:prod`, `industry:ramp`, `industry:ornn`, `translations:sync`, `threads:models`, `threads:predicted`, `commodities:oil`, `references:apply`, `references:podcasts`, `duplicates:verify`, `comments:sentiment`, `reviews:sentiment`, `reviews:sentiment:prod`, `reviews:critic:prod`, `products:competitors:prod`, `suggestions:review`, `wiki:sync`, `wiki:transcripts`, `wiki:refetch-blocked`, `wiki:recover-dead`, `okf:export`, `okf:lint`, `user-wiki:build`, `stocks:sync`, `wiki:export`, `wiki:apply`, `wiki:prod`

## Pending Rust job ports (2)

`people:trades`, `people:campaigns`

## Existing shell entry points outside the jobs executable (7)

`deploy`, `deploy:vm`, `deploy:image`, `deploy:faiss`, `warm`, `db:pull-prod`, `thumbs:push`

## Application and test infrastructure outside the jobs executable (7)

`dev`, `build`, `start`, `lint`, `typecheck`, `test`, `test:e2e`

## Additional jobs commands

`db:check-estimated-location`, `e2e:admin`, `e2e:product-pin`, `e2e:setting`, `e2e:verify-link`, `industry:btos`

The inventory counts command names, including aliases. It excludes standalone scripts without a package command and does not imply that every API, plugin, external service or job tool has a native implementation.
