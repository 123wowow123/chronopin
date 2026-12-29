---
name: pin-field-and-api-dev
description: >-
  Use this skill when adding a new field to the Pin or User model in Chronopin, or when exercising the
  authenticated API from scripts (getting a token, who may edit a pin, safe PUT round-trips, posting pins).
---

# Adding fields and driving the API

This repo's Next.js has breaking changes: read the relevant guide in `node_modules/next/dist/docs/` before
writing Next code.

## New Pin field checklist (a miss is silent)
1. Schema: new numbered file in `scripts/db/schema/` (`ALTER TABLE "Pin" ADD COLUMN ...`), plus
   `CREATE OR REPLACE VIEW "PinBaseView"` if exposed. Apply with `native/target/release/jobs create:db`.
2. Write SQL: `createPin` in `src/server/model/pinShared.ts`, `updatePinRow` in `src/server/model/pin.ts`.
3. Timeline: `PAGE_COLUMNS` in `src/server/model/pins.ts` is explicit.
4. Server model: `BasePinProp` in `src/server/model/basePin.ts`.
5. Types/UI: `PinJson` in `src/lib/types.ts`; `PinCard.tsx`, pin page `src/app/pin/[id]/[slug]/page.tsx`;
   JSON-LD in `src/lib/seo.ts` if relevant.
6. Extraction: `SCHEMA` in `src/server/extract/index.ts`, `systemPrompt.ts`, `applyExtracted`, `applyScrape`.
7. **Edit form (destroys data if missed):** `pinToForm`/`formToPin` in `src/lib/pinForm.ts` and `PinForm.tsx`; the
   PUT writes every column so a missing field is NULLed on the next edit. Add to `pinForm.test.ts`.
8. PinBaseCache: pins read from the cache; a new table needs the three pinBaseCache triggers.
9. UI strings: edit every `messages/*.ts` locale in the same change.
Verify: `curl /api/pins/:id`, `curl /api/main`, `make test`, `make browser`.

## Subthreads in a thread
`Pin.subthread` (0239) marks a reply as a subthread; `PUT /api/pins/:id/subthread {subthread:boolean}` (author/admin, needs a
parent) sets it and `GET` reads `{subthread, hasParent}`. It is read straight off `Pin` by `queryThreadOrder` and is
deliberately not in `PinBaseView` or the whole-pin PUT, so an edit cannot reset it. Nesting rules: `src/lib/thread.ts` +
`queryThreadOrder`; toggle: `SideNoteToggle` on the pin page.

## New User field
Five column lists in `src/server/model/user.ts`; user-editable fields must join `patchableUserProps` or
`PATCH /api/users/me` silently ignores them.

## Authenticated API
- Token: `POST /auth/local {email,password}` (or signup `POST /api/users` with firstName/lastName). Send
  `Authorization: Bearer <jwt>`. Tokens last ~5h; never print them; do not delete token files.
- Edit/delete a pin: author or admin only (`loadModifiable` in `src/app/api/pins/[id]/route.ts`).
- Throwaway accounts: sign up, test, then delete rows by SQL. `scripts/data/e2eAdmin.ts` promotes an e2e account.
- **PUT is a whole-pin write**: GET omits null fields, so round-trip carefully and never send partial bodies.
- Admin tables: `/api/admin/db` CRUD (audited).
- **Force a pin's cache refresh**: `POST /api/admin/pins/expire {ids:[...]}` (admin, `docs/okf/api/pin-expire.md`). Pin pages
  are cached for hours; call it after every update that skipped the pin API (SQL, `/api/admin/db`, side tables), on
  each host written, then reload the page. `expirePins(ids)` in `src/server/jobs/pinApi.ts` does it for jobs.

## Posting pins to prod
Only when asked. Log in as the vertical's curator, check duplicates via `GET /api/pins/search?q=`, validate drafts,
post **one pin at a time** gated on homepage latency (<6s) with a pause between posts, set `parentId` from the
previous pin, record draft-to-id in `posted.json`, mirror work in gitignored `.scrape/prod-batches/`. Read pins
back afterwards. Agents draft JSON only; they get no tokens.

**Creating a chain with `create_pin` (2026-12-15):** a child needs the previous pin's returned id, so create chain members
one call at a time. Two calls in one parallel batch leave the second with no `parentId` (pin 22576 had to be re-parented with
`update_pin {parentId}`). To insert pins mid-chain, create them in order, then re-parent the old next pin. `update_pin`
`tags` replaces the list, so resend every tag; the derived `Thread` tag is added by the server. `create_pin` flags
"thin: One source" or "Short text": add a second source and sourced bullets with `update_pin` (`addReferences`, whole
`longFormSummary`) and never write a claim the cited page does not state. A tracker page (erdosproblems.com) shows only a
"last edited" date: use `dateConfidence: estimated` and say so in the reasoning.
