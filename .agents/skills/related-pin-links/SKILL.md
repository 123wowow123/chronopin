---
name: related-pin-links
description: >-
  Use this skill when asked to make pins show as related to each other ("this pin should have that one as
  related", "pins that mention each other"), or to scan production for pins about the same subject that share
  no tags. There is no manual related-pin link: related is computed from tags, so the fix is a shared tag.
---

# Related pins are shared tags

"More like this" (`/api/pins/:id/related`, `Pins.relatedIds` in `src/server/model/pins.ts`) ranks by shared tags
(rarer tags weigh more, tags on more than `RELATED_MAX_TAG_PINS` pins are ignored), then same `companyId`, then the
nearer date. Pages are cached for hours. A pin that names another pin's subject but shares no tag with it never
shows it. Fix it by giving both the same tag, with the spelling already in use (see `pin-tags`).

## One named pair

1. `get_pin` both. Pick tags already on one side that the other lacks (the subject: `Xbox Helix`, `PS6`).
2. `update_pin` with `tags`: **the patch replaces the whole tag list**, so send every existing topic tag plus the new
   ones. Leave out categories (`Music`, `Gaming`, ...) and reserved tags (`Thread`); the pin keeps them.
3. Read back `GET https://www.chronopin.com/api/pins/<id>/related` for both; each should list the other near the top.
4. Older generation or series pins (the previous console launch) can be linked the same way through one shared
   tag such as `Console Launch`; do not tag a pin with a subject it is not about.

## Scan production for pairs

1. Use authorized, read-only PostgreSQL COPY text exports in a private scratch directory. Save the live pins as
   `pins.tsv` (`id, companyId, title, description`) and `PinTagCache` as `tags.tsv` (`pinId, name`). Use tab
   delimiters and no headers.
2. From the checkout root, run `native/target/release/scan_mentions /path/to/scratch-directory` after `make build`.
   The Rust scanner works offline and defaults to the current directory when no path is given. It replaces
   `pairs2.json` in the input directory and prints a preview. Each row lists the lower pin ID, higher pin ID,
   shared tag count, tags mentioned by the first title, and tags mentioned by the second title. It finds pairs
   where each pin's **title** names a tag of the other, with fewer than 2 shared tags. Matching on description text
   instead is mostly noise ("approved", "hybrid", "switch").
3. Keep entity matches (a person, company, venue, event, console); drop generic words and places only mentioned in
   passing. Show the owner the table and get a yes per group before writing (production tag edits).
4. The tag to add is on the **other** side from the one that mentions it: if pin A's title says "Gillette Stadium"
   and the tag `Gillette Stadium` sits on pin B, A needs it (A usually has a short form like `Gillette`). Check the
   real tags with `SELECT ... FROM "PinTag" WHERE "pinId" IN (...)` before editing; the first reading of one scan was
   backwards.
5. Apply with `update_pin` as above, then count the tag (`SELECT name, count(*) FROM "PinTag" ... GROUP BY 1`) and
   spot-check a few `/related` lists.

Pins that link each other by `/pin/ID` in their text (the Nintendo release series, Grammys, roundups) already share
4+ tags; there is nothing to fix there.

Done 2026-12-19: Xbox Helix / PS6 (1868, 1872) and their launch-pin parents; Mamdani, Super Bowl LXI, Lockheed
Martin, Nintendo Switch 2, Wembley, Gillette and Levi's Stadium groups. Left alone: Goldman Sachs vs American Kings
Solar (15726), pending a check that the two are actually linked.
