---
name: admin-login-refresh
description: >-
  Use this skill when an admin API call answers 401, a saved admin token in .scrape has expired (they last
  about 2-5 hours), or before any job step that PUTs through the authenticated admin APIs (event-info
  checkedAt, restaurant content, rubric saves, translations). It signs in from .env.local and refreshes the
  prod and local token files without printing them.
---

# Refresh the admin login

Use the Rust workstation helper from the checkout root. The wrapper reads a single plain or quoted `ADMIN_PASSWORD` assignment from `.env.local` without sourcing the file. Keep the pipe intact. Never run the password reader by itself, put a password in arguments, enable tracing, or print the cookie.

```bash
cargo build --locked --release --manifest-path native/Cargo.toml --bin admin_login
refresh_admin_login() (
  set +x
  case "$1" in
    local) set -- --base http://127.0.0.1:3080 ;;
    prod) set -- --base https://www.chronopin.com --allow-production ;;
    *) return 2 ;;
  esac
  awk '
    /^[[:space:]]*ADMIN_PASSWORD[[:space:]]*=/ {
      sub(/^[^=]*=[[:space:]]*/, "")
      sub(/[[:space:]]*$/, "")
      if (/^".*"$/ || /^\047.*\047$/) $0 = substr($0, 2, length($0)-2)
      else if (/[[:space:]#]/) { invalid = 1; exit 1 }
      secret = $0
      n++
    }
    END { if (!invalid && n == 1 && length(secret)) print secret }
  ' .env.local | native/target/release/admin_login "$@" --email flynni2008@gmail.com
)
refresh_admin_login prod
refresh_admin_login local
```

The helper reads the session cookie from `POST /auth/local` and verifies the admin catalog with `GET /api/admin/db` on that same origin. A successful check replaces `.scrape/admin.token` for production or `.scrape/admin-local.token` for local use with mode 600. Keep both files for reuse and never delete them. If the volume cannot enforce Unix permissions, add `--out FILE` to the helper invocation with a distinct file per environment in a private directory (mode 700) on supported storage. Use the corresponding path for subsequent reads.

## Using the token

```bash
T=$(cat .scrape/admin.token)
curl -s -X PUT -H "Authorization: Bearer $T" -H 'Content-Type: application/json' -d "$BODY" \
  https://www.chronopin.com/api/pins/$ID/event-info
```

## Rules and traps

- **Never print, log or paste a token or the password**, and send the production token only to
  www.chronopin.com. Read it into a variable (`T=$(cat ...)`) and do not `echo` the variable.
- Loops in zsh do not word-split unquoted variables: `set -- $E` leaves `$1` as the whole string. Pass URL and
  token as separate function arguments instead.
- A 401 on a PUT with a token that GETs fine means the token has expired: refresh and retry.
- No `ADMIN_PASSWORD` in `.env.local`, or "sign-in failed": ask the owner; do not guess passwords or create
  accounts.
- If production is unreachable, run `local` only and report production as not saved.

## Full job flow (news run, learned 2026-11-03)

Where the login fits in a 06:00 / 18:00 run (details: `run-news-job`, `daily-news-job`, `docs/okf/scraping/daily-jobs.md`):

1. Read the slot's run note first; an open run is continued, never restarted. Check `localhost:3000` is up
   (`native/target/release/chronopin`, one instance); many steps (PinGang handoff, local readbacks) need it.
2. Refresh the logins (`refresh_admin_login.sh`) before any step that PUTs through admin APIs. A 401 means refresh and
   retry. Never print or delete the token files.
3. Work the lanes in order (maintenance, event info, markets, scores, ads and products), in parallel agents if wanted;
   agents report, the main session writes the run note.
4. Local-only saves are pushed to prod by hand when a tool does not: match the prod pin by `sourceUrl`
   (`/api/admin/db/Pin?sourceUrl=...`; ids usually agree but check), then `PUT /api/pins/:id/<endpoint>` or
   `POST /api/admin/db/<Table>?upsert=1`, then GET to verify. Since 2026-11-03 the factory, model, blurb and
   horoscope tools push by themselves (reconnect `chronopin` in `/mcp` after code changes).
5. Horoscope keys must come from prod's users and charts (`horoscopes_needed` reads them when the run writes to prod).
   To check the result as a user, GET `/api/horoscope/me` on prod with the admin token; do not forge other users' sessions.
6. Write `docs/okf/scraping/news-YYYY-MM-DD-{am,pm}.md`, run `native/target/release/jobs okf:lint --dir docs/okf`, list every open lane,
   then close with `native/target/release/jobs jobs:run --finish <id> --report <file>` only when the whole run is worked or each gap is named.
7. Deploy only when the user asks in words (`deploy-production`); a job run is content maintenance.
