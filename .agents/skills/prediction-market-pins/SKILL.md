---
name: prediction-market-pins
description: >-
  Use this skill when creating or updating Predicted pins from Polymarket and Kalshi in the 06:00/18:00 news
  job, adding or refreshing Chronopin estimates on market pins, writing up settled markets, and the monthly Brent
  and WTI crude oil commodity threads and their post-settlement updates.
---

# Prediction market pins

Docs: `docs/okf/scraping/daily-jobs.md#predictionmarkets`, `### threadPredicted`. Pins go through the real API
and must reach production.

## Event pins (owner instruction 2026-10-15)
- Scrape interesting, high-volume markets across politics, tech/AI, space, macroeconomics, sports championships,
  culture, plus immediate weekly resolutions.
- Every pin must read as `Predicted`: set `dateConfidence: 'estimated'` (dated to the **predicted event onset**, never
  the market close or settlement buffer) and cite the Kalshi/Polymarket link as `sourceUrl` or a reference. The site
  then adds the `Predicted` tag itself (page, card, `tag:Predicted`). It is a derived reserved tag: the API drops it
  from `tags`, so a pin JSON without it is not a missing tag. Check on the pin page or with `tag:Predicted` search.
- Quote dollar volume and odds **with the observation date**.
- Thread to candidate parents (`parentId`) whenever an earlier event in the series, flight-test programme,
  election cycle or franchise exists. A response series is one linear chain; no branching.
- **Recurring market series are threads (owner, 2026-11-26).** When a market is one instalment of a series that
  recurs (monthly price ladders such as the Ornn H100 average rental price, yearly "which X will happen in 2026/2027"
  markets, the same question per month or year), thread it under the previous instalment's pin with `parentId` as it
  comes up. `find_pins` the series title words first; the first instalment starts the chain and later ones respond to
  the newest pin in it. Seeds: pin 21508 (H100 rental price, Jan 2027; Feb 2027 and later respond to it) and pin 21507
  (which math problems AI solves in 2026; the 2027 edition responds to it).
- Check for duplicates with `GET /api/pins/search?q=...` first. Each reference needs a per-item `sourceUrl`.

## Check both exchanges for every market pin (owner, 2026-12-01)
A market pin cites **Polymarket and Kalshi whenever both list the question**, never one by default. Before creating
a pin, and on every update of an existing one, look for the other exchange's counterpart and add it as a second
source with its own dated odds bullet, reference and (for forecast panels) `market` rows.
- **Find it:** Kalshi `GET https://api.elections.kalshi.com/trade-api/v2/events?status=open&limit=200` pages
  (`cursor`; the feed stops near 8,000 events, so also try `events?series_ticker=KX...` for sports, awards and
  rankings: `KXPREMIERLEAGUE`, `KXMLSCUP`, `KXWHR`, `KXBTCMAXY`, `KXRECSSNBER`, `KXIPO*`, `KXCLAUDE`). Prices from
  `markets?event_ticker=<EVENT>&limit=200`: `yes_bid_dollars`, `yes_ask_dollars`, `last_price_dollars`, `volume_fp`
  (contracts), `status` (`finalized` = already settled, e.g. an eliminated club). Polymarket: `gamma-api.polymarket.com/events?slug=<slug>`, or
  `/public-search?q=` when the pin is Kalshi-first. Search both by the question's words, not the exchange's wording.
- **Cite it:** market page plus the API URL as references (`confidence` 85/90, `publishedDate` = read day), a dated
  bullet on top of `longFormSummary` quoting bid/ask, volume and where the two exchanges differ, and say when the
  rules differ (the 2027 recession pin 1983 is the model). Never put a Kalshi last trade outside the bid/ask book in
  as the price (see the thin-print rule below). A counterpart with **no trades and a wide book** (Kalshi World Happiness,
  Finland 38 bid / 98 ask) is still cited, labelled as unreadable, and the other exchange stays the working estimate.
- **Different question is not a counterpart:** Kalshi "When will Anthropic release Claude 6?" is not the Polymarket
  "next Opus 5.6+" market (pin 15613 has no Kalshi twin as of 2026-12-01). Name the mismatch in the pin instead of
  pairing them, and make a separate pin when the question deserves one.
- **Worked example (2026-12-01):** pins 19332 (Premier League), 20639 (MLS Cup) and 21047 (World Happiness Report)
  were Polymarket-only; they now carry `KXPREMIERLEAGUE-27`, `KXMLSCUP-26` and `KXWHR-27MAR20`. The Kalshi quotes
  also showed Polymarket's 25 November MLS prices were stale (Nashville 19% there, 0-1 cent on Kalshi).
- **Still unpinned Kalshi-only AI markets (2026-12-01):** `KXCLAUDE-CLAUDE6`, `KXPRICEINCREASECLAUDE-27`/`-27M`/`-27U`,
  `KXCHINA1-27DEC31`. Pin them, and look for the Polymarket counterpart.

## Predicted date updates (owner, 2026-11-25; every 06:00 and 18:00 run)
Run `predicted_date_checks` and work every pin it returns (`missed`, `resolved`, `ladder`, `odds`; `odds` = open market, date still ahead, title quotes a percentage not refreshed in 12 hours). Without the tool (no open
job run), read the pin's market (`gamma-api.polymarket.com/events?slug=<slug>`) and apply the same rules.
- **New date:** the first day of the likeliest window still ahead (cumulative ladder: subtract neighbouring lines to
  get each window's share); its last day if that window is under way. Say it is an estimate, not an announced date.
  For "begins by" / ceasefire / "effective by" ladders this is the **most likely effective end date**: the end of the
  window with the biggest share, never the last priced line just because its cumulative odds are highest (the cumulative
  figure always grows with the date). Quote both lines in `dateConfidenceReasoning`. Pin 20946 (US-Iran ceasefire,
  2026-11-26): Nov 23-30 added 16 points (57.5% to 73.5%), Dec 1-31 added 9 (to 82.5%), so the date is Nov 30; Dec 31 was
  set once on the owner's request and was the wrong rule.
- **Thin prints do not move a date (owner, 2026-11-28).** For Kalshi the panels and the date check take a last trade
  outside the bid/ask book as the middle of the quotes (`kalshiTraded`, `src/server/kalshiStream.ts`; a spread over 50c:
  the nearer quote; panels need the deploy). A middle over a wide book is still weak: where a deadline then sits above a
  later one (Oura July about 59 against October 49), read `bid`/`ask` and the market's `trades` and size that window on
  the previous trade. Say in the pin which print was left out and when two steps are close. Pins 20104 (77% on a 33/40 book: date held, an unwarranted delay cleared) and 20094 (92% from four
  contracts: date moved back).
- **Missed date** (the pin's day passed, no event, moved later): set `originalStartDate` to the missed day **only when
  it is empty**, and `delayReasoning` starting `Estimated:`. The start bar shows that date and each later one pushed
  back as separate segments, labelled under the bar (from the update log, `missedDates` in `src/lib/delay.ts`). Later
  slips only move `utcStartDateTime` (and refresh `delayReasoning`); never overwrite `originalStartDate`.
- A date only brought forward, or shifted before it arrived on a pin that never missed one, sets neither field.
- **Title (owner, 2026-11-26):** when the title quotes odds or a date ("Priced at 55% to Begin by November 15"), rewrite
  it on every update to the current figure and the pin's current date, keeping the rest of the wording. Pin 20946's
  title kept the Nov 11 odds and date for two weeks. Old slugs redirect, so a retitle is safe.
- **Also update:** a dated odds bullet on top of `longFormSummary` (with the move), `description`,
  `dateConfidenceReasoning`, `marketVolume` and the market reference's reasoning. `resolved`: the actual date from the
  primary source and `dateConfidence: 'confirmed'`.
- Save with `update_pin` (or a whole-pin `PUT`, see `daily-news-job`), production matched by `sourceUrl`, then read
  back date, `originalStartDate`, author, tags, media, parent. Translations stay with the translation agent.
- Worked example: pin 15613 (next Claude Opus): Nov 30 estimate (Oct 15), brought to Nov 1 (Oct 21, not a slip),
  Nov 1 missed, moved to Dec 1 (Nov 25) with `originalStartDate` 2026-11-01.

### Writing up a settled market (worked example: pin 20961, 2026-11-28)
A pin whose market has closed gets its result, not a forecast. Until it is `confirmed`, `forecast_candidates` keeps
listing it.
1. Open the primary source (the company or official release) and read the market's settlement: Kalshi
   `markets?event_ticker=` (`status`, `result`, `settlement_ts`), Polymarket gamma (`closed`, `outcomePrices`).
   sec.gov refuses a bare `curl`; use `read_page` (never put the owner's email in a User-Agent).
2. `update_pin`: `utcStartDateTime` to the day it happened, `dateConfidence: 'confirmed'`, `dateConfidenceReasoning`
   starting `Confirmed:`, a result title and description, a dated result section on top of `longFormSummary` (including
   how the early odds fared), and the primary source in `addReferences`. Leave `originalStartDate` empty when the event
   came before the pin's date.
3. Put older present-tense lines in the past ("is interim CEO", "results are still due").
4. Check related pins (`find_pins`) so the result matches theirs, then read back date, author, tags, media and parent.

## Chronopin prediction block (owner, 2026-11-26; every 06:00 and 18:00 run)
Docs: `docs/okf/api/pin-forecast.md`. It renders under the market odds (the call, Chronopin's probability beside the
market's, the reasoning, the site pins it rests on) and as a column in each odds panel.

**Coverage (owner, 2026-11-28).** A market pin resolving within about a month must carry an estimate ("these should be
close enough to have chronopin estimates"), on **every open market panel** the pin cites and every row of it ("this does
not have chronopin estimates"). Work soonest first until none due by then is left, then continue with later ones.

- **Queue:** `forecast_candidates`, then `save_pin_forecast`. When the run writes to production both use production and
  its ids; a tool server started before a code change keeps the old code (reconnect with `/mcp` or a new session). Take
  evidence ids from `get_pin` (production), not `find_pins` (local ids), and check the titles the save returns.
- **Settled market:** no forecast; write the result up (above). An event already decided the same day counts too.
- **Closed market with an old call still showing (owner, 2026-12-02, pin 15612):** mark the block cancelled. `PUT` the
  forecast with `outcome` starting `Cancelled:`, `reasoning` saying what closed, how it settled and what the last call
  was, and no `probability`, `marketProbability`, `evidence` or `outcomes`. Do this even if the pin stays `estimated`
  on a placeholder date; do not give it a new call unless a new market opens.
- **Cancelled pin (`dateConfidence: 'cancelled'`, migration 0276):** when every listed deadline settled No and no later
  market is open, set the pin to `cancelled` with `dateConfidenceReasoning` starting `Cancelled:`. The page shows a
  CANCELLED badge, no countdown, day count or delay, the calendar feed says `STATUS:CANCELLED`, and the date check and
  forecast queue skip it. Needs the deployed code; if a new market opens, set it back to `estimated`.
- **Read first:** the market's resolution rules, its current odds, and fresh pages on the question, then related site
  pins (earlier instalments, the company's recent pins, data-series pins). The rules often decide the call: who must
  announce (the AI-math market needs the lab, not an employee), what counts as a strike or a ceasefire, which contract
  month an oil reading tracks. A fact that settles the question (Capital One owning Brex) is worth telling the owner.
- **Fields:** `probability` = chance the market's headline outcome happens; `marketProbability` = the market's figure
  that day. Disagree with the market only for a sourced reason, and say what would change the call; with no independent
  information, stay close and say so. At most 6 `evidence` pins you opened. Never invent figures.
- **`reasoning` (at most 1200)** is read by the public: plain facts with dates, unverified figures labelled as such, no
  notes about our process beyond what a reader needs. Keep room for the other markets' sentence.
- **A large gap** (dozens of pins): split into topic lanes of drafting agents with a big search budget (they draft
  JSON only; the lead checks labels, consistency and claims, then saves). 2026-11-28 (43 pins, five lanes): check
  filing figures that come only from secondary summaries (cut what cannot be confirmed), replace pronouns with names,
  and drop rows duplicated with and without `market`.
- **Stale last trades:** the exchange's last price can be one tiny trade far from the book (Waymo 77% on a 33/40 book,
  Oura 92% on 41/66; the panel's rule is above; Kalshi IPO ladders also need an effective S-1, pricing or a ticker, not a filing). Quote bid and
  ask, say so, and do not date or title a pin from such a print.
- **`outcomes`:** every row, label exactly as the panel shows it (`Above $3.00`), probabilities whole numbers. At most
  60 rows a pin: past that, the top 12 of each market (a panel shows six). Rows of
  the pin's own (`sourceUrl`) market need no `market`; rows of any other cited market carry `market` (that market's
  link), because markets share labels ("December 31, 2027"). A save with `market` needs the deployed 2026-11-28 code.
- **Consistency:** a ladder comes from one distribution (never copy thin, out-of-order exchange quotes: oil rows far
  from the money showed 25% on stale books), and markets on one pin agree (a signed peace text no likelier than a
  ceasefire; a meeting likelier only for a stated reason). A one-winner field adds to about 100, a top-five list to
  about 500, unless the rules let several rows win.
- **Outside a job run:** build the queue from production (`prodForecastCandidates` in `src/server/jobs/pinApi.ts`) and
  `PUT /api/pins/:id/forecast` with the admin token (`admin-login-refresh`). The PUT replaces the whole call, so send
  the existing outcome, reasoning, evidence and rows with the change. Read it back, and view one pin page (odds panels
  can take about 30 seconds to appear).
- Redo calls older than 3 days.

## Unconfirmed reports panel (owner, 2026-11-25)
- The scrape's reference search records them for any new pin, and every 06:00/18:00 run looks for them on each pin it researches (daily-news-job skill, "Unconfirmed reports on every pin"). While updating a predicted pin, look for fresh leak or unnamed-source reports about the event.
- Add each as a reference: `confidence` under 50 (40), `publishedDate`, **no** `startDate`/`endDate`, `reasoning` =
  `Unconfirmed report: <who reported what, when, and on what basis; that the company has not confirmed it>`. Write it
  for readers (no notes about our process); at most one or two sentences, only what the page says.
- It shows under the market odds (`PinUnconfirmedReports`) and is left out of the article rewrite. Never put the claim
  in the title, description, summary or date reasoning. Confirmed or disproved: drop the prefix and re-rate it.

## Pictures must match the title (owner, 2026-11-25)
- **Open and look at the picture** before saving it, and again on every pin the date check returns. Any words, model or
  version number, team, person or year in it must agree with the title. Pin 15613 ("Next Claude Opus Model") showed
  "Claude Sonnet 5.5": the previous release's announcement art.
- An unreleased product has no art of its own: use the product line's official picture with **no version in it**, never
  a sibling's or an earlier release's announcement card. Anthropic: the `og:image` of `anthropic.com/claude/opus`
  (or `/sonnet`, `/haiku`), a plain "Claude Opus" wordmark; other makers: the product line's own page.
- Replace it (do not just add a second one): whole-pin `PUT` without the wrong medium, credit the new one
  (`pin-media-azure`), `POST /api/admin/pins/expire`, then view the pin page on production.

## Refresh championship pins (2026-11-25)
- Long-dated "who will win" pins (NBA, Super Bowl, World Series, World Cup, elections) go stale: pin 1955's
  newest snapshot was a month old. Each run, update any whose newest snapshot is over 7 days old with
  `update_pin`: a new dated bullet on top of `longFormSummary` (top teams, volume, move since the last one), a
  fresh `description` starting with year + top-three odds + as-of date (meta cuts near 155 characters), and a
  search-wording title ("2027 NBA Champion Odds: Who Will Win ..."). Old slugs 308 to the new one.
- Polymarket: `gamma-api.polymarket.com/events?slug=<slug>` (`outcomePrices[0]` per market, `volume`).

## Monthly Brent and WTI pins
- One pin per commodity per month: tag `Predicted`, `dateConfidence: 'estimated'`, dated to the month's
  **settlement date**, quoting the modal strike distribution and dollar volume, under `@EnergyDesk` or `@EconDesk`.
- Thread to the prior month's pin in that commodity's chain (`parentId`); any author may be in the chain (threads are no longer limited to one author, 2026-11-26).
- Never put an earlier month's `kalshi.com/markets/...` page in a pin's `sourceUrl`, references or cites: the pin page
  draws an odds table for every market page it links (2026-12-09, pin 21642 showed November's). Cite the prior
  settlement with the `api.elections.kalshi.com` event URL instead.
- Keep `longFormSummary` scannable (owner, 2026-12-09, pin 21642 "unreadable"): one plain lead sentence, a table of
  readings (date, even-odds price, contracts), a table of the latest strike odds only, then short settlement bullets.
  A refresh adds one table row and replaces the odds table; never append a paragraph listing every strike.
  This applies to **every** prediction-market pin, not only oil: `update_pin` refuses a summary that gains a block
  over 450 characters or grows past 3,000 (`src/lib/wallOfText.ts`). Rewrite it; do not work around the refusal.
- Add the Polymarket and Polymarket US market for the same commodity and month as a reference whenever one exists
  (owner, 2026-12-09), so the pin shows its table too; check both on every create and refresh. WTI:
  `polymarket.com/event/what-price-will-wti-hit-in-<month>-<year>` (pays on prices touched, not the settlement; say so
  in the reference). As of 2026-12-09 there was no December 2026 crude market on either, no Brent price market, and
  Polymarket US listed only 15-minute, hourly and daily WTI up/down, which do not belong on a monthly pin.
- After realization: write the final settlement value, set `dateConfidence: 'confirmed'`, and add reasoning on
  why the prediction hit or missed against the drivers (OPEC+ quota compliance, Hormuz/geopolitical risk premia,
  commercial and SPR inventories, global refinery demand).

## Music-contest pins (Eurovision, song contests)
A market on a song contest's winner gets a **Contenders** panel with each entry's song, listed and playable.
- Save the entries with `PUT /api/pins/:id/candidates` (replaces the list; author or admin). Row: `category: "entry"`,
  `rank` (1 = market favourite), `name` = the **song**, `artist` = `"Performer · Country"`, `odds` (cents, from the
  market, read on `asOf`), `oddsLabel: "winner"`, `sourceUrl` = the market, `previewUrl` = a direct ~30 s audio
  preview, `workPinId` when the song has its own pin. Schema: `0146` + `0257`; code: `PinCandidates`,
  `EntryTracklist`, `src/server/model/pinCandidate.ts`.
- One list per pin: the card is full width, and each row carries the album control's round play button (same queue
  and global player bar as a music pin's album), rank, song · performer, and the price bar. Never add a second
  tracklist box for the same songs.
- Preview audio: iTunes Search (`itunes.apple.com/search?term=<performer song>&entity=song`), taking `previewUrl`
  only when track and artist both match. No match: leave `previewUrl` null (no play button on that row). Never
  invent a URL, a song or an entry; list every country in the contest, not only the ones with odds.
- Songs come from the organiser's entry list; cite it. Cross-check titles and performers in a second source (Wikipedia's
  participants table, the broadcaster's artist guide). Spell titles as the organiser does; for a two-country-spelling
  case (Bhutan "Lhayi Semo") use the organiser's.
- Prices: the market page's Yes price in cents on the day you read it, `asOf` that day (the page may show a rounded
  percentage that differs from the price; use the price). Rank by price, favourite first.
- iTunes traps: a fuzzy search returns a different song (Thailand's "Aroma" first matched "Pos Ronda Aroma
  Misteri"); retry with the performer's other stage name or the `th`/`vn`/`kr` storefront. Accept a stage-name
  variant (Laos "Thinla" is "Thinlamphone", Thailand's is "MANG & Daou Pittaya") only when the title matches.
- Media (three per pin): the contest's own press images, not Commons first. Official site images are served from the
  organiser's CMS (`cms.eurovisionasia.com/api/media/file/...`, send the site as `Referer`): the trophy, the running-
  order graphic, an on-stage or rehearsal shot of an entry. View each; skip a portrait you cannot tie to a named
  entry. Credit "(EBU / <contest>)" with the organiser's news page as `authorUrl`; store in Azure (`pin-media-azure`).
- Template for the whole backfill (candidates + Azure upload + credits + readback):
  `scripts/markets/eurovision-asia-backfill-2026-11-11.mjs` (dry run by default, `--apply` writes to production).
  Re-run it on contest day to refresh prices, and after the final write the result in the pin.
- Translations stay with the translation agent.

### Setlist markets (which songs a headliner plays; Jay-Z Super Bowl LXI, pin 20934)
Same panel and control, with `category: "setlist"` and `oddsLabel: "played"` (migration 0258; heading "Setlist songs",
subtitle "Market price to be played"). List **every** song the market offers (25 for Jay-Z), `name` as Polymarket
spells it (masked profanity stays masked), `artist` as the credited recording on iTunes (a feature is credited to the
lead: Rihanna's "Umbrella", Beyoncé's "Crazy in Love"). Illiquid songs show stale last prices (92¢ with $0 volume):
use the page's **displayed percentage**, which is the midpoint, never the raw cent price. Media: the announcement
photo (Roc Nation, via JamBase, `Photo via Roc Nation`) and the venue (Commons, CC BY 2.0, credited); the NFL/Apple
newsroom pages had no downloadable press photo. Script: `scripts/markets/jayz-halftime-backfill-2026-11-11.mjs`
(`--local` writes to localhost; production needs 0258 and the setlist code deployed first).

### Artist-ranking markets (Spotify top artist of the year, pin 1965)
`category: "ranking"` (migration 0259; heading "Artists in the running", price label "to win"). `name` = the artist,
`artist` = the track the row previews, `previewUrl` = an iTunes preview of **one well-known track** (a signature
song, not a claim about their most-streamed track). List every named artist on the market, favourite first, with the
page's displayed percentage. Media: the publisher's newsroom chart, labelled as the previous year's ranking when it is
(Wrapped 2025 top artists for the 2026 market). Script: `scripts/markets/spotify-top-artist-backfill-2026-11-11.mjs`.

## Track record (/predictions)
After creating pins, call `prediction_accuracy` (`apply: true`): it records each market's odds once and settles closed
ones; the page shows hit rate, Brier score and calibration. Never edit `PredictionRecord.outcomes` by hand: the page
is only trustworthy while the recorded odds are the ones the pin was written with.

## Checks
Citations `[n]` must be within the reference count; no reference repeats the sourceUrl; scan for eaten `$`
amounts; company stock lines must match the company ticker note exactly. Live odds panels use Kalshi/Polymarket
(`PinSeries`/market odds); see memory notes prediction-market-scraping and kalshi-score-markets.

## Music-contender traps (from the 2026-11-11 backfill)

- `PinCandidate.category` is `varchar(8)`: new category names must fit (`setlist` 7, `ranking` 7).
- `oddsLabel` values are `nominee`, `winner`, `played`. A new one needs the CHECK constraint, `candidatesProblem`, the type in `src/lib/candidates.ts` and the subtitle in `PinCandidates`.
- iTunes search returns look-alike songs: accept a match only when title and artist both agree (Thailand's "Aroma"). Unconfirmed: Laos "BAE" is assumed to be Thinla (iTunes artist "Thinlamphone").
- Use Polymarket's displayed percentage (`outcomePrices` mid), never the Yes cent price; illiquid outcomes show stale cents.
- `addMedia` through `PUT` drops credits: the scripts PATCH `/api/admin/db/Medium` afterwards and read back.
- Refresh by editing the odds in `scripts/markets/*-backfill-*.mjs` and re-running `--apply` (prod by default, `--local` for localhost): Eurovision Asia final 14 Nov 2026, Spotify Wrapped about 3 Dec 2026, Super Bowl LXI 14 Feb 2027. After the result, write it into the pin text.
- Not backfilled: pin 1963 (headliner resolved; 20934 covers it) and 1961 (Game Awards GOTY: not music, needs a plain contenders list with covers).
