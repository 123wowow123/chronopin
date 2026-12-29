# Reframe one pin picture

`recenter` is a workstation tool. Run it from the checkout root. It needs no application server, database or Azure login for local previews. It uses the production Chronopin HTTPS API only in pin mode. The commands below use explicit example IDs and a box in pixels. Replace all three with your own values.

## Preview a local image

```sh
CHRONOPIN_OFFLINE=1 cargo run --locked --offline --manifest-path native/Cargo.toml --bin recenter -- \
  --input /path/to/picture.jpg --box 0,150,1200,480 --out preview.webp
```

Cargo's offline mode requires dependencies in the local cache. The tool accepts still PNG, JPEG and WebP inputs up to 32 MiB, 16,000 pixels per side and 40 megapixels. It applies the image orientation before cropping. Use left, top, width and height in displayed pixels from the top left. The crop must fit completely within the picture. Output is lossless WebP at the cropped dimensions. Existing files are never overwritten. Local input cannot be published.

## Preview a stored picture

```sh
cargo run --locked --manifest-path native/Cargo.toml --bin recenter -- \
  --pin 17588 --medium 26600 --box 0,150,1200,480 --out pin-preview.webp
```

This step uses public reads only and requires no credentials. The selected medium must be a picture attached to the requested pin. Relative thumbnail names resolve inside the Chronopin Azure thumb container. Absolute thumbnail URLs must start with `https://chronopin.blob.core.windows.net/thumb/` or `https://img.chronopin.com/thumb/`. Redirects, path traversal, embedded credentials, queries and fragments are refused. Outside source and attribution links are never fetched.

Open and inspect the preview. Keep faces, important text and the subject's edges visible. For a typical card, aim for at least 700 pixels wide and an aspect ratio between 4:3 and 2.5:1. Leave posters and infographics whole if cropping would discard important information.

The preview prints both a file checksum and a separate **`--expect` value**. The latter binds the reviewed crop to the pin and medium, stored metadata, downloaded picture and output bytes. Record that value. A different box, changed credit, replacement image or changed encoder output requires a new preview.

## Apply a reviewed crop

This action writes to the production Azure account and updates the live pin. Use only with authorization. Set `AZURE_STORAGE_ACCOUNT=chronopin` and supply the storage account key as `AZURE_STORAGE_ACCESS_KEY` through your secure environment. Supply an admin bearer token through `CHRONOPIN_ADMIN_TOKEN` or `--token-file PATH`. With neither, the tool reads `.scrape/admin.token` relative to the working directory. Keep credentials out of commands and version control. Azure CLI login alone does not supply these credentials.

With `REVIEW_HASH` set to the reviewed preview's `--expect` value, run the same pin, medium and box without `--out`.

```sh
cargo run --locked --manifest-path native/Cargo.toml --bin recenter -- \
  --pin 17588 --medium 26600 --box 0,150,1200,480 --apply --expect "$REVIEW_HASH"
```

The tool rejects a stale preview, conflicting admin metadata and media attached to multiple active pins. It creates an immutable, content-addressed WebP under the same folder and verifies its bytes through storage and public readback. A matching prior upload can be reused. It checks the old image and metadata again, then conditionally updates the same Medium row using the prior field values. The patch preserves credits and attachment order. An original URL changes only if it exactly matches the downloaded stored thumbnail URL. External originals and their dimensions stay intact. The tool requests cache expiration and verifies the public pin afterward.

Storage and API updates are separate operations. A failed conditional update can leave an unused blob. If an error occurs after the update, inspect the live pin before retrying. The old object is retained. Keep the original metadata for a manual reversal. This utility does not regenerate derivative sizes. Follow the normal prepared-image workflow separately where needed.

## Offline tests

```sh
cargo test --locked --offline --manifest-path native/Cargo.toml --bin recenter
```

The tests use generated pixels and an in-memory object store. They cover crop bounds and orientation-independent pixel positions, credit and original preservation, stale revisions, URL restrictions, write gating and immutable upload conflicts. No cloud credentials are required.
