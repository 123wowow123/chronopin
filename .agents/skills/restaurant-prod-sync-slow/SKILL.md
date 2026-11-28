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

## Traps
- Anonymous rapid `GET /pin/<id>` loops against prod trigger the `?cg=1` crawler guard (403). Verify with the authenticated
  admin API readbacks and at most a few page loads; keep a cookie jar (`403 Cookies are required` otherwise).
- List endpoints default to 100 records: pass `limit=1000`. Local and prod IDs differ; match by source.
- Hold, don't force: unmatched or duplicate-name rows stay skipped; record the reason instead of copying a photo to
  every same-name row.
- Do not log in as the owner or print tokens; do not run translations; do not deploy.
