---
type: API Endpoint
title: Pin Steam player counts
description: A game pin's concurrent Steam players, sampled hourly from Valve and charted on the pin page as daily peaks.
resource: "../../../src/app/api/pins/[id]/players/route.ts"
tags: [api, pins, steam, games]
---

Tables `PinSteamApp` (which apps a pin charts) and `SteamPlayerDay` (peak, sum and count of readings per app per UTC
day), [0274](../../../scripts/db/schema/0274_steam_players.sql). Neither is in `PinBaseView`; `Pin#update()` never
touches them.

* `PUT /api/pins/:id/players` (author or admin) **replaces** the pin's apps:
  `{ "apps": [{ "appId": 3669200, "kind": "game" }, { "appId": 4425970, "kind": "demo" }] }`. It takes a first
  reading at once and answers `{ apps, players }`.
* `GET /api/pins/:id/players` returns `[{ appId, kind, sourceUrl, current, days: [{ day, peak, average, samples }] }]`
  (full game first, up to 365 days), or 204.
* `DELETE /api/pins/:id/players` stops charting; sampled days are kept.

Attach only app ids read from the game's own store page: a demo has its own id
(`/api/appdetails?appids=<game>` lists it under `demos`). A game pin must be tagged `Gaming` for the page to show the
chart.

Sampling ([steamPlayerSampling.ts](../../../src/server/services/steamPlayerSampling.ts)) runs in the production server
(`STEAM_PLAYER_SAMPLING=1` elsewhere, `0` off), at most one reading per app per 55 minutes. Valve publishes no
history, so a chart begins the day its app is attached; the local database samples separately from production. A full
game still listed as coming soon is not sampled (testers report a handful of players), and starts on release.

## Backfill

`npm run players:backfill` attaches charts to existing Gaming pins from the Steam pages they link (the Steam button, else
a source or reference link whose game the title names). Plan, read the `review` list, then apply:

```bash
npm run players:backfill -- --prod --plan plan.json     # read-only, from production over SSH; drop --prod for local
npm run players:backfill -- --apply plan.json --base https://www.chronopin.com --token .scrape/admin.token
```

A plan's pin ids belong to the database it was read from. Apply skips pins that already chart something. New game pins
are attached by the news job's [steamPlayers task](../scraping/daily-jobs.md#steamplayers); a backfill plan covers every
pin that charts nothing, so it brings back a chart that was taken off.

Dated figures from before sampling (a developer's launch peak, total demo players) go in the pin's summary with a
citation, not in these tables. Panel strings: `players.*` in every `messages/*.ts`.
