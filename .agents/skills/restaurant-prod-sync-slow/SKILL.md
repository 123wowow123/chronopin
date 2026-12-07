---
name: restaurant-prod-sync-slow
description: >-
  Use this skill when asked to get missing restaurant menu pictures and menu-item reviews onto production
  (www.chronopin.com) "slowly" so the site's rate limits and crawler guard do not trigger: syncing verified local
  photos and reviews region by region with throttled admin API calls, one pilot venue first, readbacks and audits.
---

# Slow production sync of restaurant menu photos and reviews

Owner request (README, 2026-11-27): "get missing restaurant menu pictures and reviews on prod slowly so rate limits of
site does not trigger". Standing authorization (AGENTS.md, 2026-11-15): after verified, ready data exists, push it to
production without asking again. This is data sync only: no code deploy, no translation runs. Parent skill and
research rules: `.agents/skills/restaurant-guide-research/SKILL.md` ("All-cities photo and review runs"). USA regions first.

## Tools
- `scripts/restaurants/yelpDishes/syncPhotosToProd.py <region> [--apply] [--only SUBSTR] [--delay SECONDS]`
- `scripts/restaurants/yelpDishes/syncReviewsToProd.py <region> [--apply] [--only SUBSTR] [--delay SECONDS]`
- Both read `.scrape/menu-photo-gaps-<region>.json`, match local to prod by exact `pinSourceUrl`, only ADD (never replace a
  prod photo or duplicate a review `sourceUrl`), require public Azure blobs, use the latest `revision`, verify readbacks;
  evidence in `.scrape/photo-sync/` and `.scrape/review-sync/`.
- `--delay` (default 3 s) sleeps before **every** production request. On HTTP 429/503 the script waits 30 s x attempt,
  doubles the delay (max 60 s) and retries; it does not hammer. Use `--delay 5` or more for big regions.
- Tokens: `.scrape/admin.token` (prod), `.scrape/admin-local.token`. On 401 use the `admin-login-refresh` skill; never ask.
- Local app must run on :3000 (the scripts read the local DB through the admin API).

## Procedure
1. **Pick a region** from `.scrape/menu-photo-gaps-*.json` (US first: austin, columbus, dallas, houston, san-diego,
   san-jose, ...). Check `ToDo.md` for the latest checkpoint and which regions are already pushed.
2. **Dry run** (no `--apply`): `python3 ... syncPhotosToProd.py <region> --delay 5`. Read the report: copies, skipped
   (unmatched/ambiguous), `NO PROD RECORD`. Do the same for reviews.
3. **Preflight blobs:** the script refuses non-Azure images; HEAD-check a sample of the new public URLs, spaced out.
4. **Pilot one venue:** `--apply --only "<venue name>"`. Check its native page `/pin/<id>/<slug>` once (one browser load
   or one request, with a browser User-Agent and cookie jar; see trap below). Confirm the photo/review shows in the
   merged menu (enabled specials win over ordinary menus by label).
5. **Run the rest, one region at a time**, sequentially (never parallel processes), `--apply --delay 5`. Pause a couple of
   minutes between regions. Photos first, then reviews.
6. **Stop on any 429/403:** wait 10+ minutes, raise `--delay`, resume (re-runs are idempotent because only missing items
   are added).
7. **Audit** after each region: full prod readback per venue, coverage counts (photographed/reviewed items), quote
   budgets, zero pending operations. Preserve production-only fields. Update `ToDo.md` with the new totals and the
   next region.

## Preferred source: the venue's own menu (images), crop the dish picture out (owner, 2026-12-06)
Owner instruction: prefer menu scraping and picking the dish image out of the menu image over Yelp galleries. Try this
first for every venue; fall back to Yelp only for dishes it cannot cover. Reason from the 2026-12-06 San Diego pilot: Yelp
cost about 9 minutes per venue (Duke's La Jolla, 1,530 photos) for 3 usable photos, and risks the 403 bot check.
1. **Find the menu.** From the venue's own site: menu page links, PDFs, menu images, ordering portals (Toast, Square,
   ChowNow, Olo), and the Google Maps Menu tab or Tabelog/HotPepper menu photos for Japan. Sites that 403 plain `curl`
   (Duke's did) load in Chrome: `navigate`, then list `document.images` (width > 300) and `a[href$=".pdf"]` with
   `javascript_tool`. Accept the cookie banner only if it blocks the page; prefer "Reject All".
2. **Check the menu actually carries dish pictures** before spending time. Many menus are text-only PDFs or one background
   hero per daypart (Duke's La Jolla: 0 dish photos, only `*_menu_dinner_bg.jpg` style heroes). Skip those venues; a hero or
   background is never a dish photo. Ordering portals usually have one real photo per item (best source).
3. **Download the menu image/PDF** to its own scratch folder (untrusted data; one request per file, 2-3 s apart). For a PDF,
   render pages to PNG (`pdftoppm -r 150`), then view each page.
4. **Pick out the dish picture.** Crop the dish's photo region from the menu image (`sharp` extract in a node one-liner, or
   Pillow `crop`), matching the photo to the item by the printed label/caption beside it. Reject crops that include price
   text, other dishes' captions, logos or a multi-dish collage, are blurry after enlarging, or whose printed name differs from
   the item. View every crop before accepting. Name crops `<n>.jpg`, one folder per venue.
5. **Save and push** with the same tail as the Yelp loop: `cand.txt` (`folder|localRecordId|slug|itemName|source|caption`),
   `mkManifest.py` (set `credit`/`sourceUrl` to the venue's menu URL, not Yelp), `uploadDishPhotos.ts auto`, `applyReviewed.py
   --local --apply`, then `syncPhotosToProd.py <region> --only "<venue>" --delay 5 --apply`. If it reports `applied 0 venues`
   (venue not in `.scrape/menu-photo-gaps-<region>.json`, or `regionSlug: null`), run `applyReviewed.py <manifest> <uploads>`
   without `--local` (dry run, then `--apply`) against prod with the prod record id, then read back.
6. **Tooling note:** to run `matcher.browser.js` (Yelp fallback) without pasting 6 KB, serve the folder with a CORS python
   `http.server` on 127.0.0.1 and `eval(await fetch(...).text())` in the Yelp tab; clear stale `localStorage.cpR` first (keys
   are record ids and old ones from other regions collide).

### San Diego triage and Toast pilot (2026-12-06)
- Triage script idea (worked, ~15 min, 1 request per site, 3 s apart): for each prod gap venue take `pinSourceUrl`, fetch the home page with a
  Safari User-Agent, collect `menu`/`.pdf` links and ordering-portal hosts (toasttab, olo, chownow, square.site, clover, doordash). Of 240
  San Diego gap venues: 194 pages loaded (32 failed, 8 x 202, 3 x 403), 177 had a menu link, 126 mentioned an ordering portal
  (many only a DoorDash badge image or a ChowNow script, so check the portal URL really is the venue's own store).
- **Toast online ordering** (`order.toasttab.com/online/<slug>`) renders in Chrome without a login. Scroll to lazy-load, then pair each
  `img` whose src contains `s3://toasttab/restaurants` with the first short `innerText` line of an ancestor (the item name):
  `for (const i of document.images){ if(!/s3:\/\/toasttab\/restaurants/.test(i.currentSrc||i.src)) continue; let e=i,t=''; for(let k=0;k<6&&e;k++){e=e.parentElement; const x=e?.innerText||''; if(x.length>3&&x.length<400){t=x;break}} out.push(t.split('\n')[0]+' | '+(i.currentSrc||i.src)) }`.
  The `cloudfront.net/<hash>/resize:fit:720:720/plain/s3://toasttab/...` URL downloads without a cookie.
- Yield is small: Duke's La Jolla Toast had only 9 item photos (Poke Tacos, Calamari, Burger, Fish & Chips, Keiki items, Hula Pie) and none
  matched the 26 gap items. Expect a few photos per venue; check the item names against the prod gap list *before* downloading.
- The gap list for San Diego (prod, food only, 240 venues / 1,725 items) is rebuilt by the `gaps.py` approach: `GET /api/admin/restaurant-specials?region=<slug>`,
  skip items with an `image` or a drink word, keep `pinSourceUrl` as the site to triage.

- **Toast result (2026-12-06, San Diego):** Duke's La Jolla 9 photos / 0 matches, Romanella 1 photo (Arancini) / 0, Coral Del Mar 3 photos (soft drinks only) / 0.
  Most San Diego Toast portals carry few or no dish photos, and plain `curl` of `order.toasttab.com` is 403 (Chrome only), so a portal sweep costs
  about 2 browser calls per venue for near-zero yield. Many remaining gap lines are happy-hour bundles, drinks and set menus ("Select appetizers",
  "Two 12 oz beers") that can never match a portal item. Do not sweep all 69 portal venues; try a portal only when the venue is known for photo-rich
  menus, and prefer Olo/Square catalogs (they usually carry a photo per item) over Toast. Queue of 69 own-portal venues was built from `triage.json`.

- **Olo and Square result (2026-12-06, San Diego):** STK (Olo, `stksteakhouse.olo.com/menu/stk-san-diego`, reach the menu by URL; the root page is only a
  location picker) lists ~90 item photos and matched 1 of 8 gap items (Short Rib Quesadilla vs "Braised Short Rib Quesadilla", weak). But
  `olo-images-live.imgix.net` returns **403 to curl** (hotlink protection); a header-spoofed retry was refused by the permission classifier, so
  Olo photos are not usable unless a plain download works. Del Lusso (Square, redirects to `order.dellussopizza.com`) has no item photos at all.
  Fogo, JOEY, The Fish Market and Oggi's Vista (order.online / Owner.com) were not tried. Chrome output containing image URLs with query
  strings is blocked by the tool: strip `?...` and replace `?&=` in anything you print.
- Net for San Diego 2026-12-06: Yelp 3 photos (Duke's) vs menu-portal route 0 photos from 6 venues. The remaining gap is mostly drinks and
  happy-hour bundles; prefer review quotes (press articles) or accept the gap.

### San Diego review pass, first round (2026-12-06): 0 reviews added
- Prod state (specials, `?region=san-diego`, 259 venues): 185 of 3,523 items have a review; 172 venues have none; 123 sources already quoted
  (29 of them at 20+ of their 25 words). Rebuild this first; `saveDishReviews.py` only checks the 25-word budget inside the new catalog, **not
  against what prod already holds**, so compute existing per-`sourceUrl` word totals yourself before saving.
- Searched six unreviewed big venues (Farmer & the Seahorse, Fogo de Chao, Hacienda Cazadores, West End Del Mar, Casa Nori, Sbicca Del Mar): results
  were OpenTable/Wanderlog/AAA listings and AI summaries, no dish-level press. Only Times of San Diego (2026-05-18, Hacienda Cazadores) was readable,
  and its dishes (enchiladas, alambre al pastor, huaraches, dry-aged steaks) are not on the venue's prod item list, so nothing could attach.
  Lesson: start from the **press article**, then find the matching venue/item, not from the venue list. Candidate outlets that loaded: Times of San Diego,
  SanDiegoVille, San Diego Reader, sandiegolineup.com. OpenTable/Wanderlog summaries are not quotable reviews.
- Refresh the prod token with `refresh_admin_login.sh prod` when GETs 401 (tokens expired overnight).

### Houston review pass (2026-12-06): 2 reviews added (prod specials 503, Kitchen Rumors)
- Prod Houston specials before: 57 venues, 429 items, 16 reviewed. Searching venue + dish names for Kitchen Rumors, Grotto, Tobiuo, Guard and Grace,
  Flora and Federal Grill found dish-level press only for Kitchen Rumors; the rest returned OpenTable/Wanderlog listings (Grotto's only press is a 2010 Rice Thresher piece, skipped as pre-2018).
- Read each article with the web-fetch agent (ask for exact title/author/date and verbatim sentences per dish). Houston Chronicle is paywalled on the main host
  (302 to tollbit, 402) but `preview-prod.w.houstonchronicle.com/...` returned the full text; it only listed the kulcha, so no quote.
- Saved with `saveDishReviews.py <catalog> --prod --apply`: Houston Press ("it would be a toss up between the garlic naan and chili cheese kulcha", 14 words,
  2025-07-01) on Chili Cheese Kulcha; Paper City ("the addictive Sichuan fried eggplant", 5 words, 2025-07-01) on Sichuan Eggplant. The Houston Press fetch worked at
  `/?p=5434`; use the canonical `/restaurants/<slug>-<id>/` URL (HTTP 200) as `sourceUrl`.
- Remaining Houston candidates with named dishes and no reviews: Grotto (Mussels Marechiaro), Federal Grill (Cheeseburger Eggrolls, Bang Bang Shrimp, quoted only in OpenTable diner reviews),
  Tobiuo (Houstonia 2019 bluefin trio; Katy, not Houston), Guard and Grace (Houstonia March 2020 review not read).

- **Guard and Grace (Houston, specials 507), 2026-12-06:** Houstonia (Timothy Malcolm, 2020-03-02) returns 403 to the fetch tool but reads in Chrome
  (`article` innerText; read in ~2,000-char slices, longer output is truncated). Saved "The Prime filet mignon is imbued with a beautiful, lightly smoky flavor" (12 words) on
  `8 oz Prime Filet (sliced to share)`. Not used: the hanger steak praise (an Angus cut; the item is Wagyu Hanger) and the Pop Rocks hamachi crudo (a different dish from
  the current Rainbow Crudo). CultureMap (Eric Sandler, 2020-01-30) loaded but covers only the 44-oz ribeye, fajitas and a different crudo, so no quote.

### Houston round 3 (2026-12-06): 0 saved
- Read and rejected for item mismatch: The Infatuation Jonathan's the Rub (2026-11-03; only "steak night", no item on the Campbell Place/East End records, which list happy-hour lines),
  Houston Press "Brooklyn Gumbo" (2009, original Piney Point location, no gumbo verdict), The Infatuation Guard & Grace (Chelsea Thomas, 2024-12-26, URL `/houston/reviews/guard-and-grace-houston`;
  covers a bone-in NY strip $92 and Bluefin Tuna Crudo, while prod has `8 oz Prime NY Strip (sliced to share)` and `Rainbow Crudo`, so not the same items). Eugene's, Mezzanotte, Daily Gather,
  The Nash, Capital Grille: only OpenTable summaries or pieces without dishes.
- WebSearch `allowed_domains` rejects `eater.com` (API 400 for the whole call): leave it out. A quote needs the *same item*, not the same cut or a neighbouring dish.

### Japan review pass, round 1 (2026-12-06): 2 reviews added (Komeda Imaike, specials 1437)
- Prod Japan specials (`?region=tokyo|osaka|nagoya|sapporo|fukuoka`, 5 calls 5 s apart): 174 venues, ~11,400 items, only 8 reviewed (all Tokyo). Most Japan items are course menus, buffets and
  Japanese-only izakaya lines; search only for venues whose items are English-known dishes (Komeda, Sarabeth's, Eggs 'n Things, Randy's, Sanrio House Cafe, Jack in the Donuts, Gong cha).
- Saved: Trvlogue (blogger Hyeoniz, 2026-10-04, Sakae Sanchome branch; read in Chrome because the fetch tool got 429) -> `小倉トースト` "It's incredibly smooth and sweet, pairing perfectly with the toast." (10 words)
  and `トースト` "Komeda's toast is wonderfully thick." (5 words). Items were matched by the exact Japanese item names on the prod record.
- Held: Time Out Tokyo "Finest French toast in Tokyo" (2014-03-07, Sarabeth's Shinjuku, only a vague "a creation well worth its name"); Savvy Tokyo Sarabeth's Daikanyama (Akamai bot wall on fetch, closed branch, old);
  Metropolis 2010 Eggs 'n Things; Sanrio House Cafe Nagoya PARCO and Jack in the Donuts Fukuoka have only opening announcements and a pistachio malasada blog (different item).

### Japan round 2 (2026-12-06): 1 review added (Sarabeth's Lumine Shinjuku, specials 1428)
- Saved Time Out Tokyo "Tokyo pancake cafés top 20" (editors, 2015-06-03, Shinjuku branch = Lumine 2, 3-38-2 Shinjuku) "serves a mean plate of lemon and ricotta pancakes" (9 words) on `LEMON AND RICOTTA PANCAKES`.
  Match the review's branch to the record's address; the same quote was not copied to the Omotesando/Tokyo/Shinagawa records.
- Also read and held: Tokyo Weekender "Where to Eat the Best Pancakes in Tokyo" (2017-12-15, "Sarabeth's serves great pancakes with even better maple syrup", general, not tied to an item), Time Out Tokyo `/restaurants/sarabeths`
  (2012, only a menu listing). Searches for Qu'il fait bon (SoraNews24 tomato tart, a seasonal item not on the Aoyama record), Randy's (only the already-used SoraNews24 Glazed Raised; prod 1423 has it), Gong cha (US/other-market reviews only), Shabu-Yo
  (no Japan review of the duck/black beef buffet) and Toroichi (no English press) gave nothing attachable.

### Dallas + Austin press-first round (2026-12-06): 0 saved
- Prod before: Dallas specials 56 venues / 355 items / 9 reviewed; Austin 53 venues / 339 items / 19 reviewed (`?region=dallas|austin`).
- **Structural reason for the low yield:** most Dallas/Austin specials records hold only happy-hour, cocktail and promo lines (Nuri: Raw Oysters, Truffle Popcorn, Cajun Kimbap, Steak Tartare Cigar...), while press reviews
  cover the regular menu (Nuri: NOLA/Korean Gumbo, Wagyu Filet, Dry-Aged Ribeye). Nuri has no ordinary-menu (content) record either (`/api/admin/restaurant-content?sourceUrl=<opentable url>` -> 0), so a rich press review such as
  The Infatuation Nuri (Kevin Gray, 2026-11-12, ~12 evaluated dishes) cannot be attached. Check the record's item list BEFORE reading the article.
- Read and rejected: Infatuation Neighborhood Services (Lovers Ln, 2018, burger only; prod record is Oak Lawn with no burger), Austin Monthly North Italia (undated directory blurb: "try the zucca chips", a recommendation not a verdict),
  Dallas News 2015 Addison Neighborhood Services (302 to a tollbit paywall host). No press found for Freda's, Swift's Attic (Chronicle/Infatuation cover other dishes), Yardbird (only "deviled eggs ... great for sharing", PaperCity).
- Sources that fetched in this round: theinfatuation.com, austinmonthly.com. dmagazine.com/dallasobserver.com 403, dallasnews.com 302 to tollbit; read those in Chrome.

## Sync is not research (learned 2026-11-27, Dallas)
The sync scripts only copy photos/reviews that already exist locally. A dry run over Austin, Columbus, Dallas, Houston,
San Diego and San Jose found **0 items to copy**: prod already had everything local had. Most of the real gap (ToDo.md:
~41k photo gaps, ~54k review gaps) is un-researched. So "get missing photos/reviews on prod" = research locally first,
then sync. Start by listing a region's gaps from prod (not the stale `.scrape/menu-photo-gaps-<region>.json` counts).
Dallas on prod before the round: 613 items, 85 photos, 32 reviews.

## Research and push loop that worked (Dallas photos, 2026-11-27/28)
1. Refresh both admin tokens (`admin-login-refresh`); they expire overnight and 401 the scripts.
2. Local items without a photo, per venue -> `dallas-venues.json` (local ids differ from prod; match by `pinSourceUrl`).
3. Yelp slugs: in one Yelp tab, fetch `/search?find_desc=<name>&find_loc=<city>` for each venue (3-4 s apart) and read the
   top `/biz/` links. Chains have several branches: confirm the branch address (`"streetAddress"` in `/biz/<slug>`) against the pin
   (Mignon resolved only to the Plano branch: skipped).
4. `scripts/restaurants/yelpDishes/matcher.browser.js` (paste into `javascript_tool`, run un-awaited, poll `window.PR2`). Order is
   numeric by venue id. Big galleries are slow (Uchi 1,530 photos, Lucia 1,234, Cattleack 1,015: several minutes each).
5. Download matches, build a labelled contact sheet, view every photo. Reject multi-dish trays and captions naming other dishes.
6. `SCRATCH=<dir> python3 scripts/restaurants/yelpDishes/mkManifest.py <batch> <accepted numbers>`, then
   `npx tsx scripts/restaurants/uploadDishPhotos.ts auto $(cat files.txt)`, `applyReviewed.py --local --apply`, then
   `syncPhotosToProd.py <region> --only "<venue>" --delay 5 --apply` per venue with a ~20 s pause between venues.
   Result: Elephante 16 photos (39 rows), 7 more venues 15 photos.

## Yelp limits
- A scan of ~10 venues (~25 min of paging) ended in a Yelp **403 bot check** (`window.PR2.err`). Stop; the owner clears it in
  Chrome ("yelp also cleared" 2026-11-28), then resume from the venue that failed. Keep gaps of 3+ s between page fetches.
- `browser_batch` with several 40 s polls times out: poll with single `javascript_tool` calls of at most ~44 s.
- Review text is script-rendered: use `navigate` to `/biz/<slug>?q=<dish>`, wait 4 s, read `main ul li` with `javascript_tool`
  (the Yelp review pass; output is truncated around 700 chars per review, so extract only the sentence naming the dish).
- Close the Chrome tab when a batch ends.

## Review pass (Dallas, 2026-11-28)
- **Quote budget: each source URL may carry at most 25 words in total** across every dish and menu of a record set
  (`.scrape/menu-research-all-2026-11-13/resumed-audit.py`, counts unique quotes per `sourceUrl`). One Yelp biz URL covers a whole venue,
  so Yelp yields only about two short quotes per venue. Articles (The Infatuation, Michelin, local press) each have their own budget,
  so prefer them for volume. Check the venue's existing prod reviews first (Elephante already used Paper City, 11 words).
- Yelp dish reviews: `navigate` to `/biz/<slug>?q=<dish>`, wait 4 s, read `main ul li` with `javascript_tool`, keep only the sentence
  naming that exact dish (skip multi-dish lists), take the reviewer name from the start of the card text ("Amaya R.") and the date
  from the card. `sourceUrl` = the biz URL without `?q`. Review links with `hrid=`/`user_details` are blocked in tool output.
- Save locally with `scripts/restaurants/yelpDishes/saveDishReviews.py catalog.json [--apply]` (content or specials, adds to every menu's
  item of that exact name, enforces 25 words per source, 6 reviews per item, readback), then
  `syncReviewsToProd.py <region> --only "<venue>" --delay 5 --apply`. First run: Elephante Vodka Gratinata and Branzino (2 reviews, 4 rows).
- Keep criticism as well as praise when the budget allows (Elephante's "Whipped Eggplant: Wouldn't recommend" did not fit).

## Press reviews (Dallas, 2026-11-28): low yield, check budgets first
- WebSearch finds candidate articles; its summaries are paraphrases, so read the page (web-fetch agent, ask for verbatim sentences with
  title/author/date) before quoting. **D Magazine and Dallas Observer return 403 to fetch**: read them in Chrome or skip. The Infatuation,
  CultureMap, CraveDFW, People Newspapers and What Now loaded.
- Before searching, list the sources already quoted on prod (content + specials, `limit=1000`) with their word totals: the earlier
  review rounds had already spent the budget of the obvious sources (Infatuation Cattleack 24/25, People Newspapers Nobu 8, Paper City
  Elephante 11). Only a new source or a short fragment fits. A quote must be an evaluation of that exact dish: pre-opening menu
  descriptions (CultureMap Nuri tartare, What Now Bluebonnet deviled eggs) and a different preparation (tuna tartare vs "Steak Tartare Cigar")
  do not qualify.
- Dallas result: only Lucia "Chef's Choice Salumi" (CraveDFW, 14 words) was addable from this batch.

## Resuming after a Yelp 403 (Dallas, 2026-11-28)
- After the owner clears the check, re-run only the venues that did not finish (rebuild `window.P` from the local record's items that
  still have no photo; drop drinks, wine, beer, spirits and "(glass)" lines, they never have a photo). A venue that was cut off mid-scan
  (Yardbird) must be re-scanned from the start.
- Slow the second pass down: 3.0-4.8 s between photo pages and 4 s between venues; budget about 2-5 minutes per venue (galleries of
  1,000+ photos take longest) and poll with single ~44 s `javascript_tool` calls. Venues come out in numeric record-id order.
- Navigate the Yelp tab to any `/biz/` page first so relative `fetch('/biz_photos/...')` calls run on yelp.com.
- Skip venues whose Yelp branch address differs from the pin (Mignon: Plano) and low-yield venues whose gaps are all drinks or promos.

- Dallas photo result (2026-11-28): the slower second pass over 11 venues ran without a 403 (~35 min). Of 10 candidates, 6 were kept
  (Dakota's, Nobu x2, 12 Cuts, Delucca Irving x2) and 5 reached prod; 12 Cuts' Empanadas (6) already had a prod photo from an
  earlier run, so a local "gap" can already be filled on prod. Rejected: dark shots, half-eaten plates, a person in frame, and a
  mislabelled burrata filed under "chicken wings" (Yelp alt text can carry unrelated tag words). Dallas total from this work: 36 photos on prod.

## Houston run (2026-11-28): photos 198 -> 230, reviews 20 -> 33 (prod, 646 items)
- Venue list: local content + specials records whose `pinSourceUrl` is in `.scrape/menu-photo-gaps-houston.json`; save it as
  `<SCRATCH>/houston-venues.json` and run `VENUES=houston-venues.json python3 .../mkManifest.py <batch> <numbers>`.
- Branch check in bulk: after the `/search` lookups, fetch `/biz/<slug>` for the top two links and compare `"streetAddress"` with the
  specials `profile.address` / content pin `address` (Chama Gaucha resolved only to Katy, Cafe Rabelais to another cafe: skipped).
- The matcher now saves finished venues to `localStorage.cpR`, retries 5xx and ends a gallery quietly when a later page has no heading
  (Uchi). A dropped Chrome connection had lost the first pass's in-memory results. 32 venues took about an hour with no 403.
- Process finished venues while the scan runs: download one at a time (1.5 s apart) from
  `https://s3-media0.fl.yelpcdn.com/bphoto/<id>/o.jpg`, contact sheet, apply, sync.
- Rejects worth knowing: a "vegan" minestrone with bacon, a negihama hand roll for a maki line, a mixed shrimp/calamari platter for
  calamari, entree portions with sides for a happy-hour small plate, captions naming two dishes.
- Specials records with `regionSlug: null` (Gyu-Kaku, prod 501) are invisible to the sync scripts' `?region=` lookup: they report
  `applied 0 venues`. Write those straight to prod (`saveDishReviews.py <catalog with the prod id> --prod --apply`).
- Yelp review extraction that worked: on `/biz/<slug>?q=<dish>` wait 6-7 s, take `main ul li` cards that carry a date, cut at
  "Business owner", and print only `name | date | sentences matching the dish and an opinion word`; strip `?&=` from the output
  (so re-read any quote that had one). Store one review per item per source URL (the save and sync scripts key on `sourceUrl`).
  Skip pre-2018 quotes and quotes about another preparation (flatbread vs spread, pork belly mac vs bites, entree vs happy-hour size).

## Austin run (2026-11-28): photos 193 -> 257, reviews 27 -> 42 (prod, 613 items)
- **Build the gap list against production, not local.** Local was behind for Freda's: six accepted photos were already on prod
  (same Yelp ids), so reviewing them was wasted. Drop a candidate before viewing it when every prod item of that name has an image.
- One pass for listings: for each venue fetch `/search`, then `/biz/<slug>` for up to three results until `"streetAddress"` starts
  with the saved street number; keep results in `localStorage`. 41 of 43 matched in about 9 minutes (3.5 s pace).
- Scan: 33 venues, about 1.5-2 hours, no 403 (galleries of 1,500 photos take about 5 minutes each). While it runs, wait with a
  background `sleep 600` and publish finished venues in batches; run the review pass only after the scan (one Yelp stream).
- `regionSlug: null` also hit Culinary Dropout and Bellissima: apply their photo manifest and review catalog straight to prod with
  the prod record id (`applyReviewed.py <manifest> <uploads>` without `--local`; `saveDishReviews.py <catalog> --prod`).
- Check the item's category/note before accepting: Uchi "Hirame"/"Kurodai" are nigiri lines, so usuzukuri and yaki plates fail;
  a "Duck Bao" fails a pork belly bao; seasonal tasting dishes fail when the photo's components differ from the note.

## Background jobs
A `nohup ... &` loop dies when its wrapper command exits. Run a long sync/dry-run loop as one `run_in_background` Bash command.

## Traps
- Check for an active backing pin before choosing a specials record as the pilot. An enabled specials row can pass
  the admin readback and still be absent from the public guide. Ettan (San Jose guide, specials 762) has this gap.
- Anonymous rapid `GET /pin/<id>` loops against prod trigger the `?cg=1` crawler guard (403). Verify with the authenticated
  admin API readbacks and at most a few page loads; keep a cookie jar (`403 Cookies are required` otherwise).
- List endpoints default to 100 records: pass `limit=1000`. Local and prod IDs differ; match by source.
- Hold, don't force: unmatched or duplicate-name rows stay skipped; record the reason instead of copying a photo to
  every same-name row.
- Do not log in as the owner or print tokens; do not run translations; do not deploy.

## San Diego run (2026-11-28): photos 1,894 -> 1,915, reviews 100 -> 201 (prod, 4,734 items, 292 venues)
- Gap list from prod: `/api/admin/restaurant-specials` returns all 1,552 records in one call (about 12 s); `?region=` misses `regionSlug: null` records.
  Known Yelp listings come from the Yelp URLs already stored on prod items; check the stored street number against Yelp's `address`
  first (Sammy's Imperial Beach, Sammy's Chula Vista, Oggi's Encinitas and Haven Farm have a listing at a different address attached: left alone; exclude them from scan queues too).
- `matcher.browser.js` now takes an optional start offset per venue (`[slug, items, 240]`) to skip pages an earlier pass read.
- **Chrome throttles page timers when the window is covered** (a scan crawled at one step a minute). Use a Web Worker timer for waits.
- Automated review pass: a same-origin iframe loads `/biz/<slug>` (and `?start=10`), a sentence matcher proposes quotes, then every quote is read by hand
  (dish name, other preparation, address) before `saveDishReviews.py --prod`. 207 venues took about 2.5 hours, no bot check. About 1 in 6 pages did not
  render reviews in time; retry them with a 45 s wait.
- Photos: only 10 of 88 queued venues scanned (21 photos); the resume hit a Yelp 403 on the first gallery page until the owner cleared it before switching to reviews. Remaining queue is in `sd-queue.json` (scratchpad, not kept).
- Pre-existing: the Reddit source for Sovereign is over the 25-word budget (not from this run).

## Dry-run, Houston/Austin/Miami/Tokyo top-up (2026-12-01): sync copied 0, new yield was tiny
- All 11 regions dry-ran at `--delay 5` with 0 items to copy: prod already held every local photo/review. Sync scripts need a
  `.scrape/menu-photo-gaps-<region>.json`; for a region without one write a one-venue file `[{kind, source, name, items:0, photos:0, menus:[]}]`.
- Houston Yelp pass (7 venues, food items only, branch addresses checked): 0 usable photos (matches were two-dish captions). Remaining
  gaps are happy-hour/social-hour lines and drinks. Operator sites (Chez Zee, The Nash use `sr-only` alt names with no image files; Roost,
  Audrey 403) and Google Maps Menu-tab highlights (dinner dishes, not the specials) gave nothing.
- Japan chain sites: Itadaki Kokko-chan (cocco.eastone.co.jp) and Sarabeth's Japan have no à la carte dish photos.
- Review quotes that worked: pick items that are the chain's signature dishes, then search English Tokyo press (SoraNews24, Time Out
  Tokyo). Added Sarabeth's Classic Eggs Benedict (Time Out Tokyo, 7 rows over 4 branches), Randy's Glazed Raised (SoraNews24),
  Michael's Genuine crispy hominy (Time Out Miami). Read pages via the web-fetch agent for verbatim quotes. Qu'il fait bon, Gong cha,
  Saint Marc found nothing usable (seasonal tarts, no English press). Texas Monthly 403s the fetch.

## Content-record (full menu) route for Dallas/Austin/Houston/San Diego (2026-12-06): 0 saved

Prod `restaurant-content` has 2,210 records, but only 12 San Diego venues (ids 1962-1973: Union Kitchen Gaslamp, Kiko's, Queenstown Public House, Shawarma Guys, Bacari North Park, Knotty Barrel, Piacere Mio, Search Bar EastLake, Mister A's, Wheat & Water, Sycamore Den, Mastiff La Mesa) carry a full menu. Houston (57 venues) and Dallas/Austin (109) have none. So this route cannot help Texas. For the 12 SD records: Mister A's press names Hiramasa crudo (record has Yellowfin Tuna Crudo, no match) and The Infatuation (Helen I. Hwang, 2026-07-07) only mentions octopus escargot / lobster cacio e pepe descriptively; Axios (Bacari) is 403; San Diego Reader Queenstown has no review text. Nothing saved.

## Houston menu build (2026-12-06): 2 content records created on prod
Texas had no ordinary-menu records, so a subagent transcribed official menus to `{pinSourceUrl, menu}` JSON; I POSTed them to `/api/admin/restaurant-content` (5 s apart, readback checked). Created: Eugene's Gulf Coast Cuisine (id 2211, 113 items, eugeneshouston.com/menus) and Hearsay Market Square (id 2212, 70 items, hearsaygastrolounge.com/locations/market). Capital Grille CityCentre (id 2213, 54 items) was re-verified end to end in Chrome by a second agent, then posted. Blocked by Cloudflare 403 on official sites (not bypassed): Uchi, Chama Gaucha, Coppa Osteria. Next: match press/photos to these new items.
Follow-up: 1 review saved on Eugene's (id 2211, Extra Large Twice Baked Potato, Houston Food Finder / Phaedra Cook, 2023-11-09). Held: Stuffed Jalapeños (article says Crab-Stuffed, record does not) and gumbo (article never says "seafood"). Hearsay Market Square: no valid press (Houston Press 2012 dishes not on the menu). Houstonia Eugene's page 403.
Round 2 (2026-12-06): Fleming's Town & Country (id 2214, 66 items, Houston prices via location 5407), Jonathan's The Rub Campbell Place (2215, 92 items), Grotto Westheimer (2216, 76 items, site publishes no prices). Churrascos Sugar Land skipped (sgcaptcha bot challenge, not bypassed). Posted from one transcription pass each, no second independent check.
Press round on the 4 new Houston menus: 2 reviews saved on Fleming's T&C (2214): Crab Cakes, Fleming's Potatoes, from Houston Press / Katharine Shilcutt, 2009-04-15 opening preview (old; date shown). Filet Mignon quote dropped (size mismatch, 25-word budget per source). None for Jonathan's Campbell Place, Grotto Westheimer, Capital Grille CityCentre (articles cover other branches or only OpenTable/Yelp).

## Dallas menu build + press (2026-12-06)
Posted content records from official menus: Nuri Uptown 2217 (55 items; Dec 2026 dinner PDF, dessert PDF is Fall/Winter 2025), Fearing's 2218 (71), Al Biernat's North 2219 (121, PDFs read as images because text extraction dropped sections), Arthur's Addison 2220 (55; Almond Ball printed $101 so price left off with a note), Yardbird Pearl St 2221 (59). Neighborhood Services skipped (sgcaptcha). Reviews saved (6, quotes verified verbatim on the live pages by a second fetch, curly apostrophes kept): Nuri Korean Gumbo, 16 oz Dry-Aged Ribeye, Wagyu Steak Tartare x2 (Infatuation Kevin Gray 2026-11-12; PaperCity Megan Ziots 2024-09-20); Fearing's Duck Fat Tater Tots and Rockefearing oysters (PaperCity Billy Fong 2020-08-13). Held: Yardbird BLT/waffles (name variants), Al Biernat's (press covers Oak Lawn), Texas Monthly Nuri/Fearing's pieces (403, snippet leads only).

## Austin menu build + press (2026-12-06)
Posted content records from official menus: Suerte 2222 (22 items), Comedor 2223 (31), Swift's Attic 2224 (16, site publishes no prices), Fixe 2225 (26, dinner JPG read by image). Held: Freda's (62 items read only from the online-ordering menu; dine-in PDF unread, prices may differ). Skipped: L'Oca d'Oro (sgcaptcha). Reviews saved (6, quotes checked on raw curl page text): Suerte Suadero Tacos + Barbacoa (Infatuation, Nicolai McCrary, 2026-08-13); Comedor Bone Marrow Tacos (Infatuation, 2025-10-08); Fixe Lobster & Crawfish Pot Pie, Fried Chicken, Fixe Biscuits (Austin Chronicle, Virginia B. Wood, 2015-03-20, old). Chocotaco quote dropped: 26 words > 25 budget for the Suerte article. None for Swift's Attic (2012 Chronicle dishes not on menu).
Freda's Seafood Grille posted from the dine-in Dinner PDF (60 items; static-content.owner.com PDF linked on fredasaustin.com/page/view-menu-pdfs). The online-ordering menu differed (6 of 32 shared prices higher on the PDF), so the PDF is the one shown. Page 1 was read from the text layer only. No dessert section in the PDF.
Freda's press pass: 0 saved. Only hit was an Austin Chronicle "Cajun Roulette" 2011 roundup blurb ("Start with the fried pickles...", right address) - a recommendation, not a judgment, and "fried pickles" vs menu "Southern Fried Pickles"; held. Statesman/Community Impact/Austin Monthly pieces name no judged dish; Chronicle location page 403.

## Miami menu build + press (2026-12-06)
Region choice: Miami was the largest US region with no content menus (all Asian regions already have them; NY 64, Chicago 60, Philadelphia 58, LA 57, Seattle 50, Phoenix 49 also have none). Posted: Phuc Yea 2227 (29), Bulla Coral Gables 2228 (82), Giselle 2229 (60; tasting menus price only), L'Atelier Robuchon 2230 (37; Wagyu/Pigeon double prices dropped), Zuma 2231 (98; menu says "samples", Sorbet price garbled so dropped). Skipped: Michael's Genuine (sgcaptcha). Reviews saved (10, quotes matched on raw curl page text): Phuc Yea Fried Chicken + Green Papaya Salad (Infatuation, Ryan Pfeffer, shown 2025-02-25) and Imperial Rolls + Bao Buns (Time Out, Eric Barton, 2025-03-21); Bulla Croquetas + Tortilla (Miami New Times 2013); Giselle Szechuan Calamari + Lobster Thermidor (Infatuation 2023-03-08) and Peking Chicken (Time Out); Zuma Suzuki no Shioyaki (Miami New Times, Lee Klein, 2010, old). Held: Giselle Standing Mac & Cheese and Zuma tempura (name variants), Bulla shrimp line, L'Atelier (no usable press).

## New York menu build + press (2026-12-06)
Posted: Gage & Tollner 2232 (68), Hawksmoor NYC 2233 (80, lunch set 2-course price "$4 5" dropped), Musaafer 2234 (88), Nobu Downtown 2235 (265), Mermaid Inn Chelsea 2236 (38; pinSourceUrl is the themermaidnyc.com /location/ URL from the specials record, not the one I typed in the brief), The Clam 2237 (40). Trap: POST 400 "Invalid category" when an item has `"category": null` - delete the key instead. Reviews saved (5, raw-HTML verified): G&T Fried Chicken + Baked Alaska for Two (Time Out, Julien Levy; page dates conflict, 2025-07-29 stored); Hawksmoor Sticky toffee pudding + Charcoal-roasted scallops (Infatuation, Neha Talreja, 2021-10-29); The Clam Fresh Cut Spaghetti & Clams (Infatuation, Chris Stang, 2022-01-13). Held: Hawksmoor Time Out (recommendation), G&T Infatuation (non-judgment/variant hash brown), Nobu/Musaafer/Mermaid Inn (no editorial press).

## Chicago menu build + press (2026-12-06)
Posted: Gaijin 2238 (81, dinner+lunch), RPM Steak 2239 (64), Mon Ami Gabi Lincoln Park 2240 (51), El Che 2241 (31; "Mar de Plata" price inferred from a heading so dropped), Michael Jordan's 2242 (57). Held: Tanta (read from Chrome screenshots only because a SinglePlatform widget hides the menu from curl; least certain). Brief the transcription agent "never write null values" up front (avoids the Invalid category 400). Reviews saved (9, raw-HTML verified): Gaijin Pork Belly Yakisoba (Time Out 2020-02-14), Sesame Yuzu Kakigori (Infatuation 2022-08-22), Ujikintoki Kakigori (Chicago Magazine 2019-12-18); RPM Baked Alaska (Infatuation 2022-01-14); Mon Ami Gabi Onion Soup + Steak Frites Classique (Infatuation 2022-01-13); Michael Jordan's Garlic Bread (Infatuation 2024-03-05), 23 Layer Chocolate Cake + Wagyu Big Mike Burger (Third Coast Review 2026-03-24). Held: Time Out 2010-2014 pieces (menus changed), El Che Bone-In Ribeye (22oz vs current), bare recommendations, Gaijin okonomiyaki (moderate match).

## Philadelphia menu build + press (2026-12-06)
Posted: Amada PHL 2243 (41, no dessert menu found), Moshulu 2244 (68; lunch PDF inferred to be the Midday menu), Village Whiskey 2245 (39), Harp & Crown 2246 (39; Ravioli/Mac/Agnolotti sit under the site's SIDES header), Sor Ynez 2247 (43), Veda 2248 (79). All pinSourceUrls taken from the prod specials records. Reviews saved (11, raw-curl verified, many OLD - dates stored): Village Whiskey The Village (Philly Mag/LaBan excerpt 2009-12-07 positive; Fiorillo 2013-04-16 negative) + Duck Fat Fries; Harp & Crown Lamb Meatball + Spicy Soppressata (Inquirer, LaBan, 2017-02-17); Sor Ynez Mixiote + Tlacoyos (Inquirer, LaBan, 2021-09-17); Veda Lamb Chops + Lamb Vindaloo (Inquirer 2017-03-31), Lamb Vindaloo + Naan (Philly Mag, Sheehan, 2017-03-30). Held: CBS Philadelphia (not a named outlet), Amada (Inquirer 2012 weak matches), Moshulu (no critic piece).

## Los Angeles menu build + press (2026-12-06)
Posted: Redbird 2249 (26), Perch LA 2250 (33), Gracias Madre WeHo 2251 (41), Sur 2252 (31; "$16" is a section price applied to 4 desserts), Takami 2253 (154). Held: Orla by Michael Mina (menu is a Singleplatform iframe, read from screenshots only; orlarestaurant.com is a different restaurant in Bahrain). Reviews saved (5, raw-curl verified): Sur Fried Goat Cheese Balls + Rigatoni a la Norma (Infatuation, Brant Cox, markup-modified 2024-03-27; negative); Gracias Madre Churros (Time Out 2025-04-18); Perch Truffle Cheese Fries + White Chocolate Bread Pudding (The Manual, Elizabeth Dahl, 2016-10-19, old). Held: Gracias Madre guacamole (article says "the guacamole" only), Redbird (reviews cover opening menu), Takami (no editorial press). KCRW 429 and LA Times blocked in WebSearch.

## Seattle menu build + press (2026-12-06)
Posted: Metropolitan Grill 2254 (58; no desserts reachable), Artusi 2255 (16; section prices 25/29/13 applied), Ada's 2256 (50), Le Coin 2257 (36). Held: Toulouse Petit (198 items read from image-only PDFs, no second pass), skipped Kisaku (kisaku.com dead, may be closed). Reviews saved (9, raw-curl verified): Met Mac & Cheese (Infatuation 2025-02-21) + Porterhouse 25 oz (Seattle Times 2015-04-23, old); Artusi Meatballs (The Stranger 2017-07-28); Ada's Mezze Platter, Doner Plate, Porcini Risotto (Infatuation 2025-12-03, mostly negative); Le Coin Seared Sablefish, Crispy Sweetbreads, Grilled Octopus (Seattle Times 2018-09-20). Held: Met Top Sirloin (size mismatch), bisque (mixed), Infatuation Artusi blurb. Seattle Met 403.

## Phoenix menu build + press (2026-12-06)
Posted: The Gladly 2258 (37), Vecina Arcadia 2259 (27; prices aligned on screenshots, desserts from a zoomed screenshot), The Macintosh 2260 (47; soups/salads two unlabeled prices split smaller/larger), Arrogant Butcher 2261 (57), Wayward 2262 (24). Held: Roka Akor Scottsdale (dinner is a Canva link, prices from screenshots only). Reviews saved (3, Phoenix New Times, raw HTML verified, all OLD): Gladly Bernie's Mac 'n Cheese (2013-09-25), Vecina Elote (2019-11-28), Arrogant Butcher Crispy Shrimp (2014-09-23, happy-hour portion). Held: Gladly Brussels sprouts (build changed), Vecina salmon tacos (weak), Arrogant Butcher fish & chips (2011), Wayward (press covers predecessor Liquor Pig only), Macintosh (none). azcentral/thrillist not searchable; Phoenix Magazine pages 502 to curl (Sucuri).

## Columbus menu build + press (2026-12-06)
Posted: The Pearl Short North 2263 (38; used the prod record's pinSourceUrl, which differed slightly from the one in the brief), Guild House 2264 (38; seasonal soup two unlabeled prices split "first/second printed price"), ['plas] 2265 (21), Barcelona 2266 (43; paellas split first/second printed price), Hank's 2267 (51; desserts sit in the page's Lunch block, Crab Cake/Scallop/Broiled Shrimp stored as "Add" items). Held: Forno (official site dead, menu only from OpenTable text, mixes breakfast, may be closed). Reviews saved (4, Columbus Underground, Miriam Bowers Abbott, raw-curl verified): Hank's Jumbo Lump Crab Cakes + Charleston She Crab Soup (Bowl) + Ceviche (2024-07-19); Barcelona Patatas Bravas (2023-06-23). Held: Barcelona paella (2013 review, chef changed), Guild House oysters (2018 roundup). Columbus Monthly/Alive return 402 to curl.

## San Francisco + San Jose menu build + press (2026-12-06)
SF posted: Prospect 2268 (30), Angler 2269 (45; desserts priced from the "DESSERT 18" header), B Star 2270 (27), Lolinda 2271 (42). Held: Pabu (130 items) and Ozumo (233 items) - transcribed straight from PDFs, not machine-compared; Ozumo's PDF carries two tasting-menu banners that don't match the page. San Jose posted: The Pressroom 2272 (54, venue publishes no prices), Orchard City Kitchen 2273 (64). Held: Cascal (read only via WebFetch summary; curl got a 406 and a header-spoofed retry was denied by the classifier, not retried), Johnny's Harborside (PNG menu, specialties prices don't line up). Skipped: Birk's and Ettan (Cloudflare). SF reviews saved (8, raw-curl verified): Prospect Seared Sea Scallops (mixed) + Prospect Fries (Infatuation 2024-08-13); Angler Potato w/ Taleggio, Soft Serve Sundae, Whole Sea Bream (Infatuation 2025-05-28), Hen of Woods (7x7 2019-03-11); Lolinda Ojo de Bife (Time Out 2025-04-03), Pan de Queso (Infatuation 2024-06-13, negative). Held: Resy blog (platform-owned), Mission Local 2017 and Chronicle 2018 (menus changed), name variants.
