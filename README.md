# Chronopin

This branch builds the Chronopin web service and jobs CLI in Rust. Axum serves server-rendered HTML, CSS and browser JavaScript. PostgreSQL with PostGIS stores the data. Redis is optional for caching. The checkout contains no Node.js build, package manager or server.

**Migration in progress.** Use this branch with disposable development data. See [API coverage](native/COVERAGE.md), [pages](native/PAGES.md), and [command coverage](native/jobs/INVENTORY.md) before evaluating a workflow. Git revision `6765693` preserves the original implementation. The comparison worktree on `perf/rust-native` holds both implementations.

## Run locally

Follow the [local setup](native/README.md) to run the stack. From the checkout root with Docker running, `make test` builds and tests both Rust binaries using disposable services. Run `make image` to build and inspect the application image. Run `make benchmark` after the tests to measure timeline reads with synthetic data.

No deployment is configured on this branch.
