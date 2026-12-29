# Game and media jobs

Use a disposable database and a separate local object store for testing. All commands below preview by default. Add `--apply` to write, except for the two-step player import. Use repeated `--pin ID`, `--ids ID,ID` or `--limit N` to bound a run. The game and media ports cover subsets of the original provider matching and enrichment.

## Steam

`players:backfill --plan NEW.json` reads Steam store links on Gaming pins and checks app data. It prefers merchant buttons over references, sends unmatched names to review, and includes a demo for an upcoming game. Inspect the plan before `players:backfill --apply NEW.json`. A pin with a player chart is skipped. Local writes use a transaction. This command does not open an SSH connection or publish the plan to another server.

`merchants:steam` inserts a missing Steam button for a matched existing link or an exact Steam store search match. `games:info` reads ESRB and platform information from Steam. Rows from other sources are protected. When links are missing, search checks the product name, quoted titles and title prefixes, and rejects ambiguous app matches, non-games and known release years more than one year apart. Use `--pause MS` between searches and `--out NEW_FILE` for an array of merchant or game info payloads. Wikidata and supplemental ratings remain separate. Use `--cache FILE` for a JSON map keyed by decimal Steam app ID. Each value has name, type, comingSoon, demo, price in USD, platforms, maturityRating, descriptors and optional releaseYear. For offline searches use additional keys such as `"search:New title":[{"id":778,"type":"app","name":"New title"}]` alongside the app details. A new cache is written only when the path does not exist.

## Pictures and prices

- `media:video-thumbs` stores verified stills for YouTube media with no thumbnails. `media:top-up` looks for an opening image on each eligible source page. It also accepts `--file FILE` containing an array of pinId, pageUrl, imageUrl, credit and optional local file fields. Use `--min` on top-up for pins without images. Both commands accept `--dir DIRECTORY` for a local object store.
- `media:dedupe` compares decoded pictures by a 64-bit difference hash. For each pin it keeps the earliest attached matching picture. `--distance N` sets the maximum differing bits from 0 to 64, default 6. Review previews carefully as similar frames and plain backgrounds can produce false matches. Unreadable pictures remain attached. Use `--dir` for local thumbnails. The apply step only marks attachment rows deleted.
- `merchants:prices` reads USD offers from JSON-LD or product price metadata. A missing price or a change greater than threefold goes to review. An explicit out-of-stock offer clears the price. `--all` includes recently checked rows. `--file FILE` accepts an object mapping listing URLs to cached HTML. Store-specific review and brand data is not refreshed.

## Sourced findings

Use `--file FILE` with a JSON array of findings, each identified by pinId. Use `--out NEW.json` to save the proposed records. The following commands also support local discovery without a file.

| Command | Inputs and limits |
|---|---|
| media:studio-locations | Uses cached company headquarters for unplaced pins. |
| media:manga-scores | Matches exact manga titles through Jikan. Accepts ratings with source, score, scoreMax and url. |
| media:screen | Matches anime through Jikan. Accepts ratings, episodes with episodeStatus and episodeCount, an optional YouTube video and streaming links from approved services. Use `--skip-trailer all` or a comma-separated list of pin IDs to omit trailers, or `--streaming-only` to add only streaming links. |
| media:alt-videos | Searches Dailymotion by exact title. Accepts a video with url, authorName and authorUrl from Dailymotion or Vimeo. |
| merchants:movies | Searches Fandango by title and year. Accepts merchants with label, url and optional price, including Amazon links. |
| games:markets | Searches Polymarket. Accepts references with title, url, confidence and reasoning from Polymarket or Kalshi. |

The following commands accept files too. Video searches can consume provider quota. Video, Twitch and alternate video jobs accept `--category NAME`, `--from-id N`, `--offset N` and `--delay SECONDS`.

| Command | Finding fields |
|---|---|
| media:videos | YouTube search with YOUTUBE_API_KEY. Matches explicit trailer titles. Accepts a video with url, authorName and authorUrl. |
| media:twitch | Twitch Helix with TWITCH_CLIENT_ID and TWITCH_CLIENT_SECRET. Uses an exact category match and selects the most watched clip of at most 90 seconds. Accepts video and an optional references list. |
| media:awards | Reads Crunchyroll, Tokyo Anime Award Festival and Japan Academy tables from Wikipedia by work title. Accepts an awards array with body, award, year, work, result and sourceUrl |
| media:score-markets | Kalshi KXMC and KXRT events matched on title and year. Accepts a market with site, score, url, settled and optional siteUrl. A settled score replaces a forecast and preserves a site's existing rating. |
