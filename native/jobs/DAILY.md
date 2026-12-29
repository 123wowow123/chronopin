# Daily reviews and scheduling

The Rust jobs executable serves the [89 daily tools](../src/bin/jobs/daily/tool_names.txt). A full session also exposes the controls to start and finish one review at a time. The manifest test checks the names and schema keys. The [PostGIS test](test-daily.sh) calls the tools through line-delimited JSON-RPC, compares persisted records with synthetic evidence, and checks error results. The [HTTP test](../tests/daily/pins.rs) uses a disposable web service and a local relay to check curator ownership.

## Operation

Run the following commands from the application root with the jobs executable on PATH. A dry run reads the database and returns unclaimed slots. Preparation creates a run record and private instruction files for a manual session.

~~~sh
native/target/release/jobs jobs:tick --dry-run
native/target/release/jobs jobs:tick --dry-run --at 2026-12-29T14:30:00Z
native/target/release/jobs jobs:run --job news --prepare --out /path/to/private-directory
native/target/release/jobs jobs:mcp --run 123
native/target/release/jobs jobs:run --finish 123 --report /path/to/report.md
~~~

The schedule is disabled by default. To run it, enable the selected jobs in site administration and invoke jobs:tick once per minute with an external scheduler. Local date and weekday restrictions follow the configured time zone. The catch-up interval is two hours for daily work and 24 hours for weekly and monthly work. Duplicate slots and overlapping jobs are blocked in PostgreSQL. A dry run with a simulated date never opens a job.

Set DATABASE_URL and CHRONOPIN_ROOT for the intended installation. Set CHRONOPIN_JOBS_ORIGIN to the HTTP loopback or HTTPS origin serving **the same database**. API operations use CHRONOPIN_ADMIN_TOKEN. Use a private environment or secret store. A command running with that token has administrator privileges. The job runner supports the Anthropic API or an operator-installed session driver. Both can incur costs and share supplied evidence with an external service. See [the CLI guide](README.md) for driver configuration. Set CHRONOPIN_OFFLINE=1 for local data tests.

## What each group does

| Area | Behavior |
| --- | --- |
| Editorial | Searches and ranks pins, schedules revisits, merges references and media by URL or ID, checks curator names, enforces run limits and records actions. Pin writes call the web service. A duplicate decision updates the local verdict and status together, with the shared thread and link merge on confirmation. |
| Catalog | Reads product shelves, reviews, model and factory gaps, sales and competitors. Validates submitted records with shared web validators, merges researched reviews by URL and protects manually supplied rubrics. |
| Events and external pages | Extracts readable HTML, validates image size and duplicate fingerprints, and checks pin media and source links. Event submissions must correspond to pages handed out in the current process for the active run. The event reader prioritizes structured markup. |
| Forecasts | Reads market candidates, current odds, price history, stale dates, thread candidates, sales and industry panels. Candidate and forecast writes target the configured database. Outlook, weekly predictions and ticker alerts use authenticated HTTP. |
| Other maintenance | Ad copy, Steam counts, horoscope readings, industry feeds, company sentiment, and filings use the shared jobs modules. Refer to [advertising](PARITY-ADS.md) and [data jobs](PARITY-DATA.md) for provider and publishing details. |

## Offline inputs

| Variable | Input |
| --- | --- |
| CHRONOPIN_PREDICTIONS_FILE | Recorded odds keyed by market URL, listings, and historical prices |
| CHRONOPIN_CHART_FILE | Model chart with points and optional unscored models |
| CHRONOPIN_TRENDS_FILE | RSS feed for the selected market |
| CHRONOPIN_OIL_FILE | Recorded market list |
| CHRONOPIN_EVENTS_DIR | Public page snapshots named event-PIN-INDEX.html |
| CHRONOPIN_STORM_DIR | NASA storm feed saved as storms.json |
| CHRONOPIN_THUMBS_DIR | Existing local thumbnail directory |

## Operational differences

Direct local writes and remote publishing are separate. A session does not deploy code, push a branch, publish every local edit to another database, or automatically run unrelated remote maintenance. An API write and a local audit entry cannot share one database transaction. Reconcile successful API saves if the runner loses its connection before logging the result.

An offline health scan explicitly reports that it skipped network probes. A successful HTTP response alone cannot confirm playback, account restrictions or regional availability. Region coverage uses stored venue data and UTC dates. Model coverage is limited to the supplied chart. The thread queue returns the best local release or subject match. A human should check candidates and attribution before publication.
