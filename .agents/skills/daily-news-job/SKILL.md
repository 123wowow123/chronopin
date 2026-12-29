---
name: daily-news-job
description: >-
  Use this skill when running, resuming or repairing the Chronopin daily pin jobs (midnight and the
  06:00 / 18:00 America/Los_Angeles news run): working the revisit queue, scoring sentiment, repairing
  content/identity mismatches (resort vs data-center collisions), resolving review marks, and deciding
  what to queue versus fix.
---

# Daily news job runbook

Authoritative detail lives in `docs/okf/scraping/daily-jobs.md` (see `#keep-pins-right`, `### revisits`,
`### factoryProfiles`, `### modelRubrics`, `### predictionMarkets`). Read the relevant section before acting.
Job pins and edits must reach production (www.chronopin.com), not only local.

## Component price history

The scheduler handles PC component prices independently at midnight. Manual midnight runs refresh automatically. Check the `refresh_component_prices` action for missing series. See `docs/okf/scraping/daily-jobs.md#componentprices` for price-only recovery. Do not confuse these retail prices with hourly Ornn rentals.

## Standing authorizations (AGENTS.md, owner instructions 2026-10-13 and 2026-10-28)

- Apply routine, researched updates **without asking again**: sentiment scores, event/ticket readings,
  verified factual or date corrections, including pins whose author is outside the curator allowlist.
- If the curator helper refuses (allowlist), use the **authenticated admin APIs** and preserve the original author.
- Repair content/identity mismatches during the run, including queued resort/data-center collisions.
  Research both subjects and the existing canonical pins, fix company links and inherited metadata in
  **both environments**, then verify readbacks and pending queues.
- This covers content maintenance only. **Production deployment is a separate explicit request.**

## Always complete the whole run (owner, 2026-11-01)

A news run is not done until every task `begin_job` returns has been worked. Never close it after only
sentiment and a sample. All of these are mandatory every run:

- **Revisits:** research every queued item from opened pages and fix or resolve it (queue only a specific evidence gap).
- **Event info:** read 40 pins per run (the doc's cap), two per `pending_event_info` call, comparing each against
  its saved row. Rows set by hand (`source: hand`) are never replaced by `record_event_info` and so stay at the head
  of the queue: compare them with the pages, correct supported facts, and advance `checkedAt` with
  `PUT /api/pins/:id/event-info` (`source: "hand"`, current `checkedAt`) on local and production. Refresh the tokens with the `admin-login-refresh` skill
  (saved to `.scrape/admin.token` for prod and `.scrape/admin-local.token`). Never print them.
- **Every other task in the list** (weekReview, freshSources, pinAds, holidayAds, adTranslations, personTrades,
  tickerAlerts, stockOutlook, traderPositions, threadPredicted, productLifecycle, productCompetitors, factoryProfiles, steamPlayers, breakingNews,
  trends (`.agents/skills/google-trends-pins/`), specialDayFreebies (`.agents/skills/special-day-freebies/`), predictionMarkets incl. Brent/WTI, earthquakes, stormTracks, layoffs, hiringJobCreation, modelScores,
  modelRubrics, horoscopes, industryForecasts, productSales, outcomePhotos, marketImpact, sentiment).
- **Housekeeping:** create/update pins as the tasks require, write the `docs/okf/scraping/news-YYYY-MM-DD-{am,pm}.md`
  run note and pass `native/target/release/jobs okf:lint --dir docs/okf` before `finish_job`.

If a task truly cannot be done (API failure, run limit, session limit), name that task and the reason in the
`finish_job` report. "Ran out of time" or "too large" is not an acceptable skip; keep working.

### Split across sessions (owner, 2026-11-01)

One session cannot do all 24 tasks at full depth, so a news run is worked in lanes, one lane per session,
until every lane is done for that 06:00 / 18:00 slot. Lanes:

1. **Maintenance:** revisits (every mark, including AI-model rubric/review marks), weekReview, freshSources, pinGangHandoff (`scripts/jobs/pingang_handoff.py --apply`; see daily-jobs.md#pinganghandoff).
2. **Event info:** 40 pins (20 calls), hand-set rows handled by the admin PUT above.
3. **Markets and new events:** predictionMarkets (incl. Brent/WTI), threadPredicted, breakingNews, trends (google-trends-pins skill), specialDayFreebies, earthquakes,
   stormTracks, layoffs (confirmed sweep, then the forecast pass: Blind/Layoffs.fyi/TrueUp/Reddit via the owner's Chrome login -> `Predicted`/`Rumor` pins with estimated date, headcount range and site; daily-jobs.md#layoffs), hiringJobCreation.
4. **Scores and rubrics:** modelScores, modelRubrics, horoscopes, industryForecasts, productSales, outcomePhotos, marketImpact, sentiment.
5. **Ads and products:** pinAds, holidayAds, adTranslations, personTrades, tickerAlerts, stockOutlook, traderPositions, productLifecycle,
   productCompetitors, factoryProfiles, steamPlayers.

   **stockOutlook** (owner, 2026-12-06: top bullish and bearish stock of the week on `/trades`, every 06:00 and 18:00 run): call `stock_outlook_evidence` (production's pins and Nasdaq prices when the run writes there, plus each stock's Google search interest, `searchInterest`, read by the job itself; if `source` is `local` or `warning` is set, `get_pin` the cited pins and check their start dates first), weigh it with `pins_this_week`, `pins_changed_since_last_run` and your own searches (earnings dates from the company's announcement, guidance, news), then `save_stock_outlook` with one bullish and one bearish stock (different symbols), own-words reasoning of 40 to 600 characters with dates and what would change the view, and 1 to 6 existing pins as evidence. Never invent a catalyst; it is a projection, not advice. Then call `save_stock_week_forecast` (the "This week" column on `/trades`) for the two picks, every ticker on the high-volume panels, **and every personal ticker** readers added (`SELECT "symbol", count(*) FROM "OwnTicker" GROUP BY 1` via `scripts/prod-sql.sh` on stdin; not in the evidence call), each with a sourced reason of 30 to 400 characters or "no dated catalyst found"; a local missing-table error means run `native/target/release/jobs create:db`. After both picks and all batches, verify each morning and evening run with `native/target/release/jobs jobs:check-outlook <run-id>`. Report both latest forecasts and timestamps. Resolve or flag any mismatch. Full procedure in `docs/okf/scraping/daily-jobs.md#stockoutlook`.

   **outcomePhotos** (thumbnails in front of each odds bar, `PinOutcomePhoto`, `kind` person|logo|cover): run `outcome_photo_status` three times, default (people), `kind: 'logo'` (teams, parties, companies, countries, flags) and `kind: 'cover'` (films, albums, games), skipping pins that are not that kind. Sources that work: people from Wikipedia lead, ESPN headshots, roster/press pages; team logos from `site.api.espn.com/apis/site/v2/sports/<sport>/<league>/teams` (save **every** team of the league under its full name and its city, the market's top 10 changes); flags from `flagcdn.com/w640/<iso>.png`; brand icons from `cdn.simpleicons.org/<slug>/<hex>`; album art from the iTunes Search API (`artworkUrl100` with `600x600bb`, check the artist); Steam only has landscape art for unreleased games (skip). There is no licence filter (non-free logos, posters and covers are fine, credited). The Wikipedia summary/pageimages API skips non-free files, so read the **infobox** instead: `action=parse&prop=text&section=0` and take the first `<img>` in `table.infobox` (rewrite `thumb.wikimedia.org` to `upload.wikimedia.org`, drop `/thumb/.../NNNpx-`); that gives party and bank logos, film posters, game covers and album covers. Check the file name (screenshots, buildings). Minor candidates with no Wikipedia photo: a news interview's `og:image` (El Peruano for Peru); wide studio shots defeat the attention crop, so view the saved tile and re-crop the face by hand. Songs: iTunes `lookup?id=<artistId>&entity=song&limit=200` (search ranks other artists first). Wikimedia image downloads answer 429 after one or two files: space saves 45 s apart and wait 11 minutes after a 429; never retry in a burst. Full procedure and traps: `docs/okf/scraping/daily-jobs.md#outcomephotos`.

Each session names its lane in the run note (`news-YYYY-MM-DD-{am,pm}.md`, one section per lane) and lists the
lanes still open at the top, so the next session starts there. Do not start a new run for a lane; add to the
slot's note. Only one run may be open at a time and a run left open past 3 hours is cut off. Prefer working the lanes inside one open run (no MCP reconnect needed, because the tools are bound to the run); only when the run nears 3 hours close it and open the next with `native/target/release/jobs jobs:run --job news --prepare --out <private-directory>`, then reconnect `chronopin` in the MCP panel.

## Procedure

1. Work the revisit queue first. For each item, research from opened pages (not search snippets).
2. Before scoring a pin, **verify its current text hash**; a stale hash means the text changed since review.
3. When a fresh reading supplies no event details, **preserve** existing event details. Compare local and production native event-info readbacks after replay; empty refreshes may diverge. After researching a hand reading, advance only `checkedAt` if the tool leaves it due.
4. Do not score unrelated text for a company (a resort mention is not data-center sentiment).
5. Save through the real API so live feed, search and duplicate checks fire. Never PUT a partial body: GET
   omits null fields and PUT writes every column, so round-trip the whole pin.
6. Read each saved change back (local and prod), confirm the pending queues drained, **then** resolve review marks.
7. In the sentiment task, `review_research_gaps` also returns `construction`: development pins nearing completion
   or with local news. Add 3-5 dated, scored reaction excerpts (`save_researched_reviews`, `PinCriticReview`; see
   `construction-pin-research` section 6), never comments. Pins keep their excerpts across runs: add new ones only
   for fresh coverage.
8. Run the per-run tasks the doc lists (factoryProfiles, modelRubrics, productCompetitors, predictionMarkets,
   Brent/WTI) and update the run note in `docs/okf/scraping/` (for example `news-YYYY-MM-DD-pm.md`).
   **Every note starts with OKF frontmatter** (`type: Log`, `title`, `description`, `tags`, `generated`; copy the
   header of the previous run note) or `native/target/release/jobs okf:lint --dir docs/okf` fails. Run that test before finishing.

**`update_pin` can write production only (run 119, 2026-12-22):** after editing with it, read the same pin on
local and production; copy the changed fields to local with a whole-pin `PUT` when local is behind. Match by
`sourceUrl` (ids can differ) and do not copy `parentId`.

## Do the recommended option (owner, 2026-12-15)

Don't finish a run by asking which way to go: apply the recommended option and report it. Scope and limits:
`run-news-job` "Do the recommended option, don't ask".

## What to queue

Queue only: a specific unresolved evidence gap, a conflict between sources, an API failure, or work beyond
run limits. State the reason. **Never queue because of an allowlist mismatch alone.**

## Guardrails

- **Curator desks:** `src/server/jobs/curators.ts` (`CURATORS`) is the one list of desks the job tools accept, and the
  `create_pin` description is built from it. Before saying a desk "does not exist", check prod
  (`python3 scripts/jobs/curators_diff.py`, or `/api/admin/db/User?userName.like=%25Desk%25`). A new desk is added to
  `CURATORS` in the same change that creates the account. The prod-vs-registry diff was emptied on 2026-11-14
  (55 desks); `@CityDesk` (412, civic and city events) had been missing.

- Owner instruction (2026-10-30): leave pin translations to the translation agent unless explicitly requested in this conversation. Do not run `sync_translations.py`, `/api/admin/translations` or hand pin translations as part of research/editing; report the handoff.

- Citations in `longFormSummary` are `<cite data-ref="URL"></cite>` tags (rendered as numbered references), never
  `<a href>` links labelled with the site name ("Wccftech") and never literal `[1]` text. When you touch a pin whose
  summary has site-name links, convert them (same URL, put the tag after the sentence's period, one tag per source).
  The URL must match one of the pin's references (owner, 2026-11-01, pin 20696); if an anchor's URL is not a
  reference yet, add it as one (`addReferences`) and cite it. Unwrap `(<a>…</a>)` parentheses too. Labelled
  non-citation links (data tables, "Source and gallery", application pages, "See the snack guide") are deliberate
  and stay. To find leftovers: `GET /api/admin/db/Pin?longFormSummary.like=%<a href%` on prod.
- Media: a pin made from article sources carries the images those pages offer (og:image plus body images of each
  cited page, deduped), not just one. Add them with `update_pin` `addMedia` `[{type: 1, originalUrl}]`, skip logos,
  avatars and unrelated sidebar thumbnails, use the full-size file rather than a `-232x232` crop, and when a source
  blocks fetching (VentureBeat 429) take images from the other cited sources. See `pin-media-azure`.
- Fixing one pin of a thread means checking the whole thread (follow `parentId` up and down) for the same defect.
- Keep scraping docs current after every run (living docs).
- Posting load: gate on the homepage response time and pause between posts; see the `posting-pins-to-prod` memory note.
- Do not delete token files after use; other sessions reuse them.
- Any new UI string goes into every `messages/*.ts` locale in the same change.

## Learnings from run 49 (2026-11-02)

- **Event-info reads:** the 20 `pending_event_info` calls return page text; save from it with no extra fetch. Rows with `source: hand` come back "kept the reading set by hand": fetch the pricing page, and when it matches, advance only `checkedAt` with `PUT /api/pins/:id/event-info` on local and prod (refresh tokens first, local expires faster). A prior-edition lineup or price is never recorded; "nothing stated" is a valid, common answer.
- **Model tools in the MCP process:** `save_model_tables` and `save_model_rubric` (also `save_factory_profile`) save locally and then throw `static generation store missing in revalidateTag`, so the production push never runs. Push by hand: find the prod pin by `sourceUrl` via `/api/admin/db/Pin`, `PUT /api/pins/:id/performance` (`{charts, tables}`), `/llm-performance` or `/factory`, then GET to verify. Local data is already saved; do not re-save.
- **Model rubric research:** open the maker page, then Artificial Analysis or press for figures; use the launch-time index value and name it (live pages show a rebased index). Quote a review only after string-matching it on a page `curl` can read (Cloudflare-gated pages cannot be matched). A launch table that names no comparison models gets a spec table and no graph. Two pins for one announcement: rubric one, skip the other.
- **Images:** never type an image URL from memory (a guessed Wikimedia URL 404'd and failed `create_pin` with a 500). Open the File: page and copy the upload URL, then credit author and licence as a reference.
- **Duplicate pins:** a 409 on `create_pin` returns the existing pin id: update it. Check next-month Brent pins with `find_pins` over a long window, and Kalshi has no monthly-close WTI series, so no WTI thread exists until the owner picks a contract.
- **Ads:** `add_pin_ad` needs 100+ reviews and 4.3 stars. When the pin's own product is not on Amazon US, a same-brand accessory with the same maker's name is the fallback; unreadable listings ("HTTP 500", no buy-box) are retried once, not forced.
- **@ThePinGang pins (new task):** run `scripts/jobs/pingang_handoff.py` (dry run, `--apply`) each news run in the maintenance lane, then `scripts/jobs/pingang_enrich_media.py --apply --prod` for held pins with no picture, then the handoff again. A picture shared by 3+ pins is a site-wide card and is dropped. Details in `daily-jobs.md#pinganghandoff`.
- **Seasonal revisits:** when the official page still shows the 2026 edition or only deposits, record "checked, no new evidence" in the run note and leave the mark; do not edit or resolve.
- **Run scale:** one session works lanes in order and writes each lane's note as it finishes; ask for a decision only at lane boundaries.

## Learnings from run 46 (2026-11-05)

- **Subagent lanes work.** One session cannot finish a news run, so spawn one agent per lane (1 maintenance, 2 event info, 3+4 markets and scores, 5 ads and products), then a follow-up wave for the leftovers. Tell each agent: do not call `finish_job`, do not write the run note, no pin translations, pace prod writes. The parent writes `news-YYYY-MM-DD-{am,pm}.md`, runs okfLint and closes with `jobs:run --finish <id> --report <file>`.
- **Queue sizes drift.** `revisit_queue` returned 40 marks when the default `limit` was assumed to be 30; pass a larger `limit` and count them before reporting.
- **Seasonal hand rows never leave the event-info queue by `record_event_info`.** It answers "kept the reading set by hand" for them. Compare the page, correct supported facts, and advance `checkedAt` with the admin `PUT /api/pins/:id/event-info` (`source: "hand"`) on local and prod; a 401 means refresh the tokens with `admin-login-refresh`. With 450+ pending, the 40-pin cap ends the lane, not an empty queue.
- **Amazon ads:** `add_pin_ad` returns HTTP 503 when calls run in parallel while a plain curl gets 200; retry one call at a time with gaps. After removing a holiday ad, read it back on prod.
- **Duplicate pins by source URL:** a `sourceUrl` repoint returns 409 when a canonical pin already uses it (17333 vs 18465, Hope Hull Solar). Do not delete either; keep the cited summary and the EIA reference, leave the mark, and ask the owner whether to merge.
- **Date check from the event-info lane:** a page's own "March 19-21" can expose a pin start off by a day (17781). Hand the finding to the maintenance lane and verify on the official page before editing.
- **Threading across authors:** a thread is no longer limited to one author (owner, 2026-11-26; `queryThreadOrder`, undeployed), so a pin may join another desk's chain. Check `get_pin` before reporting a pin unthreaded (20708 was already under 1980; two agents disagreed).
- **Unverifiable gaps are not fixable by volume:** competitor marks for far-future or collab items (Diablo V, Kingdom Hearts IV, FFVII Revelation, VANSZA, Trinity) and data-centre building marks found only on Cleanview stay open with "checked, no new evidence"; do not re-research them every run unless a new primary source appears.
- **Reviews:** a critic or review queue entry for a work that releases or airs today has no reviews yet; skip with that reason and retry in a few days. An earnings date is not reviewable.
- **Holiday ads are local reads:** `holiday_ads_check` re-reads and restocks the local `HolidayAd` rows only; prod's rows (`/api/admin/db/HolidayAd?holiday=<id>`) change only when the prod job runs or you edit them. After a removal, check prod by that URL, not by re-running the check (which re-adds a short tier's pick). Run 46: craft/wedding/DIY feather stock (ad 219) was re-added to Brazil's Carnival; `GENERIC_STOCK` in `holidayAd.ts` now rejects craft, DIY, wedding, masquerade and scrapbook titles.

## Media QA after the PinGang helper (run 47, 2026-11-06)

- Treat `pingang_enrich_media.py` candidates as drafts: inspect every image after the helper runs. Its filename filter can admit stock workers, video-call screenshots, community collages and logos that do not show the pin's site. Remove only the helper's unsuitable additions and leave the specific media gap open.
- Thumbnail processing can clear `authorName` / `authorUrl`; the helper's current implementation does not restore them despite its docstring. Restore source credits through the audited Medium API, round-trip the native pin to refresh its page/feed, and verify the native readback. Never claim a photographer when only the source page is known.
- Verify each remaining thumbnail URL. Local development may use the Azurite URL returned by `azureBlob.getBlobUrl`; production uses its public Azure blob. A local Azurite filename is not a production blob path. Verify title, dates and author remained unchanged during media cleanup.

## Learned in run 47 (2026-11-06)

- `pin_ads_check`, `add_pin_ad`, `holiday_ads_check` and `add_holiday_ad` update local ad tables only, even with production configured. Replay changed rows through the authenticated production admin DB API, matching `PinAd` by the pin's verified `sourceUrl` plus ASIN, `ProductAd` by ASIN and `HolidayAd` by holiday plus ASIN. Preserve production numeric IDs, pace writes, and read back each row. Verify holiday removals on production too. Never mark unreadable Amazon listings broken.
- When Amazon search returns 503 through Node or Python requests, a normal `curl` browser-navigation request can return 200. Its body may still be gzip-compressed; decompress before parsing. Use only listing URLs returned by that search, and retain the existing rating/review/brand gates on adds.
- **Verify production identity before deduplication or replay.** Signals and find_pins read local data, while get_pin/create_pin/update_pin can target production. Run 47 found local 20728 = Tesla hub but production 20728 = October CPI. Before creating, check production by source URL and subject/date as well; before sentiment replay, match the source and current text hash rather than assuming IDs agree. Missing production counterparts stay explicitly local-only. If a newly created accidental duplicate is found, preserve the existing canonical author/history, carry verified new evidence to it, and use a reversible native duplicate/archive action; never hard-delete historical pins or pull the DB merely to close the run.
- **prediction_accuracy can under-scan.** Its syncAllRecords query currently applies LIMIT 200 to all estimated pins before filtering market references. A zero-pin result can therefore coexist with dozens of predicted market pins. After verifying that condition, call the same service with a sufficiently large read limit (run 47 used 20,000: 68 market pins, four settlements); preserve the normal recording/settlement logic and never edit PredictionRecord outcomes manually. Production-only new pins can also fail local rubric/revisit FK checks: use native production panel endpoints and retain unresolved gaps in the report.

## Production sentiment coverage (run 48)

A drained local `pending_sentiment` queue does not establish production coverage. Before closeout, read production `GET /api/pins/sentiments` with the admin session; production-only creations may be absent locally. Read each returned pin's native company, title and description, check the source identity and current text hash, then score through `PUT /api/pins/sentiments` in batches of at most ten with the normal two-second pacing. Verify the pending endpoint again. Do not replay a local score by numeric ID without matching text/source, and never use a full pin PUT just to save sentiment.

## Earnings pins and the Earnings Trends panel (2026-11-07)

- **Tag every earnings pin `Earnings`** (a topic tag) when you create or repair one: results, earnings call, quarterly or half-year report, guidance update. The pin page shows the "Earnings Trends" side panel (EPS against the estimate, revenue against earnings) only for pins with that tag, and 19611 (SLB) went without it once. Add it on prod with `POST /api/admin/db/PinTag` `{pinId, name:"Earnings", kind:"topic", source:"user"}` or include it in the pin's `tags`.
- **A US-listed company needs its ticker as `relation: company`** (`PUT /api/pins/:id/stocks {add, relation:"company"}`); the panel reads Nasdaq for that symbol. Class shares use a dot (`BF.B`).
- **No US listing, or an ADR Nasdaq has no income statement for:** the panel falls back to annual revenue and earnings in `src/server/data/earningsAnnual.json`, built from Wikidata by `node scripts/earnings/wikidataAnnual.mjs` (needs 3+ years from the last three; keyed by `Company.name`). Re-run it after earnings pins for a new company, review the diff and commit. A company Wikidata cannot supply shows no panel; add a hand entry (`"source": "manual"`, a `url` to the company's own report, every figure from that report, never estimated) rather than inventing numbers. Do not scrape Yahoo Finance (it is bot-gated); Nasdaq and Wikidata are the sources.
- Deploying the data file and route is the owner's call (`deploy-production`).

## Pin locations: full street address, same point as the thread (owner instruction 2026-11-11)

Do this without being asked, on every pin you create or repair. Pins about a company's own news (releases, forecasts, market pins about it) get the company's **full street address** (street, city, state, postcode, country) and geocoded `latitude`/`longitude`, never a city-only label ("San Francisco, California, United States") and never the city-centre point (37.7749, -122.4194). Found on 15613/2694 (Anthropic): the child sat at the city centre while its parent sat elsewhere, so the thread map drew two places and the pin page showed no street.
- Thread members about the same place use the **same address and coordinates** as the parent. When you add a response, copy the parent's; when they differ, fix both (or the one that is only a city) to the verified HQ.
- Source the address from the company's own site or a reliable listing, and geocode it (Nominatim, generic User-Agent, no owner email). Sources disagree sometimes (Anthropic: 500 Howard St vs the old 548 Market St listing); take the current HQ and say which in the update reason.
- Edit through `update_pin`; when it refuses ("No run is open"), `PUT /api/pins/:id` on local, then on prod with a fresh `admin.token` (`admin-login-refresh`), sending the **whole** pin JSON with only `address`, `latitude`, `longitude` changed (the API's PATCH is not a merge: a partial body fails on the NOT NULL `title`). Read back address, coordinates, author, media, tags and parent. Match the prod pin by `sourceUrl` or title first, since ids can differ.
- Quick check each run: `GET /api/pins/:id` for the pins you touched and flag any whose `address` has no digit and whose coordinates equal a city centre.

## Detail content describes the subject, in bullets (owner, 2026-11-22)

Pin 20157 (Mario Kart World) had a `longFormSummary` that ended with "Part of the Mario Kart release-history thread. Ports and remakes retain their edition dates...". The owner wants the detail text to describe the top information about the subject (game, product, place), never the thread or its history; the thread already shows on the page.
- Write a one-sentence `<p>` intro (what it is, platform, release date, with the `<cite data-ref>` for the source), then a `<ul><li><strong>Feature:</strong> ...</li></ul>` list of the top features: modes, scale, key specs, bundle or price. `longFormSummary` is HTML (`safeCitedHtml`), and `<ul><li>` is already used on thousands of pins. Take every fact from the cited official page, never from memory.
- Do not add "Part of the ... thread", "release-history", "ports and remakes retain edition dates" or similar thread boilerplate to a summary. When you find it on a pin you touch, drop it.
- Save with `update_pin`; when it refuses ("No run is open"), refresh the token (`admin-login-refresh`) and `PUT /api/pins/:id` with the whole pin JSON and only `longFormSummary` changed.
- **Trap:** that PUT re-posts the pin's derived award/nomination tags as stored `source: "user"` rows (the view derives them from `PinAward`, so duplicates appear). Right after the PUT, run `DELETE /api/admin/db/PinTag?pinId=<id>&kind.in=award,nomination&source=user` (curl with `-g`; `award` is not a stored source, the check allows only `user`/`auto`), then read back `tags`, `media` and `parentId` and compare to the pre-edit JSON.
- Translations stay with the translation agent; the 15 locales keep the old text until it re-syncs.

## Sales figures panel: backfill and refresh (owner, 2026-11-22)

`PinSales` (0267) feeds the "Sales figures" panel (newest figure big, older ones as bars, each with its source link). The 06:00/18:00 `productSales` task keeps it current ([daily-jobs.md#productsales](../../../docs/okf/scraping/daily-jobs.md)); `PUT /api/pins/:id/sales` **replaces** all rows, so always read the current rows and send them back with the new ones. Write local and production (match the production pin by `sourceUrl`; ids differ).
- **Any product-pin session** (owner, 2026-11-28: "for products try to add sales figures"): when researching or editing a product pin, also search for published sales figures and save them under the rules below; when none are published, say so.
- **Bars need 2+ rows**, cap about 8 per pin. Give each pin a launch-window row (first days/weeks/quarter) and a latest cumulative row, then milestones between.
- **Wording:** `period` is at most 80 characters of plain words ("Life to date, by Mar 2025", "First four days (Jun 5-8, 2025), sold to consumers"); never "sell-in" or "sell-through". `quote` is the verbatim sentence or table row from the page, with no bracketed commentary. Check every quote against the page (fetch and compare; whitespace and curly quotes differ) and fix paraphrases to the page's own text.
- **Nintendo games:** the quarterly results PDFs (`nintendo.co.jp/ir/pdf/YYYY/YYMMDD[_N]e.pdf`, releases early Feb/May/Aug/Nov) carry a "Million-Seller Nintendo First-Party Titles" table in units of ten thousands (period total, Japan, overseas, life-to-date). `scripts/sales/nintendo_ir_tables.py WORKDIR "Title" ...` finds the PDFs by probing file names, parses the rows (two-column layout: accept a row only when Japan + overseas = period total) and writes `rows.json`. Dates: Feb release = Dec 31 of the previous year, May = Mar 31, Aug = Jun 30, Nov = Sep 30. Pokémon and Switch 2 Edition titles are listed by edition or as pairs: do not mix editions in one series; label Switch-only rows "Switch version".
- **Nintendo hardware:** the hardware table is fiscal-year-to-date. Switch 2 began at zero in Apr 2025, so its year-to-date totals through Mar 2026 are life-to-date; for a later fiscal year add the prior year-end total only when Nintendo states the sum (the IR "Total Unit Sales" page does, e.g. 26.35M at Sep 30, 2026). Never publish your own sum.
- **Backfill sources (2026-11-28):** the Nintendo script matches case-sensitively (`SUPER MARIO ODYSSEY`, paired "Pokémon Sword/ Pokémon Shield" with and without the space), and results since Aug 2026 list only titles over 1M in the period, so take current totals from `nintendo.co.jp/ir/en/finance/software/{switch,3ds,wiiu}.html`. Old Nintendo consoles: `ir/finance/historical_data/xls/consolidated_sales_e2603.xlsx`; current ones `ir/en/finance/hard_soft/`. PlayStation 1-4 and PSP: `sonyinteractive.com/en/our-company/business-data-sales/`.
- **Checks after agent research (2026-11-28):** a refresh, facelift or "updated" pin takes no figure dated before its own launch; a Square Enix slide headed "Expected Units Sold" is a forecast; the "Treasure Hunters" posts on tombraider25.square-enix-games.com are guest columns, not publisher figures; a "between 500,000 and one million" band is not a figure.
- **One region per panel:** the headline shows only the newest row's `scope` and life-to-date bars split by year, so never mix regions on one pin (keep Worldwide, else the pin's market).
- **Square Enix 2005-2008 per-title units:** "Unit Sales" tables (page 6 of `hd.square-enix.com/eng/ir/pdf/` or `.../library/pdf/explanatory_*.pdf` half-year slides) are images; render with `pdftoppm -r 80 -f 6 -l 6 -png`, read them, and quote the table row.
- **PS5:** sony.com IR is 403 to automated fetches. Gematsu's "PS5 shipments top X million" posts quote Sony's quarterly results verbatim; fiscal-year-end rows (Mar 31) make a clean 6-8 bar series. When outlets disagree (13.3M vs 13.4M for Sep 2021), leave that quarter out.
- **Not a sale:** player counts (Starfield, Marvel Rivals), concurrent peaks, analyst estimates (Alinea, Circana, Famitsu), an all-platform total on one platform's pin (GTA V on PS5), a combined-title total on one title's pin (Dragon Quest I & II + III), a different launch of the same name (Valheim 2021 Early Access labelled as such is fine). Microsoft publishes no Xbox unit counts; Apple publishes iPhone totals per quarter (label "All iPhones").
- **Traps:** run helper scripts from their own folder (a relative glob silently found no files); check dates after a bulk write (a year bug once wrote 4026 to production, found by printing the panel); re-read a pin's panel on production after every push.

## Facility closures say what the site makes (owner, 2026-11-18)

Closure, wind-down and layoff pins about a factory, mill, mine or warehouse state what the site produces in a **second `<p>` paragraph of the description** (HTML, under the lead paragraph; cite it as a reference; never guessed). Pin 19614 is the model. Same rule is in `src/server/extract/systemPrompt.ts`. Fix older pins the same way: `PUT /api/pins/:id` with the whole pin JSON plus a new first bullet and the source in `references`.

## Market-moving events get a market-impact weight (owner, 2026-11-12)

When a run creates or rewrites a pin about an event that can move a market, score it with `save_market_impact` in the same run; do not wait for `market_impact_candidates` to list it. Owner example: pin 20915 (Jensen Huang resigns as Nvidia CEO, 12 Nov 2026) should be market-moving; saved at weight 8 (NVDA, SOXX, SMH, QQQ, AMD, AVGO, TSM). The reason comes from a page you opened (the 8-K, the company newsroom), not a guess.
- An unplanned CEO, chair or founder exit, a guidance cut, a major regulatory or court ruling, an OPEC or central-bank move, or a mega-cap's results week: weight 7-8; market-wide shock 9-10.
- Fix the pins around it too: the same company's upcoming earnings pin (here 2957, Nvidia Q3 results on 17 Nov) gets a summary line on the news, and a breaking-news rewrite of an existing market pin is re-scored.
- The tool saves local and prod (matched by sourceUrl), so no replay is needed.

## Learned in run 46 (2026-11-12)

- Local and prod ids differ for pins created since the last pull (local 20950 = IPS Nationwide layoffs, prod 20950 = NVIDIA Hopper). `get_pin` and `update_pin` act on prod, `find_pins`, `pins_this_week` and `revisit_queue` read local: match by `sourceUrl` before any edit, and treat a 409 on `create_pin` as the real prod duplicate check.
- `/api/admin/industry-forecasts` is PUT-only (GET returns 405); read forecast rows from the local database.
- `record_event_info` answers "kept the reading set by hand" for hand rows: compare the page, then advance only `checkedAt` with `PUT /api/pins/:id/event-info` (`source: "hand"`) on local and prod.

## Market-moving pins are always scored (owner, 2026-11-23)

Pin 21096 (Nvidia's board reinstates Jensen Huang, NVDA +30% at the open, S&P +4%) had no market-impact score until the
owner pointed at the card. Every news run, in the scores lane:

- Run `market_impact_candidates` and score every pin about a listed company or a market-wide event: CEO/board changes,
  earnings, guidance, mergers, regulatory or court rulings, central-bank and macro releases, tariffs, sanctions, big
  layoffs or contracts, commodity shocks, and **Polymarket/Kalshi pins whose resolution moves a ticker** (give those the
  ticker). Weight from the opened page's own market reaction (a mega-cap moving 5%+ or an index moving 2%+ is 8-10).
- Also scan the run's own new/updated pins (`pins_changed_since_last_run`) for these, because the candidate list is
  ordered by market cap and can bury them. A pin whose event happened today and moved a stock is scored the same run.
- Skip only pins with no market angle (restaurants, trailers, episodes); never skip a listed-company event as "immaterial"
  without a stated reason in the run note.
- After `save_market_impact`, read the feed back (`GET /api/pins?search=<title>` shows `marketImpact`) and, if the card
  is stale, re-send `PUT /api/pins/:id/market-impact` with the same body (admin token), which invalidates the pin's cache.

## Possible duplicates: one small batch each run (owner, 2026-11-25)

The 06:00 and 18:00 job (`duplicates` task) works the "Possible duplicates" suggestions down
([daily-jobs.md#duplicates](../../../docs/okf/scraping/daily-jobs.md)): `duplicate_pairs` once (20 pairs, at most 30),
then `decide_duplicate` on each, from production when the run writes there.
- `same` only for the very same event on the same occasion. A different edition, variant, flight, season, branch, tour
  date, milestone, or announcement against release is `different`. Not settled by the pins or their sources: `unsure`
  (left for a person). Give the deciding fact as the reason.
- Never judge from the title score or a shared store/index link alone. Never delete a pin or overturn a person's
  decision. After a `same`, read both pins back (the older one gains links and its date may move).
- Without the tools (no open job run): `GET /api/admin/db/PinDuplicate?status=suggested&verdict.null=true&order=-reason,-score&limit=20`,
  PATCH the row's `verdict`/`verdictReasoning`/`utcVerifiedDateTime`, then `PUT /api/pins/:id/duplicates/:otherId`
  `{status: 'confirmed' | 'rejected'}` with the admin token.

## Unconfirmed reports on every pin you research (owner, 2026-11-25)

The scrape's reference search records them (up to two per pin); the 06:00 and 18:00 run looks for them too, on each pin it
updates and each pin it creates: a "reportedly", leak or unnamed-source story about the pin's event that nobody involved has
confirmed. Add it with `update_pin` `addReferences`: `confidence` 30-49, `publishedDate`, no `startDate`/`endDate`, `reasoning`
beginning `Unconfirmed report:` and then one or two plain sentences for readers (who reported what, when, on what basis, not
confirmed). The pin page shows it in a panel under the market odds; the article rewrite skips it. Never put its claim in the
title, description, summary or date reasoning, and never let it move the date. Rules and wording:
`.agents/skills/prediction-market-pins/SKILL.md` ("Unconfirmed reports panel").

## Decisions on run 61's open questions (owner delegated: "you decide and do recommended", 2026-11-29)

- **Unsupported pins (18666 Mason storage):** never delete a pin. Keep it retitled "Project Unconfirmed" with no company; revisit mark stays until a source appears or a person removes it.
- **Merges stay with a person:** 3584/21048, 18322/18736, 634/423, 17151/16487 remain `unsure`/unmerged. The Thanksgiving roundups 21086 (canonical) and 21235 cover the same offers: the next run may decide that pair `same` through `decide_duplicate`, keeping 21086, only after reading both back.
- **Passed date, market still open (e.g. 20946):** the "never leave a passed day" rule wins. Move the estimated date to the market's latest sourced window end after today, keep the missed date on the countdown bar, and note it in `dateConfidenceReasoning`.
- **Recurring rental-price ladders:** B200, H200 and B300 monthly Polymarket series get threads like H100 (one pin per month, chained by `parentId`), starting with the nearest month, a few per run.
- **Quakes:** pin every USGS M5.5+ event, significant feed or not (earlier runs did: 21386, 21073-21075). Unpinned from run 61: us6000udd1 (5.9 Balleny), us6000udq5 (5.7 Revillagigedo), us6000udm8 (5.5 Indonesia), us6000ue4w (5.5 New Zealand).
- **Bank of England estimate (21561):** keep Chronopin's own estimate where it differs from the market, with the reason (economist poll) stated on the pin.
- **Carry-over list for the next slot:** see the end of `docs/okf/scraping/news-2026-11-29-am.md`.

## Decisions on run 63's open questions (owner: "do recommended", 2026-11-30)

- **Passed-date market (#20946):** keep the passed-date rule (move to the latest window end, here 31 Dec once 30 Nov passes); state the market's own start reading in `dateConfidenceReasoning`.
- **Merges stay with a person:** 18358/18762 and 15937/18416 are decided `unsure` unless both pins and sources prove the same project; never merge or delete.
- **Small cuts at well-known firms** (SpaceX AI ~60, Uber Freight ~80): pin only with a company memo, filing or statement.
- **Unfinished lanes after a usage limit:** reopen a run with `jobs:run --job news --prepare` once the limit resets and work the carry-over list at the end of the previous note (`news-2026-11-30-am.md`).
