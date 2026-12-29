---
name: pin-image-framing
description: >-
  Use this skill when a pin picture is badly centred or framed: the subject is squeezed against an edge, mostly empty
  sky/floor/wall, heads or boats cut off on the card, or the owner says an image is "not centered". Also check this
  before saving a new pin picture.
---

# Centring pin pictures

## How pictures are shown
- Pin page: whole picture, full width, not cropped. A badly framed source looks badly framed here.
- Timeline card: `object-cover` from the centre, at most 260px tall. Top and bottom are cut equally, so a subject
  low or high in the frame gets cut off.
- Landing tiles and mosaics: centre crop, roughly 4:3. The sides are cut too.

So the subject belongs in the middle of the stored file.

## Fix
1. Download the picture (`thumbName`) and **look at it**. Note the pixel box the subject fills.
2. Choose a crop that puts the subject's centre near the picture's centre. Keep it at least 700px wide and between
   about 4:3 and 2.5:1. Do not cut text, faces, mast tops or the edges of the subject.
3. Preview and inspect the crop before any authorized upload. See the [Rust crop guide](../../../native/RECENTER.md) for Azure configuration and freshness checks.

~~~sh
native/target/release/recenter --pin ID --medium MEDIUM_ID --box left,top,width,height --out .scrape/preview.webp
native/target/release/recenter --pin ID --medium MEDIUM_ID --box left,top,width,height --apply --expect "$REVIEW_HASH"
~~~

It uploads a new blob (the old one is kept, so the change can be undone by patching the old `thumbName` back),
patches the same `Medium` row so order and credit stay, expires the pin and reads it back.

4. For a picture at the container root or in a prepared folder, also run
   `native/target/release/jobs images:prepared --prefix <root|folder/>` (see `pin-media-azure`).

## When not to crop
- No crop can centre the subject without cutting it: find a better picture instead (`pin-media-azure`).
- Posters, charts, logos and infographics: leave them whole.
