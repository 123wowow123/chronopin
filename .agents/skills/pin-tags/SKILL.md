---
name: pin-tags
description: >-
  Use this skill whenever you write tags on pins (creating or editing a pin, a seed or backfill script, a
  research lane, a direct PinTag write), or when asked to merge, rename or clean up duplicate tags. It names
  the one spelling for tags that were merged, so the old spellings are not created again.
---

# Pin tags: one spelling per subject

## Use these

| Write | Never write |
| --- | --- |
| `Data Centers` | `Data Center`, `Data Centre`, `Data Centres`, `DataCenter`, `DataCenters` |
| `United States` | `UnitedStates` |
| `Spin-off` | `Spinoff`, `Spin-Off` (merged on production 2026-12-20, 15 pins) |

Longer tags that contain these words are separate tags and stay as they are (`AI Data Centers`,
`AI Data Center Legislation`).

## Before adding any tag

1. Look for the tag that already exists: `https://www.chronopin.com/tags` has a filter box, or read the counts with
   `GET /api/admin/db/PinTag?name.ilike=%center%`.
2. Reuse its exact spelling. Differences of spacing (`UnitedStates`), singular or plural, and British or American
   spelling (`Centre`) each make a second tag. Case does not (`PinTag.name` is case-insensitive).
3. New multi-word tags keep their spaces and use American spelling.

## What enforces it

`TAG_ALIASES` in `src/lib/tags.ts` rewrites the old spellings when a pin is saved through the pin APIs, in
`tag:` searches, and redirects their `/tag/...` URLs (`movedTagSlug`, used by `src/proxy.ts`). Two gaps:

- Production only does this once that code is deployed.
- **A direct write to `PinTag`** (`/api/admin/db/PinTag`, SQL) skips it. Send the kept spelling yourself, or save
  through `POST /api/pins` / `PUT /api/pins/:id`.

## Merging another duplicate

Changing tags on production pins needs the owner's yes in that conversation, naming the spellings.

1. Count the rows for each spelling (read-only, `scripts/prod-sql.sh`). Show the owner every variant found, not
   only the ones first noticed.
2. Save the old rows to a file (`GET /api/admin/db/PinTag?name=<old>&limit=1000`; refresh the login with
   `admin-login-refresh`).
3. `PinTag` is unique on `(pinId, name)`: where a pin already has the kept spelling, or has two old ones, delete
   the extra row (`DELETE /api/admin/db/PinTag?id.in=...`) and rename the other
   (`PATCH /api/admin/db/PinTag?id.in=...` with `{ "name": "<kept>" }`). Try one row first, then batches of about 40.
4. Verify that no row has an old spelling.
5. Add the spellings to `TAG_ALIASES`, to its test in `src/lib/tags.test.ts`, and to the table above.
