# Data job migration evidence

The comparison uses revision `6765693`. Rows describe implemented behavior and remaining differences. Each evidence column names a script or Rust module that exercises or implements the behavior. The Mac command `sh .scrape/mac.sh cargo test --offline --locked --bin jobs` ran 253 passing tests and skipped five environment-dependent tests during this review. A portable equivalent from native is `cargo test --offline --locked --bin jobs`. Unit tests do not run the shell fixtures.

Use [test.sh](test.sh) (**Core**) or [test-entertainment.sh](test-entertainment.sh) (**Media**) with a current jobs binary on disposable Docker services only. Named shell fragments below are sourced from those scripts. A fixture verifies only the described path. File replay cannot demonstrate live provider availability, quota handling, full catalog equivalence, remote authorization or a successful production deployment. No production or paid API requests were part of this review.

## Profiles and research

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| people:import | Current GovTrack roles, former members, executive branches, statutory pay, education, enrichment, tenure and enacted laws. Provider adapters support live requests, pagination and archived input. Only offline examples have been tested. Browser research remains separate. | Core role import, test-people.sh and person_history.rs |
| people:apply | Validated profile and child-collection updates with omitted collections preserved. Remote profile snapshots support exact slug filters and validated selection. | Core profile fixtures and test-people.sh |
| people:gap | Append sourced earnings and fill missing education, matching ID and name. | Core gap files |
| people:radar | Append sourced matters, fill missing phase scores and filter hosts. | Core radar files |
| people:link-pins | Match exact profile names to tags on active pins, case insensitive. | Core pin matches |
| people:notes | Normalize and upsert one note per topic and person. | Core coverage notes |
| people:sweep | Assemble dated review files from supplied findings, preserve earlier notes and report ambiguous names. | Core sweep output |
| people:add-assessed | Insert hand-researched contributions with impact evidence. | Core assessed fixtures |
| people:assess | Match contributions by reference or title and apply supplied evidence. Return rejection reasons for unmatched identities or incomplete evidence. | Core impact fixtures |
| people:trades | Import normalized filings, House indexes and reports, Senate searches or archived HTML, and executive disclosures. Live Senate access requires operator acceptance. The tests use saved indexes and layout text. | Core filings and duplicate rows |
| people:campaigns | Aggregate FEC bulk candidate and PAC inputs by cycle with conservative seat matching, or import prepared data. | Core campaign fixtures |
| people:committees | Replace seats from Bioguide matches, classify sectors and names. Unmatched members need review. | Core committee imports |
| people:terms | Current and historical term reconciliation including former seats since 2015. Remote corrections require matching person identity. | Core legislator files and test-people.sh |
| people:oge-transcribed | Save reviewed executive filings and guard against truncated replacements. Remote submission checks unique name matches. | Core transcription and test-people.sh |
| people:netizens | Creator search requires English Wikipedia identity. A file can supply Wikidata matches. | Core creator fixture |
| people:netizen-avatars | Credited images from supported public profiles or local files. Live profile markup unverified. | Core avatar file |
| people:wiki | Compile stored phases and citations and ingest pending person sources with model access. No generated overview when missing. Markdown formatting can differ. | Core wiki output |
| gov:wiki | Rebuild committee and filing pages with stored references. | Core committee and filing selections |
| people:holdings | Merge reviewed holdings and reject stale snapshots. Strategy refresh uses saved responses. | test-people.sh |
| people:autopilot | Merge reviewed profiles by exact name. Local transaction replaces remote writes. | test-people.sh |
| people:full-profiles | Merge curated additions, checking IDs and citations. Requires matching curated identity range. | test-people.sh and people_extra/profiles.rs |
| people:districts | Match state and seat GeoJSON by vintage. Supply WGS84 files, already simplified if desired. | test-people.sh |
| people:ptr-probe | Parse layout-preserving disclosure text. Supply extracted text separately. | test-people.sh and people_extra/ptr.rs |
| traders:seed | Import cached disclosures or a supplied position file. | Core trader fixtures |

## Companies and sentiment

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| companies:marketcap | Read Nasdaq summaries for stale listed entities. Live response changes remain possible. | test-company-data.sh |
| companies:local-names | Resolve local labels for matched entities using saved or provider data. | test-company-data.sh |
| companies:describe | Enrich descriptions with provider or saved data. No live provider validation. | test-company-data.sh |
| companies:logos | Apply matched logo results and track checks. No live provider validation. | test-company-data.sh |
| companies:parents | Wikidata current-parent lookup and explicit assignments. Remote directory lookup skips missing names. | Core manual relationships and test-company-data.sh |
| companies:executives | SEC DEF 14A extraction supports simple tables and reviewed file application. Remote name matching is supported. Complex layouts and detailed pay histories need review. | Core executive fixtures and test-company-data.sh |
| companies:wiki | Compile company facts, leadership, sector and oversight citations from the configured DB. | Core wiki compilation |
| company:hub-draft | Consolidate stored dated pins into a research draft for review. | Core dated pins |
| company:media | Apply reviewed company media batches locally. External media transfer is separate. | test-corporate.sh |
| products:pictures | Wikipedia and optional Google image discovery, export misses and apply reviewed matches. | Core picture file |
| companies:sentiment | Company-ordered model requests, product vocabulary, product-only correction and authenticated needed-row mode. Sending remote updates requires explicit opt-in. | test-sentiment.sh and sentiment/production.rs |
| comments:sentiment | Bounded concurrent model batches with identity and text checks. Model replay verifies behavior offline. | test-sentiment.sh |
| reviews:sentiment | Score pending reviews, preserving matched review identity. Replay and file modes avoid paid calls. | test-sentiment.sh |
| reviews:sentiment:prod | Merge local scores by URL, preserving existing remote scores. Requires explicit remote target and apply. | publish.rs |

## Media, game and storefront jobs

See [provider inputs](ENTERTAINMENT.md). The Media fixtures use stored examples. The controls fixture covers the latest search and streaming changes. Source module references without a shell script indicate narrower checks.

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| players:backfill | Build and apply reviewed Steam plans from linked games, including upcoming demos. Local application with duplicate protection. No SSH. | Media two-pass import |
| merchants:steam | Match linked apps or search exact names, verify type and release year, export merchant payloads. Ambiguous results need review. | Media and test-media-controls.sh |
| games:info | Steam, Wikidata, Metacritic and OpenCritic data, with app lookup, match checks and export. Unmatched titles need review. | Media and test-media-controls.sh |
| games:markets | Polymarket discovery and approved Polymarket or Kalshi references. | Media findings |
| merchants:movies | Fandango title and year search. Additional merchant links via file. | Media findings and entertainment/catalog.rs |
| merchants:prices | USD structured offers and metadata, stock and price-jump guards. No store-specific review or brand refresh. | Media cached HTML |
| media:top-up | Source-page image discovery and credited image files. Minimum-photo and offset controls. Broader gallery selection remains manual. | Media pictures and test-media-controls.sh |
| media:dedupe | Difference hashes, earliest retained image, configurable threshold, soft deletion of redundant links only. Unreadable images go to review. | entertainment/dedupe.rs and test-media-controls.sh |
| media:video-thumbs | Retrieve YouTube stills and generate stored thumbnails. Live video availability unverified. | entertainment/listings.rs |
| media:studio-locations | Use cached company headquarters for unplaced pins. No independent geocoding. | entertainment/catalog.rs |
| media:screen | Jikan anime ratings, episodes, trailers, approved streaming links and adaptation tags. Other providers may require reviewed findings. | Media and test-media-controls.sh |
| media:manga-scores | Exact Jikan manga titles or supplied ratings. | entertainment/catalog.rs comic tests |
| media:videos | YouTube search using explicit trailer titles. Requires quota or saved results. | entertainment/catalog.rs |
| media:twitch | Twitch category match and popular short clip. Requires credentials or saved results. | entertainment/catalog.rs |
| media:alt-videos | Exact-title Dailymotion discovery, supplied Dailymotion or Vimeo findings and selection controls. | test-media-controls.sh selection |
| media:awards | Selected Japanese award tables and reviewed findings. Other award bodies need supplied rows. | Media award file |
| media:score-markets | Kalshi score markets and settlement handling, preserving existing site ratings. | Media market file |
| markets:photo-gaps | Compare current contenders with saved pictures and look up missing names using Wikipedia. Matching still needs review. | test-market-photos.sh |
| markets:contenders | Reviewed Jay-Z, Eurovision and Spotify batches, protecting duplicate links. | Media repeated imports |
| markets:mirror-photos | Prepare picture mappings from known media and existing destination pins. | Media snapshot |

## Model, commodity and price research

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| models:frontier-tag | Rank annual chart points, add missing tags and preserve unrelated tags. | Media chart replay |
| series:attach | Validate EIA, FRED, ORNN or Epoch selections and attach or remove locally. Provider checks require connectivity. | Media removal path |
| trends:discover | RSS scoring, regional deduplication and existing-pin search. File input uses the first region. | Media XML fixture |
| ai:retirements | OpenAI shutdown announcements using last shutdown date. API posting requires explicit target and apply. | Media HTML preview |
| commodities:oil | Kalshi WTI and Brent discovery, proposed pins and settlement updates. Remote publishing untested. | Media JSON preview |
| jobs:prices | Component history merges by model and day. Feed commits are independent. Remote readback untested. | Media repeated RAM import |

## Music

The standalone TypeScript scripts map to these commands by function. [Music inputs](MUSIC.md) lists caches and bundle handling. Live iTunes, MusicBrainz, YouTube and browser research are outside these offline workflows.

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| music:catalog | Validate rankings, merge waves, previews, album and chart findings, overrides and pin mappings. Build a new bundle without changing the bundled web data. | test-music.sh and music/catalog.rs |
| music:drafts | Prepare chart pins with warnings and date confidence for unverifiable results. | test-music.sh |
| music:seed | Match or add local chart pins and export ID mapping. Review before replacing a bundle. | test-music.sh repeated import |
| music:media | Add absent artwork and YouTube links by exact URL. | test-music.sh repeat |
| music:wikis | Validate and link reviewed source pages. Protect ready pages unless rewriting. | test-music.sh repeat |

## Backups and operations

| Command | Ported scope and remaining differences | Evidence |
|---|---|---|
| create:data | Restore trusted seed files with per-file overrides and gzip support. Calendar creation uses configured files or the native calendar flow. No automatic administrator when credentials are absent. | Core and test-seed-paths.sh |
| backup:data | Repeatable-read scoped snapshots, 37 path overrides, gzip translations, private output and incomplete marker. Requires a new destination. Calendar copies retain standard filenames. | test-seed-paths.sh, test-market-photos.sh and test-people.sh |
| backup:tables | Consistent table snapshots and manifest restore. Requires a migrated target and replication-role permission for restore. Generated caches are excluded. | Core export and restore |
| db:refresh | Migrate, then load a supplied seed directory. | Core snapshot |
| init:shebang | Refresh and rebuild search data. External search service availability unverified. | jobs.rs and maintenance.rs |
| db:pull-prod | Local restore of an operator-supplied archive. Requires an explicit replacement confirmation. SSH retrieval, archive rotation and deployment remain separate. | Rust validation tests |
| warm | Explicit target with HTTPS or local origin checks. | Core dry run and invalid origin |
| thumbs:pull | Copy missing public thumbnails and avatars to a configured development store. | Core dry run |
| thumbs:push | Explicit local or Azure destination, dry run by default. Remote writes untested. | Core repeated local transfers |
| thumbs:small | EXIF-aware small JPEG generation, preserving existing outputs. | Core repeated generation |
| thumbs:cards | Card JPEGs including orientation and portrait handling. Rendering can differ from the prior image library. | Core repeated generation |

## Daily tool integrations

| Tool | Ported scope and remaining differences | Evidence |
|---|---|---|
| steam_players_sync | Recent local game links, demo selection and player samples. | test-daily-media.sh |
| product_lifecycle_sync | Local product lifecycle reconciliation. | test-daily-media.sh |
| outcome_photo_status | Odds and Wikipedia lookup with cached replay and existing photo comparison. | test-daily-media.sh |
| save_outcome_photos | Validated image ingestion into configured local storage and database. | test-daily-media.sh |
| prediction_markets | Kalshi and Polymarket discovery, filtering, ranking and grouping across six windows. | test-predictions.sh and daily_predictions/scan.rs |
| prediction_accuracy | Live opening observations and settlement, with historical price reconstruction distinguished from live observations. | test-predictions.sh and daily_predictions.rs |
