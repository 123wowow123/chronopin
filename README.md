# Chronopin

This branch builds the Chronopin web service, jobs CLI and workstation tools in Rust. Axum serves server-rendered HTML, CSS and browser JavaScript. PostgreSQL with PostGIS stores the data. Redis is optional for caching. The checkout contains no Node.js build, package manager or server.

The default branch, `perf/rust-only`, serves production. The previous Node.js implementation is preserved on `archive/node-2026-12-30`. Use disposable databases for development. See [API coverage](native/COVERAGE.md), [pages](native/PAGES.md), [jobs](native/jobs/INVENTORY.md) and [historical migration results](native/VERIFICATION.md).

## Run locally

Follow the [local setup](native/README.md) to run the stack. From the repository root with Docker running, use `make test` for the service and jobs suites. Then use `make image` to build the release candidate and `make browser` for the image smoke test and desktop and mobile browser checks. The browser suite requires a host Rust toolchain, OpenSSL and Chrome. It provisions disposable accounts, data and media automatically.

Run `make benchmark-mixed` for [signed-in and anonymous traffic](native/bench/MIXED.md), or `make benchmark` for [sparse timelines up to ten million pins](native/bench/README.md).

The [Apple login guide](native/README.md#sign-in-with-apple) lists the four credentials and required return URL. The sign-in button stays hidden until configured. The alert worker is opt-in.

## Release checks

Open a pull request against `perf/rust-only` and keep it up to date with the base branch. The [Rust workflow](.github/workflows/rust.yml) runs two required GitHub Actions checks in parallel.

- **Rust services and jobs** tests the Rust executables, migrations, database workflows and job suites.
- **Rust image and browser parity** builds the release image, checks its revision and runs the browser suite.

After a merge, both checks run again on the production commit. Only the publish job can write packages. It verifies the tested image ID and embedded revision before pushing the commit tag. Production deployment requires a separate explicit request and the private release configuration. The [rollout client](native/ROLLOUT.md) in this checkout defaults to a preview.

## Operations

Use `native/target/release/jobs` from the checkout root. Bash and Zsh also have a built-in named `jobs`, so use the full executable path in shell commands. See the [workstation tools](native/OPERATORS.md), [daily reviews](native/jobs/DAILY.md), and [command map](native/jobs/COMMANDS.tsv). Historical production notes and deployment restrictions still apply to their original environment.
