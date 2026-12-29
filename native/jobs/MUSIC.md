# Music catalog and chart pins

The Rust jobs executable shares the compressed catalog used by the web player. The five commands below do their work locally and never contact a media provider, production API or SSH host. Catalog and draft generation work without a database. Set DATABASE_URL to a development database for seed, media and wiki operations. Set CHRONOPIN_ROOT to a checkout to locate scripts/music or use `--dir DIR` for cached input files. The commands create new output files. They never edit the bundled player catalog.

## Build the player data

`jobs music:catalog` validates the 589 bundled chart rows, checks uniqueness of chart and pin IDs, and counts previews and videos. `--file FILE` accepts a JSON array or an object with a rankings array. A .gz suffix enables gzip input and output.

- `--waves 4,5,6` appends saved wave4Enriched.json through wave6Enriched.json files in the given order. `--append FILE` adds another reviewed array. Existing IDs win. Imports are opt-in because older waves can contain entries removed during review.
- `--enrich` loads available musicAudioPreviews.json, musicYoutubeMap.json, originAlbum.json, originOverrides.json, stats/output-*.json and stats/browser-findings.json files. It fills missing media, applies artist or song overrides, merges cached album tracks, validates chart weeks and peak positions, and prefers browser findings. Album statistics for superseded matches are excluded.
- `--providers FILE` matches saved provider responses after enrichment. Key the object by chart ID. Each value can contain an iTunes search response under `itunes`, lookup responses under `collections` keyed by collection ID, a MusicBrainz artist response under `musicbrainz`, a `youtubeId` and a URL-to-boolean map under `available`. Missing media and URLs marked false can be filled. Album candidates require matching artist and song names. Previews are ordered by disc and track. No availability requests are made.
- `--patch FILE` applies an object keyed by existing song ID after enrichment. Each value contains the fields to change, such as artworkUrl, audioUrl, youtubeId, releaseDate, sourceUrl or album. Null removes a field. A YouTube ID determines the canonical video URL.
- `--map FILE` replaces **all** catalog pin mappings with the numeric IDs supplied in a single JSON object keyed by chart ID. Use a complete map for the intended database. A limited seed run exports only the selected rows. Duplicate pin IDs are rejected.
- `--out FILE` writes the native rankings and longitude data. `--bundle NEW_DIR` writes music.json.gz plus the generated preview and YouTube maps. Rankings are ordered by descending year, then region, country and rank. Review a new bundle before replacing native/src/extra/music.json.gz and rebuilding the web binary.

A song requires id, artist, title, chartName, country, continent, year, rank, genres, summary, HTTPS sourceUrl and ISO releaseDate. Include countryCode, countryFlag and chartAuthority for display. Use [the offline fixture](test-music.sh) for sample JSON.

## Preview and save local pins

`music:drafts`, `music:seed`, `music:media` and `music:wikis` accept `--file FILE`, `--dir DIR`, `--ids ID,ID` and `--limit N`. Selection precedes the limit and follows chart ID order. Claims marked unverifiable by musicAuditVerdicts.json carry a warning, an estimated date and a lower reference confidence. The CLI retains the archived warning list as a fallback.

- `jobs music:drafts --out drafts.json` exports a MusicDesk review batch. The document includes chart IDs, escaped summaries, tags, references and media. No API requests are made.
- `jobs music:seed [--user-id ID] [--apply] [--out mapping.json]` matches live pins by owner and exact chart title, including year and ranking or an unverified label. Conflicting sources and ambiguous matches stop the batch. The default owner is the active MusicDesk account. Apply creates missing pins, artists, tags, references, source links and media in one transaction. No archived production IDs are used to select local pins.
- `jobs music:media [--user-id ID] [--apply] [--out mapping.json]` appends missing artwork links and YouTube embeds by exact URL on matched pins. It leaves existing attachments in place.
- `jobs music:wikis [--user-id ID] [--wikis FILE] [--apply] [--rewrite]` validates saved source pages from musicWikis.json or the supplied file. Apply links matching chart citations and writes each source once. Existing ready pages are preserved unless rewrite is requested.

Without `--apply` the three database jobs preview changes. The wiki preview counts matching sources, including those already saved. The mapping output is created before transaction commit, so discard it if the command fails.

## Coverage and limitations

These jobs consolidate the standalone wave, append, lookup-cache, catalog correction, seed, map, media and wiki scripts. The old hard-coded regional batches can be supplied as reviewed JSON. No live iTunes, MusicBrainz or YouTube search, automatic media repair, production pin replacement or remote publishing is included. Drafts need review before reuse. The executable does not generate TypeScript.

Run `cargo test --locked --manifest-path native/Cargo.toml --bin jobs music::` for catalog checks. [test.sh](test.sh) sources the offline music fixture against its isolated PostgreSQL instance.
