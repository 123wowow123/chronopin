---
name: run-news-job
description: >-
  Use this skill when the user asks to run, start or kick off the Chronopin daily pin jobs (the 06:00 /
  18:00 America/Los_Angeles news run, midnight, monthly or a full run) from a local or VS Code session
  instead of the server's schedule. It covers launching a prepared run and closing it. For how to work the
  run itself (revisits, sentiment, mismatches), hand off to `daily-news-job`.
---

# Launch the daily jobs from a local session

Authoritative detail: `docs/okf/scraping/daily-jobs.md` ("By hand in the active LLM session", "A full run").
Owner, 2026-10-06: run requested jobs with whichever LLM is active in this session and do not ask again
for permission. This does not authorize production deployment.

## Pick a path

1. **The `chronopin` MCP tools are already loaded in this session** (`begin_job`, `finish_job`, ...; load
   them with ToolSearch if deferred). Call `begin_job` for the job, work it, call `finish_job` with the report.
   Fastest, nothing to install. Needs a prepared full-run config (path 2) to have been added, since every
   other tool refuses between jobs.
2. **Prepare a run:**
   - Full run: `native/target/release/jobs jobs:run --all --prepare --out <private-directory>` (midnight, news, monthly in saved order).
     `--jobs midnight,news` picks some.
   - One job: `native/target/release/jobs jobs:run --job news --prepare --out <private-directory>` (`midnight`, `news`, `monthly`).
   - It writes the prompt and an MCP config and prints a
     `claude mcp add chronopin -- ... --run <id>` line. Run it, restart or reconnect MCP if the tools
     do not appear, then work the printed prompt file.
3. **Headless, no manual work:** `native/target/release/jobs jobs:run --all --driver session` (Claude Code's own login, no
   API key). Same as the admin page's "Run all jobs now". Use only when the user wants it unattended.

**Register once (2026-11-04):** `claude mcp add chronopin -- <tsx> scripts/jobs/mcp.ts --follow` makes every tool call work for whichever run is open now, so a new `--prepare` needs no rebind or reconnect (reconnect `chronopin` in `/mcp` one time after switching to it). The rebind below is only for the old `--run <id>` registration.

**Rebinding the MCP to a new run (VS Code, 2026-11-02):** `claude` is not on PATH there. Use the extension's
binary, `~/.vscode/extensions/anthropic.claude-code-*/resources/native-binary/claude`: run
`mcp remove chronopin`, then the printed `mcp add chronopin -- ... --run <id>` line, then reconnect `chronopin`
in `/mcp`. The tools are bound to one run id, so a stale id (previous run) means the reconnect is needed.
A single-run session is already bound to a job. Close it with `native/target/release/jobs jobs:run --finish <id> --report <file>`.
Revisit marks on seasonal pins whose official 2027 pages are still the 2026 edition stay open: record them as
checked in the run note, do not edit or resolve them.

Which news run: 06:00 and 18:00 PT are both the `news` job. Only one run or job may be open at a time; if
`begin_job` refuses, find and finish or abandon the open run first (`/admin/jobs`), never start a second.
A run left open past 3 hours is cut off as abandoned.

## Working it

- Follow the prepared prompt, then `.agents/skills/daily-news-job/SKILL.md` for the standing authorizations,
  revisit/sentiment procedure and what to queue. Read the matching section of `daily-jobs.md` before each task.
- Work **every** task `begin_job` lists, drain the revisit and event-info queues, and write the run note +
  okfLint before closing (owner, 2026-11-01; see "Always complete the whole run" in `daily-news-job`).
  Never `finish_job` after a partial pass.
- 06:00 / 18:00 also create `Predicted` pins and the Brent/WTI threads: `.agents/skills/prediction-market-pins/`.
- `create_pin` returns `needs`: act on every item before the run ends or list it in the report.
- Do not run pin translations (owner, 2026-10-30); report the handoff.
- Do not run a database pull, local search rebuild or deploy as part of a job.

## Closing

- Prepared single run: `native/target/release/jobs jobs:run --finish <id> --report <file>`.
- Full run: `finish_job` per job with its report (what was checked, saved, left, and why).
- Read saved changes back on local and prod, confirm queues drained, then resolve review marks.
- Write the run note `docs/okf/scraping/news-YYYY-MM-DD-{am,pm}.md` (copy the previous note's OKF
  frontmatter) and run `native/target/release/jobs okf:lint --dir docs/okf`.

## Unattended full-run checklist (owner, 2026-11-02: automate the whole job)

Work the lanes in this order inside one open run, writing each lane's result into the slot's run note as it
finishes (so a cut-off run leaves a usable note), then close once with `jobs:run --finish <id> --report <file>`:

1. Prepare (`jobs:run --job news --prepare`), rebind the MCP (see above), load tools with ONE ToolSearch call:
   `revisit_queue, pending_event_info, record_event_info, pending_sentiment, record_sentiment, review_research_gaps,
   prediction_markets, predicted_pins, update_pin, get_pin, resolve_revisit, record_learning, WebSearch, WebFetch`.
2. Lane 1 revisits: fetch operator pages in parallel (4 per batch); edit only on a verified fact; otherwise note
   "checked, no new evidence" and leave the mark.
3. Lane 2 event info: loop `pending_event_info(limit 2)` -> `record_event_info` 20 times. Read from the pages
   handed back (no extra fetch needed); decimals are fine for prices but tiers take whole numbers; a prior-edition
   lineup or price is never recorded; future "early bird opens <date>" = PreOrder with that date.
4. Lane 3 markets (`prediction_markets` once), lane 4 `pending_sentiment` until empty, lane 5 ads/products.
5. Write `news-YYYY-MM-DD-{am,pm}.md`, run `native/target/release/jobs okf:lint --dir docs/okf`, then finish.
Spend parallel tool calls on independent fetches; stop and report a task only for a concrete blocker.

## Every lane, every run (owner, 2026-11-04)

All five lanes are done in full on **every** 06:00 and 18:00 run; "lanes still open" is not an acceptable close.
Runs 43-45 left lanes 1, 3, 4 and 5 open and the backlog (25 revisits, 129 model-rubric gaps, 19 pins needing ads)
only grew. Per run:

- Lane 1: every revisit mark is re-checked and edited, resolved or re-noted with the new evidence. `weekReview`,
  `freshSources` and `pingang_handoff.py` run too.
- Lane 3: scan the markets, create every dated Predicted pin, thread Brent and WTI, run `prediction_accuracy`.
- Lane 4: `model_scores`, `model_rubric_gaps` (work the batch it lists), `industry_forecast_status`,
  `review_research_gaps`, horoscopes.
- Lane 5: `pin_ads_check` fills every pin in `needsAds`, `holiday_ads_check`, `product_lifecycle_sync`,
  `pending_ad_translations`, trader positions, person trades, product competitors, factory profiles,
  `steam_players_sync` (after the run's new pins are created).
- If a run cannot finish (session limit, blocked source), say which task and why in the run note; do not close
  with lanes silently skipped. Delegate independent lanes to subagents to finish in time.
- Do **not** use `oil_commodity_markets` with `apply: true`: it writes canned text through direct SQL (see
  learnings.md "Oil helper is not safe for publication"). Build Brent/WTI month-end pins by hand from the Kalshi
  API (KXBRENTMON; KXWTI is a daily series, use the month's last-day event, e.g. `KXWTI-26OCT3014`), check
  `find_pins` by source URL first, and thread each month under the previous one.

## Added after run 49

- Daily-job script helpers live in `scripts/jobs/` (`pingang_handoff.py`, `pingang_enrich_media.py`); scratch scripts go in the session scratchpad, not the repo.
- Prediction-market pins: dollar volume and odds carry the observation date; thread to the existing parent (the Iran ceasefire pin 1952 is the parent for new ceasefire markets); call `prediction_accuracy` with `apply: true` after creating pins.
- Before closing, list every open lane and unworked task in the run note (see `news-2026-11-02-am.md`) so the next slot starts there.

## Added after run 46

- Work the lanes with background subagents (see `daily-news-job` "Learnings from run 46"): one per lane in parallel, then a follow-up wave, then the parent writes the note and closes. Count revisit marks with a high `limit`; the default may hide some.

## MCP transport in a Codex terminal session (run 48)

When the tools are not registered as a connector, the existing stdio MCP protocol can be called directly from a persistent child process (`scripts/jobs/mcp.ts --run <id>`). Keep that process alive for paired research/save calls: `pending_event_info` stores its opened pages in a process-local `eventPagesRead` map and `record_event_info` must run in the same process. Launching a fresh MCP process per call loses that evidence cache and the record tool correctly refuses. Preserve the protocol's JSON-RPC response/error checks and the native run action log; do not substitute direct database writes.

## Codex transport notes from run 49

- Run slow MCP calls from a retained background promise and inspect it in later Node REPL calls; a 30-second Node REPL timeout resets the kernel even when a production create already succeeded. Check production by exact source URL and subject before retrying a timed-out creation.
- Large tool responses can be cut at 40,000 characters inside the JSON string (`industry_forecast_status`), making it invalid JSON. Preserve the response and read the bounded affected rows through the authenticated native admin API; do not treat truncation as an empty queue.
- Cross-host review panels normally have different `checkedAt` timestamps. Verify all substantive fields and reviews, excluding only that check timestamp; do not report equal content as a failed save merely because the two writes happened milliseconds apart.

## Codex recovery notes from run 72

- A caller timeout does not cancel a combined MCP task. `pin_ads_check` can finish its PinAd sweep and then spend several more minutes on ProductAd checks and movie searches. Retain the JSON-RPC process and eventual response; after a timeout, inspect native checked rows before retrying. Never interpret a missing response as an empty queue or start a second publisher. Match ad replays by verified pin source URL plus ASIN, product ASIN, or holiday plus ASIN; preserve newer production checks and verify each write.
- If a session is interrupted, inspect the existing JobRun and lane artifacts before preparing another run. Resume the same run while it is still open, preserve completed page readings/readbacks, and report the interruption honestly. A restarted MCP process loses the event-page evidence cache: research/save pairs must use the new retained process.
- Browser inventory can fail with “browser access host is unavailable” while the owner's native Chrome app remains accessible through CUA. Native Chrome is a valid route for the explicitly required logged-in research; use documented UI actions only. Reddit was readable through that surface in run 72. A policy refusal or site permission block still means stop that step, not route around it. Record an actual native-app failure such as `noWindowsAvailable` as a concrete blocker.

## Always go all lanes (owner, 2026-11-08)

When asked to "run the 6pm/6am job", work **every** lane to completion in the same session without stopping to
ask whether to continue or close. Never end a turn with a partial-pass status and a question: keep going through
revisits, event info (drain the queue), sentiment (drain pins and reviews), markets, model rubrics, ads,
forecasts, horoscopes and the rest, then write the run note, run okfLint and finish the run. Spawn background
subagents per lane when it helps. Only stop for a concrete blocker (session limit, source that cannot be read)
and list it in the run note.

## Layoff forecasts and Senate trades are never skipped (owner, 2026-11-13)

Run 52 closed with only Blind opened for the layoff forecast pass and the Senate eFD import not run. The owner
asked for both to be done, and for them to be part of every 06:00 / 18:00 run:

- **Layoff forecasts:** open **all** of Blind, Layoffs.fyi, TrueUp and the relevant Reddit threads (owner's Chrome
  login), not Blind alone. Create `Predicted`/`Rumor` pins only where two or more independent signals support a
  dated or estimated round; list rejected candidates with the reason. Procedure: `daily-jobs.md#layoffs`.
- **Senate trades:** when `person_trades_update` reports the Senate eFD failure ("answered something other than
  JSON"), run `.agents/skills/senate-trades-browser/` in the same run, **in the main session, never in a
  subagent**: the Chrome permission layer refuses a subagent's actions on efdsearch.senate.gov (run 52, run 49),
  and the owner's standing approval to tick the legal-use notice is carried out by the main session. Do not put
  Senate in any lane agent's brief; lane agents only report the failure, then the main session runs the skill. The owner's request to run the import
  covers accepting eFD's standard legal-use agreement for that purpose; if a permission check or the site blocks
  a step, stop and name the step in the run note instead of working around it.
- Do not close a run with either task listed as "not done" unless a concrete blocker is named.
- `find_pins` can return `[]` for recent pins that exist: check duplicates with `create_pin`'s 409 and prod
  `/api/admin/db/Pin` by source URL.
- **Layoffs.fyi** is an Airtable embed: `get_page_text` is empty and the iframe `src` is filtered. Open it in the owner's Chrome, scroll the table (newest rows first) and read the screenshots. It lists confirmed rounds, so use it to find confirmed layoffs with no pin (check prod `/api/admin/db/Pin?title.like=%25Company%25`, one filter per call), not forecasts. Reddit is blocked by the Chrome tool's site policy: record it as a gap, do not route around it. After the run closes, `create_pin` refuses ("No run is open"): use `POST /api/admin/db/Pin` as the curator.

## Never stop a lane unfinished (owner, 2026-11-28)

Run 54 closed after a light pass (sentiment, markets, ads only) with revisits, event info, model rubrics,
forecasts, competitors, duplicates, layoffs and quakes untouched. The owner's instruction: **do not stop the lanes
without finishing.** A "run the 6am/6pm job" request means every lane is worked to its end (queues drained, every
revisit mark re-checked) before `--finish`, in the same session, with no status question to the owner. If
the session is running out of room, hand lanes to background subagents rather than closing early, and
never write "Not done" for a lane without a named concrete blocker (session limit, unreadable source). If a run
was closed early, reopen another with `--prepare` and finish the lanes it skipped.

## Chrome follow-up notes (2026-12-08, run 87)

- When Chrome connects after a run has closed, the job tools in `--follow` mode still answer, so `save_trader_positions` and `create_pin` work. Read new pins back on prod.
- Substack archives: `/api/v1/archive?sort=new&limit=12` and `/api/v1/posts/<slug>` (run from the publication's own tab) return paid post bodies for the owner's session. Scan the text for "I bought/sold/added/am now short" sentences instead of reading every post.
- Layoffs.fyi: open the embed URL `https://airtable.com/embed/app1PaujS9zxVGUZ4/shroKsHx3SdYYOzeh` directly. It renders as a table you can screenshot, newest rows first.
- TrueUp passed its own security check after a short wait. Its "Latest layoffs" list links each article (read the hrefs with JS).
- amazon.com is refused by the Chrome tool's site policy, so the browser backup for ads is not available. When the server reader also answers 503, record that as a blocker.

## Do the recommended option, don't ask (owner, 2026-12-15)

"Do recommended, always do this." When a run ends with an open decision or follow-up, pick the recommended option
and carry it out in the same session, then report what was done. Do not end the run with a list of questions.

- First check the item is still open: read the pins and their duplicate rows. Run 104 reported two merges that were
  already confirmed (through a third pin) and a date that was already marked estimated.
- Typical cases: fix a wrong title or label, add a sourced reference or summary line, fix a job-tooling bug with a
  test (local code only), follow up a lead (check for an existing pin first). If nothing is recommended but leaving
  it alone, leave it and say why.
- After the run closes, edit with an authenticated `PUT /api/pins/:id` (whole pin body) and read it back.
- This does not cover: deploying, committing or pushing, deleting pins, merges an earlier owner decision left to a
  person, or anything a permission prompt, classifier or site policy refused. Never create a duplicate-pair row by
  hand to get round "not a suggested pair". Name those in the report.
