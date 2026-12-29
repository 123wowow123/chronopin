# Calendar and discovery jobs

The jobs binary accepts these commands directly. Use `CHRONOPIN_ROOT` to select the repository. File jobs run without PostgreSQL. A catalog or icon rebuild replaces its destination via an atomic rename. Run `--dry-run` first to validate inputs without changing the catalog.

## File jobs

- `jobs specialty-days:build [--date MM-DD] [--fixtures DIR] [--out FILE] [--dry-run]` reads Checkiday observances for leap year 2028 and the US section of Wikipedia's food days list. It keeps only fixed dates. Fixtures are `food-days.txt` and `checkiday-MM-DD.html`.
- `jobs on-this-day:build` takes the same flags and uses Wikimedia's `selected-MM-DD.json` followed by `events-MM-DD.json` when needed. A date update preserves other entries in the output file. A full build visits 366 dates. Without fixtures, both builders contact their public sources and pause between requests.
- `jobs specialty-days:translate` translates calendar names. `jobs specialty-days:traditions-generate` proposes common customs for uncovered days. `jobs specialty-days:traditions` translates those customs. Each supports `--catalog DIR`, `--limit N`, `--dry-run`, `--export FILE` and `--apply FILE`. Translation supports `--locale de,es`. Default data lives under `src/server/data`. A direct model run requires `ANTHROPIC_API_KEY` and uses the jobs model configured via `JOBS_MODEL`. Review exports before applying. Translation input maps locale codes to objects of English name and translated label. Generation input is an array of objects with a day string and a customs array. Unknown names are ignored. Empty custom lists stay eligible for future review.
- `jobs favicon:build [--out DIR] [--dry-run]` rasterizes the three-pin mark into 16, 32 and 48 pixel favicon frames, a touch icon, maskable and regular app icons, an alpha badge and `icons/email-logo.png`. The default output directory is `public`. The Rust server also serves the vector mark at `/favicon.ico`. Color and position come from the embedded logo. The rasterizer models the current pin curve and needs updating if that shape changes.

## Discovery jobs

Use `DATABASE_URL` for the same deployment as `--base`. The default base is the loopback application on port 3000. Discovery jobs create pins through authenticated HTTP when run without `--dry-run`. Set `CURATOR_EMAIL` and `CURATOR_PASSWORD` only when writing. Use `--dry-run --fixtures DIR` and `CHRONOPIN_OFFLINE=1` to test against local data. An explicit `--out FILE` exports proposed changes even on a dry run.

`jobs astronomy:eclipses --decades 2021,2031,2041 --from 2027-01-01 --limit 60 --dry-run` reads NASA decade and path tables. If a path table lacks the point of greatest eclipse, the job uses the century catalog coordinates and converts the predicted dynamical time to universal time using its delta-T. The optional location label comes from Nominatim. Use `--refresh` to update existing pins only when their source matches the NASA path URL. Other eclipses on that date take precedence. Fixtures are `decade-YYYY.html`, `path-YYYY-MM-DD.html`, optional `place-YYYY-MM-DD.json` and fallback `catalog-2001.html` for this century.
