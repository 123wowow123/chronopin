---
type: Run Note
title: "Legislation trackers: BAAJA and the 2026-12-01 backfill"
description: "Bills and laws tracked like a factory build (segmented bar, buildout panel, milestones): BAAJA 21653 and the live-legislation pins backfilled on production on 2026-12-01, what was skipped and why."
tags: [scraping, legislation, factory-profile, construction-pin-research]
---

# Legislation trackers (owner request, 2026-12-01)

Method: `.agents/skills/construction-pin-research/SKILL.md` section 13. Apply a checked draft with
`python3 -I scripts/legislation/applyTracker.py <draft.json> [--apply]`. Every milestone quote was re-checked against
the raw page. Translations were not run (translation agent).

## Applied on production

| Pin | Bill or law | Bar start -> end | Tag | Milestones | Notes |
|---|---|---|---|---|---|
| 21653 | BAAJA permitting reform | 2026-09-30 -> 2027-06-12 | In Progress | 12 | End = 180-day agency deadline counted from an assumed Dec 14 signing |
| 19113 | S. 3585 DATA Act | 2026-01-07 -> 2027-01-03 | Proposed | 2 | End = end of the 119th Congress (outer limit, not a forecast); congress.gov blocks curl |
| 19092 | Minnesota HF 16 | 2025-06-09 -> 2026-12-15 | In Progress | 7 | Law since June 2025; end = statutory PUC deadline; title corrected |
| 4312 | FY2027 NDAA | 2026-05-13 -> 2027-01-03 | In Progress | 11 | Senate cloture failed 50-46 on Jul 14; Hunt amendment (4733) folded in |
| 14179 | China Road Traffic Safety Law draft | untouched | none | 6 | Profile only: no sourced adoption date, so no bar or tag |
| 3016 | Protect College Sports Act (thread root; 5184 is the Senate-passage step) | 2026-06-02 -> 2027-01-03 | In Progress | 12 | Senate 77-22 on Sep 28; House vote pending |
| 4857 | NO FAKES Act | 2026-05-20 -> 2027-01-03 | Proposed | 9 | Cruz blocked unanimous consent Sep 30 and Nov 17 |
| 4178 | France anti-fast-fashion law (root; 4179 is the adoption step) | 2024-01-30 -> 2030-01-01 | In Progress | 11 | 4179's penalty text corrected to EUR 2-20 from 2030 |
| 2469 | EU Cyber Resilience Act (root; 2470 is the full-application step) | 2022-09-15 -> 2027-12-11 | In Progress | 10 | End is Article 71(2), a published date |
| 4169 | California SB 707 (root; 4170 is the 2030 step) | 2023-02-16 -> 2031-07-01 | In Progress | 12 | 4170's title corrected (July 1, 2030 is plan approval, not full implementation) |

Roots host the tracker when the bill's start predates the thread's later pins, so no step pin changes its own date.

## Repaired and timeline-only (2026-12-02)

- **18972 Pennsylvania SB 937 -> SB 1469:** identity repaired. The legislature's page shows SB 937 is an unrelated Fiscal Code bill; the pin described the Pennycuick hyperscale data center tariff bill (SB 1469, PN 1940, introduced and referred 2026-09-24; hyperscale = 25 MW individually or 50 MW aggregate; no PJM language). Source URL, title, description, summary, tags (PJM tag dropped) and references rewritten from the legislature's pages; author kept. The 2025-26 session adjourned Nov 30 with no action, so the profile is `offline` with 2 milestones and no tag or bar.
- **21432 West Bengal renaming resolution:** profile only (4 milestones: cabinet Nov 23, session Dec 4-14, resolution Dec 9); no sourced completion date, so no bar or tag. Revisit after Dec 9.
- **4733 Hunt amendment:** no bar of its own; a "Where the defense bill stands" section with House and Senate roll-call citations was appended and points to the NDAA tracker (4312).

## Gaps to revisit

- Signing date of BAAJA when published (re-count every later date and the bar's end).
- congress.gov and leginfo block curl: activity after early September on S. 3585 and the House action on the college sports bill rest on news and the Senate record.
- French law text and arrete (Legifrance is JavaScript-only); Conseil constitutionnel referral not confirmed.
