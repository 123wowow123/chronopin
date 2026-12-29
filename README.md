# Chronopin

This branch builds the Chronopin web service, jobs CLI and workstation tools in Rust. Axum serves server-rendered HTML, CSS and browser JavaScript. PostgreSQL with PostGIS stores the data. Redis is optional for caching. The checkout contains no Node.js build, package manager or server.

**Migration in progress.** Use this branch with disposable development data. See the [verification report](native/VERIFICATION.md) for test results and outstanding differences. See [API coverage](native/COVERAGE.md), [pages](native/PAGES.md), and [command coverage](native/jobs/INVENTORY.md) before evaluating a workflow. Git revision `6765693` preserves the original implementation. The comparison worktree on `perf/rust-native` holds both implementations.

## Run locally

Follow the [local setup](native/README.md) to run the stack. From the checkout root with Docker running, `make test` builds and tests the Rust executables using disposable services. Run `make image` to build and inspect the application image. Run `make smoke` to start the image on an internal Docker network with an empty database and Redis. Run `make benchmark` to measure the [timeline workload](native/bench/README.md) against that image with synthetic data. Both commands clean up their disposable services.

The [Apple login guide](native/README.md#sign-in-with-apple) lists the four credentials and required return URL. The sign-in button stays hidden until configured. The alert worker is opt-in.

The [rollout tool](native/ROLLOUT.md) defaults to a preview. No deployment target is configured on this branch.

## Operations

Use `native/target/release/jobs` from the checkout root. Bash and Zsh also have a built-in named `jobs`, so use the full executable path in shell commands. See the [workstation tools](native/OPERATORS.md), [daily reviews](native/jobs/DAILY.md), and [command map](native/jobs/COMMANDS.tsv). Historical production notes and deployment restrictions still apply to their original environment.
