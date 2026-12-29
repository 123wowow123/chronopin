# Rust rollout client

The rollout binary is a workstation tool. It is excluded from the runtime image. Its four commands replace the package scripts for image rollouts, VM builds and indexing. This branch has no assigned production target. Do not point the template at an existing deployment without first checking the proxy, database, secrets, Docker project and persistent storage.

## Preview

Run from a clean checkout. This example builds the local Rust command and prints the planned Docker operations without connecting to a target.

~~~sh
cargo build --locked --manifest-path native/Cargo.toml --bin rollout
native/target/debug/rollout deploy:image --context staging \
  --image "registry.example.org/chronopin:$(git rev-parse HEAD)" --pin 42
~~~

| Command | Operation |
| --- | --- |
| deploy, deploy:image | Pull the web and tools image, run numbered migrations, bring up and probe the standby, then replace and probe the primary. Stop the standby only after the homepage, timeline and selected pin respond. |
| deploy:vm | Same sequence using a target-side image build. Disabled unless a VM build was separately authorized. |
| deploy:faiss | Pull the service image, start it on its existing volume, read the health payload, and run the Rust search indexer only if an index is empty. |

## Target configuration

The [Compose template](rollout.yaml) assumes an existing network, a persistent search volume, and a reverse proxy that routes to app on port 3080 with automatic failover to app-next on the same port. The Rust service serves its own assets. No static volume synchronization, cache restart or proxy reload is needed. The client makes no changes to proxy configuration.

Supply a trusted Docker context and a private service environment file containing the database, cache, site, session, search and login settings. Configure APP_IMAGE, FAISS_IMAGE, CHRONOPIN_SERVICE_ENV, CHRONOPIN_SERVICE_NETWORK and CHRONOPIN_INDEX_VOLUME for the template. The command overrides the image being rolled out for that invocation. Keep the approved image tags in the operator environment for subsequent maintenance. Use --file to supply an equivalent trusted Compose manifest with the same service names and health checks. Both web services must have health checks.

The CLI requires an explicit --apply, a clean checkout of the pushed revision, a full commit tag, and DEPLOY_CONFIRMED=1. A VM build additionally requires DEPLOY_ON_VM=1. Set these only when the owner has authorized that specific operation. Offline mode always refuses an applied rollout. The remote lock is a dedicated internal Docker network. An interrupted invocation may leave the lock behind. Confirm no rollout is active before recovering it.

Unit tests use a recording command runner, including failure injection at every web rollout step. The template can be checked locally with Compose configuration validation. No registry push, VM build, migration against a live service or production cutover is part of these checks.
