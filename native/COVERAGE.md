# Rust route coverage

Compared with Git revision `6765693`. The test sends each original method to the Axum router with application handlers intercepted. A match requires the correct route pattern and HTTP method. These numbers measure registration only. See [page notes](PAGES.md) and [jobs inventory](jobs/INVENTORY.md) for functional limitations.

The router matches **312 of 441 API methods**, at least one method on 209 of 273 API paths, and every original method on 177 paths. It also matches 80 of 80 page paths after removing language prefixes and route groups.

## API methods

| Reference path | Registered | Missing |
|---|---|---|
| `/api/admin/activity-seed` | | POST |
| `/api/admin/ad-placements` | GET PUT | |
| `/api/admin/adsense-slots` | GET PUT | |
| `/api/admin/amazon-tags` | GET | PUT |
| `/api/admin/auto-translate` | GET PUT | |
| `/api/admin/comment-reports/[commentId]` | DELETE | |
| `/api/admin/company-hub` | | GET PUT |
| `/api/admin/company-segments` | GET | PUT |
| `/api/admin/conflicts` | GET | POST PUT |
| `/api/admin/content-translations` | | GET POST |
| `/api/admin/daily-jobs` | | GET PUT |
| `/api/admin/daily-jobs/run` | | POST |
| `/api/admin/db/[table]/[key]` | GET PATCH PUT DELETE | |
| `/api/admin/db/[table]` | GET POST PATCH DELETE | |
| `/api/admin/db` | GET | |
| `/api/admin/hide-thin-pins` | GET PUT | |
| `/api/admin/industry-forecasts` | | PUT |
| `/api/admin/message-reports/[messageId]` | DELETE | |
| `/api/admin/multilingual` | GET PUT | |
| `/api/admin/person-campaigns` | | POST |
| `/api/admin/person-trades` | | POST |
| `/api/admin/personal-bag` | GET PUT | |
| `/api/admin/photo-reports/[photoId]` | DELETE | |
| `/api/admin/pins/author` | | POST |
| `/api/admin/pins/expire` | | POST |
| `/api/admin/pins` | POST | |
| `/api/admin/pro-tip-translations` | GET | POST |
| `/api/admin/restaurant-content/[id]` | GET PUT PATCH DELETE | |
| `/api/admin/restaurant-content` | GET POST | |
| `/api/admin/restaurant-seed` | POST | |
| `/api/admin/restaurant-specials/[id]` | GET PUT PATCH DELETE | |
| `/api/admin/restaurant-specials` | GET POST | |
| `/api/admin/site-verification` | GET PUT | |
| `/api/admin/slider-typing` | GET PUT | |
| `/api/admin/source-wikis` | | GET POST |
| `/api/admin/sponsored-ads/[id]/image` | | PUT |
| `/api/admin/sponsored-ads/[id]` | | GET PATCH DELETE POST |
| `/api/admin/sponsored-ads/[id]/translations` | | GET POST |
| `/api/admin/sponsored-ads` | | GET POST |
| `/api/admin/sponsored-ads/translations` | | GET |
| `/api/admin/stock-outlook` | | POST GET |
| `/api/admin/stock-search-interest` | | POST |
| `/api/admin/stock-week-forecast` | | POST |
| `/api/admin/ticker-alerts` | | POST |
| `/api/admin/timeline-confidence` | GET PUT | |
| `/api/admin/timeline-video` | GET PUT | |
| `/api/admin/traders` | | POST PUT |
| `/api/admin/translations/audit` | | GET |
| `/api/admin/translations` | | GET POST |
| `/api/admin/users` | POST | |
| `/api/admin/weekly-digest` | GET PUT | POST |
| `/api/ads/click` | | POST |
| `/api/ads` | | GET |
| `/api/advertise/ads/[id]/checkout` | | POST |
| `/api/advertise/ads/[id]/image` | | PUT |
| `/api/advertise/ads/[id]/portal` | | POST |
| `/api/advertise/ads/[id]` | | PATCH DELETE |
| `/api/advertise/ads` | | GET POST |
| `/api/billing/checkout` | | POST |
| `/api/billing/heavy/checkout` | | POST |
| `/api/billing/heavy/portal` | | POST |
| `/api/billing/portal` | | POST |
| `/api/billing/webhook` | | POST |
| `/api/bundle/checkout` | | POST |
| `/api/calendar/[kind]/[slug]` | GET | |
| `/api/committees/[committeeId]/wiki` | GET | POST |
| `/api/companies/[id]/block` | PUT DELETE | |
| `/api/companies/[id]/executives` | GET | PUT |
| `/api/companies/[id]/follow` | GET POST DELETE | |
| `/api/companies/[id]/parent` | GET | PUT |
| `/api/companies/[id]/wiki` | GET | POST |
| `/api/companies` | GET | |
| `/api/cultural-days` | GET | |
| `/api/dams` | GET | |
| `/api/dates` | GET | |
| `/api/digest/[id]/click` | | GET |
| `/api/digest/[id]/open` | | GET |
| `/api/ebay/account-deletion` | GET | POST |
| `/api/horoscope/me` | GET | |
| `/api/horoscope` | GET | |
| `/api/industry-forecasts` | GET | |
| `/api/jinsei` | GET | POST |
| `/api/listings/[id]/ratings` | POST | |
| `/api/listings/[id]` | GET PUT PATCH DELETE | |
| `/api/listings/map` | GET | |
| `/api/listings/media` | POST | |
| `/api/listings` | GET POST | |
| `/api/live/[id]/odds` | PUT | |
| `/api/live/[id]/stocks` | PUT | |
| `/api/live` | GET | |
| `/api/main/day` | GET | |
| `/api/main` | GET | |
| `/api/messages/[userId]/[messageId]/report` | POST | |
| `/api/messages/[userId]/[messageId]` | DELETE | |
| `/api/messages/[userId]/read` | POST | |
| `/api/messages/[userId]` | GET POST | |
| `/api/messages/media` | POST | |
| `/api/messages/people` | GET | |
| `/api/messages` | GET | |
| `/api/move-alerts/[id]` | DELETE | |
| `/api/move-alerts` | GET POST | |
| `/api/music/playlist` | GET | |
| `/api/music/preview/[id]` | GET | |
| `/api/notifications/read` | POST | |
| `/api/notifications` | GET | |
| `/api/on-this-day/[day]` | GET | |
| `/api/on-this-day` | GET | |
| `/api/own-tickers` | GET POST DELETE | |
| `/api/people/[id]/campaigns` | GET | |
| `/api/people/[id]/holdings` | GET | PUT |
| `/api/people/[id]` | GET | PUT |
| `/api/people/[id]/trade-watch` | GET POST DELETE | |
| `/api/people/[id]/trades` | GET | |
| `/api/people/[id]/wiki` | GET | PUT POST |
| `/api/people` | GET | POST |
| `/api/people/sidebar` | GET | |
| `/api/people/trade-watch` | GET POST DELETE | |
| `/api/pins.geojson` | GET | |
| `/api/pins/[id]/ai-feedback` | GET POST | |
| `/api/pins/[id]/aircraft-performance` | GET PUT DELETE | |
| `/api/pins/[id]/candidates` | GET | PUT DELETE |
| `/api/pins/[id]/car-performance` | GET PUT DELETE | |
| `/api/pins/[id]/comment/[commentId]/reaction` | PUT | |
| `/api/pins/[id]/comment/[commentId]/report` | POST | |
| `/api/pins/[id]/comment/[commentId]` | DELETE | |
| `/api/pins/[id]/comment` | GET POST | |
| `/api/pins/[id]/competitors` | GET | PUT DELETE |
| `/api/pins/[id]/critic-reviews` | GET PUT DELETE | |
| `/api/pins/[id]/dam` | GET PUT DELETE | |
| `/api/pins/[id]/datacenter` | GET PUT DELETE | |
| `/api/pins/[id]/dining` | GET PUT DELETE | |
| `/api/pins/[id]/duplicates/[otherId]` | PUT | |
| `/api/pins/[id]/duplicates` | GET | |
| `/api/pins/[id]/earnings-trends` | GET | |
| `/api/pins/[id]/eci-chart` | GET | |
| `/api/pins/[id]/energy` | GET PUT DELETE | |
| `/api/pins/[id]/event-info` | GET | PUT DELETE |
| `/api/pins/[id]/factory` | GET | PUT DELETE |
| `/api/pins/[id]/favorite` | POST DELETE | |
| `/api/pins/[id]/forecast` | GET | PUT DELETE |
| `/api/pins/[id]/game-info` | GET | PUT DELETE |
| `/api/pins/[id]/game-performance` | GET PUT DELETE | |
| `/api/pins/[id]/gas-car-performance` | GET PUT DELETE | |
| `/api/pins/[id]/hotel` | GET PUT DELETE | |
| `/api/pins/[id]/like` | POST DELETE | |
| `/api/pins/[id]/listings` | GET POST | |
| `/api/pins/[id]/llm-performance` | GET PUT DELETE | |
| `/api/pins/[id]/market-impact` | GET | PUT DELETE |
| `/api/pins/[id]/merchants` | | POST |
| `/api/pins/[id]/model-chart` | GET | |
| `/api/pins/[id]/model-training` | GET PUT DELETE | |
| `/api/pins/[id]/not-interested` | PUT DELETE | |
| `/api/pins/[id]/okf` | | GET |
| `/api/pins/[id]/outcome-photos` | GET | PUT |
| `/api/pins/[id]/param-chart` | GET | |
| `/api/pins/[id]/performance` | GET | PUT DELETE |
| `/api/pins/[id]/photos/[photoId]/flag` | POST | |
| `/api/pins/[id]/photos/[photoId]/reaction` | PUT | |
| `/api/pins/[id]/photos/[photoId]` | DELETE | |
| `/api/pins/[id]/photos` | GET POST | |
| `/api/pins/[id]/place` | | GET |
| `/api/pins/[id]/players` | GET | PUT DELETE |
| `/api/pins/[id]/power` | GET PUT DELETE | |
| `/api/pins/[id]/pro-tips` | GET | PUT DELETE |
| `/api/pins/[id]/product-name` | | PUT |
| `/api/pins/[id]/project` | GET PUT DELETE | |
| `/api/pins/[id]/purpose` | GET PUT DELETE | |
| `/api/pins/[id]/references` | POST | |
| `/api/pins/[id]/related` | GET | |
| `/api/pins/[id]/reviews` | GET PUT DELETE | |
| `/api/pins/[id]` | GET PUT PATCH DELETE | |
| `/api/pins/[id]/sales` | GET | PUT DELETE |
| `/api/pins/[id]/series` | GET | |
| `/api/pins/[id]/shop-click` | | POST |
| `/api/pins/[id]/shop` | | GET |
| `/api/pins/[id]/site-shape` | GET | |
| `/api/pins/[id]/sources` | | GET POST |
| `/api/pins/[id]/stocks` | GET | PUT |
| `/api/pins/[id]/subthread` | GET | PUT |
| `/api/pins/[id]/taste` | GET PUT DELETE | |
| `/api/pins/[id]/thread-suggestion` | | GET PUT |
| `/api/pins/[id]/thread-watch` | GET POST DELETE | |
| `/api/pins/[id]/time-horizon` | | GET |
| `/api/pins/[id]/trend` | GET | |
| `/api/pins/[id]/video-performance` | GET PUT DELETE | |
| `/api/pins/[id]/view` | | POST |
| `/api/pins/[id]/weather` | GET | |
| `/api/pins/autocomplete` | | GET |
| `/api/pins/duplicates` | GET | |
| `/api/pins/hazards` | GET | |
| `/api/pins/highlights` | GET | |
| `/api/pins/impressions` | | POST |
| `/api/pins/liked` | GET | |
| `/api/pins/map` | GET | |
| `/api/pins/place-counts` | GET | |
| `/api/pins/popular-queries` | GET | POST |
| `/api/pins/review-summaries` | GET | |
| `/api/pins` | GET POST | |
| `/api/pins/search` | GET | |
| `/api/pins/sentiments` | GET | PUT |
| `/api/pins/tag-counts` | GET | |
| `/api/pins/thread/[id]` | GET | |
| `/api/pins/watched` | GET | |
| `/api/pins/week-ahead` | GET | |
| `/api/place/autocomplete` | GET | |
| `/api/place/reverse` | GET | |
| `/api/place` | GET | |
| `/api/place/search` | GET | |
| `/api/podcasts/search` | GET | |
| `/api/podcasts/transcript` | | GET |
| `/api/premium/checkout` | | POST |
| `/api/premium/portal` | | POST |
| `/api/products/pictures` | | GET PUT |
| `/api/push` | GET | |
| `/api/push/subscription` | POST DELETE | |
| `/api/restaurants/guide` | | GET |
| `/api/saved-searches` | GET PUT | |
| `/api/scrape/images` | | GET |
| `/api/scrape` | | GET POST |
| `/api/search-alerts/[id]` | PATCH DELETE | |
| `/api/search-alerts` | GET POST | |
| `/api/specialty-days/[monthDay]` | GET | |
| `/api/specialty-days` | GET | |
| `/api/stocks/[symbol]/hurdle` | | GET |
| `/api/stocks/[symbol]` | GET | |
| `/api/trade-filings/[chamber]/[filingId]/wiki` | GET | POST |
| `/api/traders/[slug]` | GET | |
| `/api/traders/recent` | GET | |
| `/api/trades/high-volume` | GET | |
| `/api/trades/outlook` | GET | |
| `/api/trades/recent` | GET | |
| `/api/trades/search-interest` | GET | |
| `/api/users/[id]/block` | PUT DELETE | |
| `/api/users/[id]/follow` | GET POST DELETE | |
| `/api/users/[id]/following` | GET | |
| `/api/users/[id]/password` | PUT | |
| `/api/users/[id]/preferences` | PUT | |
| `/api/users/[id]` | GET DELETE | |
| `/api/users/[id]/wiki` | | GET POST |
| `/api/users/handle/check` | POST | |
| `/api/users/me/birth` | GET PUT | |
| `/api/users/me/blocks` | GET | |
| `/api/users/me/company-blocks` | GET | |
| `/api/users/me/not-interested` | GET | |
| `/api/users/me/picture` | PUT DELETE | |
| `/api/users/me` | GET PATCH | |
| `/api/users/me/verification` | POST | |
| `/api/users` | GET POST | |
| `/api/valuation-maps/[slug]` | | GET |
| `/api/viewer-country` | GET | |
| `/api/weather` | GET | |
| `/api/youtube/transcript` | | GET |
| `/auth/alibaba/callback` | GET | |
| `/auth/alibaba` | GET | |
| `/auth/alibabacn/callback` | GET | |
| `/auth/alibabacn` | GET | |
| `/auth/apple/callback` | POST GET | |
| `/auth/apple` | GET | |
| `/auth/digest-unsubscribe` | | GET POST |
| `/auth/facebook/callback` | GET | |
| `/auth/facebook` | GET | |
| `/auth/google/callback` | GET | |
| `/auth/google` | GET | |
| `/auth/local` | POST | |
| `/auth/verify-email` | GET | |
| `/embed/pin/[id]` | GET | |
| `/embed/widget.js` | GET | |
| `/llms.txt` | GET | |
| `/logout` | GET POST | |
| `/pin-not-found` | GET | |
| `/sitemap-restaurants.xml` | GET | |
| `/upload/fetchUrl` | | POST |
| `/upload/uploadFile` | | POST |

## Pages

| Original source | Route |
|---|---|
| `src/app/[lang]/(account)/admin/ads/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/bots/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/clicks/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/comments/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/digest/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/jobs/lint/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/jobs/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/landing/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/lint/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/listings/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/pins/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/search/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/settings/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/settings/translations/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/sponsored/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/users/page.tsx` | matched |
| `src/app/[lang]/(account)/admin/views/page.tsx` | matched |
| `src/app/[lang]/(account)/create/page.tsx` | matched |
| `src/app/[lang]/(account)/horoscope/page.tsx` | matched |
| `src/app/[lang]/(account)/listings/page.tsx` | matched |
| `src/app/[lang]/(account)/login/page.tsx` | matched |
| `src/app/[lang]/(account)/messages/page.tsx` | matched |
| `src/app/[lang]/(account)/notifications/page.tsx` | matched |
| `src/app/[lang]/(account)/notifications/trades/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/ads/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/blocked/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/following/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/notifications/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/password/page.tsx` | matched |
| `src/app/[lang]/(account)/profile/preferences/page.tsx` | matched |
| `src/app/[lang]/(account)/respond/[respondId]/page.tsx` | matched |
| `src/app/[lang]/(account)/signup/details/page.tsx` | matched |
| `src/app/[lang]/(account)/signup/page.tsx` | matched |
| `src/app/[lang]/(account)/update/[id]/page.tsx` | matched |
| `src/app/[lang]/(account)/verify-email/page.tsx` | matched |
| `src/app/[lang]/(timeline)/page.tsx` | matched |
| `src/app/[lang]/(timeline)/search/page.tsx` | matched |
| `src/app/[lang]/about/page.tsx` | matched |
| `src/app/[lang]/activities/[city]/page.tsx` | matched |
| `src/app/[lang]/activities/page.tsx` | matched |
| `src/app/[lang]/advertise/page.tsx` | matched |
| `src/app/[lang]/cars/page.tsx` | matched |
| `src/app/[lang]/companies/page.tsx` | matched |
| `src/app/[lang]/company/[slug]/[product]/page.tsx` | matched |
| `src/app/[lang]/company/[slug]/page.tsx` | matched |
| `src/app/[lang]/construction/page.tsx` | matched |
| `src/app/[lang]/contact/page.tsx` | matched |
| `src/app/[lang]/dams/page.tsx` | matched |
| `src/app/[lang]/election/[year]/page.tsx` | matched |
| `src/app/[lang]/embed/page.tsx` | matched |
| `src/app/[lang]/forecasts/[industry]/page.tsx` | matched |
| `src/app/[lang]/forecasts/page.tsx` | matched |
| `src/app/[lang]/heavy-use/page.tsx` | matched |
| `src/app/[lang]/map/page.tsx` | matched |
| `src/app/[lang]/music/page.tsx` | matched |
| `src/app/[lang]/on-this-day/[day]/page.tsx` | matched |
| `src/app/[lang]/on-this-day/page.tsx` | matched |
| `src/app/[lang]/people/page.tsx` | matched |
| `src/app/[lang]/person/[slug]/page.tsx` | matched |
| `src/app/[lang]/person/page.tsx` | matched |
| `src/app/[lang]/pin/[id]/[slug]/page.tsx` | matched |
| `src/app/[lang]/predictions/page.tsx` | matched |
| `src/app/[lang]/premium/page.tsx` | matched |
| `src/app/[lang]/privacy/page.tsx` | matched |
| `src/app/[lang]/products/page.tsx` | matched |
| `src/app/[lang]/restaurants/[region]/page.tsx` | matched |
| `src/app/[lang]/restaurants/china/page.tsx` | matched |
| `src/app/[lang]/restaurants/hainan/page.tsx` | matched |
| `src/app/[lang]/restaurants/japan/page.tsx` | matched |
| `src/app/[lang]/restaurants/page.tsx` | matched |
| `src/app/[lang]/restaurants/south-korea/page.tsx` | matched |
| `src/app/[lang]/restaurants/taiwan/page.tsx` | matched |
| `src/app/[lang]/search-guide/page.tsx` | matched |
| `src/app/[lang]/tag/[slug]/page.tsx` | matched |
| `src/app/[lang]/tags/page.tsx` | matched |
| `src/app/[lang]/terms/page.tsx` | matched |
| `src/app/[lang]/trades/outlook/page.tsx` | matched |
| `src/app/[lang]/trades/page.tsx` | matched |
| `src/app/[lang]/travel/page.tsx` | matched |
