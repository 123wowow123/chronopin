# Rust rollout client

The rollout binary is a workstation tool. It is excluded from the runtime image. Its four commands replace the package scripts for image rollouts, VM builds and indexing. The public template has no assigned production target. Do not point the template at an existing deployment without first checking the proxy, database, secrets, Docker project and persistent storage.

## Preview

Run from a clean checkout. This example builds the local Rust command and prints the planned Docker operations without connecting to a target.

~~~sh
cargo build --locked --manifest-path native/Cargo.toml --bin rollout
native/target/debug/rollout deploy:image --context staging \
  --image "registry.example.org/chronopin:$(git rev-parse HEAD)" --pin 42 --proxy https://staging.example.org
~~~

| Command | Operation |
| --- | --- |
| deploy, deploy:image | Pull the image, check its revision, run migrations, probe standby, then replace and probe the primary. Keep standby until two consecutive public requests reach the expected primary release and return the selected pin. |
| deploy:vm | Same sequence using a target-side image build. Disabled unless a VM build was separately authorized. |
| deploy:faiss | Pull the service image, start it on its existing volume, read the health payload, and run the Rust search indexer only if an index is empty. |

## Target configuration

The [Compose template](rollout.yaml) assumes an existing network, a persistent search volume, and a reverse proxy that routes to app on port 3080 with automatic failover to app-next on the same port. The Rust service serves its own assets. No static volume synchronization, cache restart or proxy reload is needed. The client makes no changes to proxy configuration.

Supply a trusted Docker context and a private service environment file containing the database, cache, site, session, search and login settings. Configure APP_IMAGE, FAISS_IMAGE, CHRONOPIN_SERVICE_ENV, CHRONOPIN_SERVICE_NETWORK and CHRONOPIN_INDEX_VOLUME for the template. The command overrides the image being rolled out for that invocation. Keep the approved image tags in the operator environment for subsequent maintenance. Use --file to supply an equivalent trusted Compose manifest with the same service names and health checks. Both web services must have health checks.

The CLI requires an explicit --apply, a clean checkout of the pushed revision, a full commit tag, and DEPLOY_CONFIRMED=1. A VM build additionally requires DEPLOY_ON_VM=1. Set these only when the owner has authorized that specific operation. Offline mode always refuses an applied rollout. The remote lock is a dedicated internal Docker network. An interrupted invocation may leave the lock behind. Confirm no rollout is active before recovering it.

## Release identity and proxy checks

Use `make image` from a clean checkout of the release commit. External builds must pass `--build-arg CHRONOPIN_REVISION=<full-commit>` to Docker. For a source archive, set `CHRONOPIN_REVISION` to the exact archived SHA before invoking Make. A local image with no revision can be used for development. Web rollout checks the image's `/srv/revision` before migrations and fails closed if the file is missing or disagrees with the requested tag. Build metadata identifies a release and does not establish artifact provenance.

Supply `--proxy` with the canonical public HTTPS origin for the target environment. Only web rollouts with `--apply` require it. Use a stable public sample pin that the workstation can read anonymously. Keep `CHRONOPIN_SLOT=primary` on app and `CHRONOPIN_SLOT=standby` on app-next. Configure the proxy to relay `rollout_check` query parameters and the `X-Chronopin-Release` response header unchanged.

After container checks, the client opens fresh HTTPS connections to the public pin API. Each request includes a random challenge. The response must be HTTP 200 with the expected numeric pin ID and the marker computed from the compiled revision, primary slot and that challenge. Redirects, stale responses, bodies larger than 8 MiB, standby responses and missing headers fail the check. The client tries up to six times with two seconds between attempts and an eight-second request deadline. Two consecutive successes permit stopping standby.

On failure the command exits with an error and leaves standby running. No rollback is attempted. Inspect proxy routing, build identity, certificate trust and sample availability before any separately authorized recovery. The check covers the selected origin and pin from the operator's network.

## Shutdown

On SIGTERM or Ctrl-C the web server stops accepting requests and ends live SSE streams so clients can reconnect. Existing HTTP requests get up to 15 seconds to finish. A stalled request past that deadline causes a logged timeout and nonzero exit. The runtime waits at most one additional second for blocking tasks. Both Compose manifests allow 25 seconds before forced termination. Set a comparable grace period on other supervisors. Background jobs should tolerate interruption.

## Local checks

~~~sh
cargo test --locked --manifest-path native/Cargo.toml --bin rollout
cargo test --locked --manifest-path native/Cargo.toml --bin chronopin shutdown::
~~~

The tests inject failures into the rollout sequence and use a loopback HTTP fixture for response verification. Applied rollouts always use HTTPS. The shutdown tests cover idle streams, late subscribers, early errors and blocked connections. No production target, credentials or Docker context is required.
