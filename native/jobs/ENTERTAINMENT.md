# Game and media jobs

Use a disposable database and a separate local object store for testing. All commands below preview by default. Add `--apply` to write, except for the two-step player import. Use `--pin ID` or `--limit N` to bound a run. The game and media ports cover subsets of the original provider matching and enrichment.

## Steam

`players:backfill --plan NEW.json` reads Steam store links on Gaming pins and checks app data. It prefers merchant buttons over references, sends unmatched names to review, and includes a demo for an upcoming game. Inspect the plan before `players:backfill --apply NEW.json`. A pin with a player chart is skipped. Local writes use a transaction. This command does not open an SSH connection or publish the plan to another server.

`merchants:steam` inserts a missing Steam button for a matched existing link. `games:info` reads ESRB and platform information from Steam. Rows from other sources are protected. Steam search, Wikidata and supplemental ratings remain separate. Use `--cache FILE` for a JSON map keyed by decimal Steam app ID. Each value has name, type, comingSoon, demo, price in USD, platforms, maturityRating and descriptors. A new cache is written only when the path does not exist.

## Pictures and prices

- `media:video-thumbs` stores verified stills for YouTube media with no thumbnails. `media:top-up` looks for an opening image on each eligible source page. It also accepts `--file FILE` containing an array of pinId, pageUrl, imageUrl, credit and optional local file fields. Both commands accept `--dir DIRECTORY` for a local object store.
- `media:dedupe` removes duplicate image links by exact source URL, retaining the preferred link. Different URLs with visually similar pictures require further review.
- `merchants:prices` reads USD offers from JSON-LD or product price metadata. A missing price or a change greater than threefold goes to review. An explicit out-of-stock offer clears the price. `--all` includes recently checked rows. `--file FILE` accepts an object mapping listing URLs to cached HTML. Store-specific review and brand data is not refreshed.

## Sourced findings

Use `--file FILE` with a JSON array of findings, each identified by pinId. Use `--out NEW.json` to save the proposed records. The following commands also support local discovery without a file.

| Command | Inputs and limits |
|---|---|
| media:studio-locations | Uses cached company headquarters for unplaced pins. |
| media:manga-scores | Matches exact manga titles through Jikan. Accepts ratings with source, score, scoreMax and url. |
| media:screen | Matches anime through Jikan. Accepts ratings, episodes with episodeStatus and episodeCount, and an optional YouTube video. |
| media:alt-videos | Searches Dailymotion by exact title. Accepts a video with url, authorName and authorUrl from Dailymotion or Vimeo. |
| merchants:movies | Searches Fandango by title and year. Accepts merchants with label, url and optional price, including Amazon links. |
| games:markets | Searches Polymarket. Accepts references with title, url, confidence and reasoning from Polymarket or Kalshi. |

The following commands accept files too. Video searches can consume provider quota.

| Command | Finding fields |
|---|---|
| media:videos | YouTube search with YOUTUBE_API_KEY. Matches explicit trailer titles. Accepts a video with url, authorName and authorUrl. |
| media:twitch | Twitch Helix with TWITCH_CLIENT_ID and TWITCH_CLIENT_SECRET. Uses an exact category match and selects the most watched clip of at most 90 seconds. Accepts video and an optional references list. |
| media:awards | Reads Crunchyroll, Tokyo Anime Award Festival and Japan Academy tables from Wikipedia by work title. Accepts an awards array with body, award, year, work, result and sourceUrl |
| media:score-markets | Kalshi KXMC and KXRT events matched on title and year. Accepts a market with site, score, url, settled and optional siteUrl. A settled score replaces a forecast and preserves a site's existing rating. |
