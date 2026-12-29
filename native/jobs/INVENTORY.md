# Original command inventory

Compared the 153 package commands from commit `6765693` with `jobs --help`. The jobs executable exposes 93 command names. See [behavior, options and limitations](README.md).

## Jobs commands covering the principal workflow (33)

`create:db`, `db:reset`, `db:check-pin-cache`, `backup:tables`, `clean:e2e`, `search:refresh`, `search:refresh:db`, `search:index:db`, `create:search`, `delete:search:pins`, `companies:marketcap`, `companies:local-names`, `people:link-pins`, `people:netizens`, `activities:seed`, `restaurants:specials:seed`, `restaurants:specials`, `restaurants:special-pins`, `astronomy:eclipses`, `jobs:export`, `tags:sync`, `industry:forecasts`, `threads:prequels`, `references:list`, `references:reasoning:list`, `references:reasoning:apply`, `wiki:mark-unusable`, `specialty-days:build`, `on-this-day:build`, `specialty-days:translate`, `specialty-days:traditions`, `specialty-days:traditions-generate`, `favicon:build`

## Jobs commands with known differences or missing functions (54)

`db:refresh`, `ads:pin`, `ads:products`, `ads:holiday`, `thumbs:pull`, `thumbs:small`, `thumbs:cards`, `images:prepared`, `create:data`, `backup:data`, `init:shebang`, `companies:logos`, `companies:describe`, `companies:sentiment`, `people:apply`, `people:assess`, `traders:seed`, `people:netizen-avatars`, `gov:wiki`, `companies:wiki`, `people:committees`, `people:terms`, `people:oge-transcribed`, `people:wiki`, `people:radar`, `people:add-assessed`, `people:notes`, `people:sweep`, `people:gap`, `media:video-thumbs`, `media:dedupe`, `merchants:prices`, `merchants:steam`, `players:backfill`, `games:info`, `products:taste`, `products:carperf`, `restaurants:dining`, `restaurants:seed`, `activities:photos`, `activities:photos:import`, `jobs:run`, `jobs:mcp`, `industry:ramp`, `industry:ornn`, `translations:sync`, `threads:models`, `threads:predicted`, `references:apply`, `comments:sentiment`, `reviews:sentiment`, `user-wiki:build`, `wiki:export`, `wiki:apply`

## Pending Rust job ports (52)

`products:pictures`, `companies:executives`, `companies:parents`, `people:import`, `people:trades`, `people:campaigns`, `media:screen`, `media:manga-scores`, `earthquakes`, `launches:upcoming`, `tv:premieres`, `health:trials`, `spacex:launches`, `media:awards`, `media:studio-locations`, `media:top-up`, `media:videos`, `media:twitch`, `media:alt-videos`, `media:score-markets`, `markets:volume`, `merchants:movies`, `restaurants:dining:prod`, `hotels:rubric:prod`, `games:markets`, `places:resolve`, `places:refresh`, `events:refresh`, `ai:retirements`, `sports:tournaments`, `trends:discover`, `jobs:prices`, `models:frontier-tag`, `series:attach`, `industry:forecasts:prod`, `commodities:oil`, `references:podcasts`, `duplicates:suggest`, `duplicates:verify`, `duplicates:feed`, `reviews:sentiment:prod`, `reviews:critic:prod`, `products:competitors:prod`, `suggestions:review`, `wiki:sync`, `wiki:transcripts`, `wiki:refetch-blocked`, `wiki:recover-dead`, `okf:export`, `okf:lint`, `stocks:sync`, `wiki:prod`

## Existing shell entry points outside the jobs executable (7)

`deploy`, `deploy:vm`, `deploy:image`, `deploy:faiss`, `warm`, `db:pull-prod`, `thumbs:push`

## Application and test infrastructure outside the jobs executable (7)

`dev`, `build`, `start`, `lint`, `typecheck`, `test`, `test:e2e`

## Additional jobs commands

`db:check-estimated-location`, `e2e:admin`, `e2e:product-pin`, `e2e:setting`, `e2e:verify-link`, `industry:btos`

The inventory counts command names, including aliases. It excludes standalone scripts without a package command and does not imply that every API, plugin, external service or job tool has a native implementation.
