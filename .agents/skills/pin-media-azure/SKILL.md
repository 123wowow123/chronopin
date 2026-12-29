---
name: pin-media-azure
description: >-
  Use this skill when sourcing, downloading, uploading or swapping pictures and media for Chronopin pins.
  Covers Azure Blob storage, credits, fallback sources when a site blocks downloads, and verifying public blobs.
---

# Pin media storage

## Rules
- Production pin images go in **Cloudflare R2** (`chronopin-thumb` bucket under `thumb/`, served at `https://img.chronopin.com/thumb/...`; local dev still uses Azurite). Server uploads via `src/server/azureBlob.ts` and the upload scripts (`scripts/restaurants/uploadDishPhotos.ts`, `uploadSpecialPhotos.ts`, `uploadPinPhotos.ts`, `native/target/release/jobs images:prepared --prod`) use R2 automatically when `R2_*` is set in `.env.local` / `env.prod.list`. Never add pin photos or generated thumbnails to Git. Keep public URLs, source URLs, credits and metadata in the repo. UI icons and logos may stay in Git.
- Use ignored temp files while sourcing/uploading. **Verify the public blob downloads** (plain curl) before
  removing a local file or switching a live pin reference.
- Credit the source page, photographer or operator, and keep captions accurate. `Medium` stores attribution in
  `authorName` / `authorUrl`; `credit` / `creditUrl` are ignored by the native model. New-image thumbnail
  processing may clear attribution during `addThumb()`: verify the native readback, and when necessary patch
  only those two fields through the authenticated audited `/api/admin/db/Medium?id=...` API. Read them back
  on the pin, then round-trip the pin through its native API to refresh its page and feed.
- Never skip a picture over unclear licensing: credit and store it. Don't restrict to Wikimedia Commons; try the
  brand newsroom or press kit first.
- **Media need not come from Wikimedia Commons** (owner instruction, 2026-10-30). A scrape of a Wikipedia source
  returns only that page's Commons images, which are often off-subject (a different SKU, a Xeon, a facility, a
  diagram, a video screenshot). Treat them as the last resort: look first for the maker's newsroom or press kit
  release for the exact product or event (Intel's scene7 images, for example), then review and launch coverage,
  and only then Commons. Replace a stand-in that does not show the subject, and credit whichever source is used.
- The picture must match the title: look at it, and refuse one whose words, version number, team, person or year
  belong to a sibling or earlier event (owner, 2026-11-25; see `prediction-market-pins`, "Pictures must match").
- Aim for three media per scraped pin. No picture twice (CDN size suffixes + difference hash dedupe).
- Age-gated YouTube videos are refused; a second video can come from Dailymotion/Vimeo.

## When a site blocks the download (403, Cloudflare, magazine CDNs)
Don't hold the pin or settle for an off-subject stand-in. Search Google Images, Booking.com, Tripadvisor,
Expedia and Trip.com galleries, travel/design press and blogs. Confirm the file downloads with plain curl and
actually shows the property. An unreadable Amazon listing can be read in Chrome.

## Galleries
Check official galleries and linked photo pages, including restaurant sites. Add verified relevant photos to the
pin details and use a representative one on the landing card. Distinguish venue photos from collaboration or
other-branch photos. Record inaccessible galleries and remaining gaps in the research notes.

## Source link is a PDF (fact sheets, site information sheets)
Check the `sourceUrl` before concluding a pin has no media: Meta's data-center pages
(`datacenters.atmeta.com/asset/<site>/`) are PDFs, so scraping HTML finds nothing. `curl -sL` it, confirm it starts
with `%PDF`, then `pdfimages -list` and `pdfimages -all file.pdf out/p` (poppler) and view the candidates. Drop
logos, icons and soft masks (the `smask` rows); keep real photos, rotating any that are sideways. Credit "<operator>
site information sheet" with the PDF as `authorUrl`. Template: `scripts/construction/meta-los-lunas-media-2026-10-31.mjs`
(Azure upload, PUT with media, restore credits, expire, readback).

## Paper pins: the first page of the paper is the picture (Ian, 2026-12-15, AI-proofs thread 22574-22582)
For a pin about a paper or proof (arXiv, Nature, a lab's proof PDF) with no better photo, render page 1 and use it.
1. `curl -sL -A "Mozilla/5.0"` the PDF into the scratchpad (never Git); confirm it starts with `%PDF`. Nature open-access
   `https://www.nature.com/articles/<id>.pdf` and `https://arxiv.org/pdf/<id>` download fine; lab blogs link their PDFs
   in the page HTML (OpenAI: `grep -o 'https://cdn.openai.com/pdf/[^"]*.pdf'`).
2. `pdftoppm -r 110 -f 1 -l 1 -png file.pdf out`, then `Read` the PNG: the title and abstract must match the pin.
3. Upload and PUT with a copy of `.scrape/ai-proofs-paper-pages-2026-12-15.mjs` (derived from the Meta Los Lunas
   template: Azure upload to `thumb/ai-proofs/<id>-paper-<hash>.png`, hash verify, whole-pin PUT with the new medium
   appended, `authorName` = "<paper>, first page", `authorUrl` = the paper, PATCH to restore credits if dropped, expire,
   readback). It is append-only, so a pin keeps its blog image. Pause 15 s between pins; dry run first.
4. Blog-only announcements (DeepMind IMO 2024, AlphaEvolve) and tracker pages (erdosproblems.com) have no paper page:
   keep their og:image or record the gap.
Read back after: parent, tags, references, every media URL 200 and the credit shown.

## After uploading
Read the pin back, confirm each media URL loads, and note undownloadable images (the apply script drops them).

## Pin, restaurant and landing photos are served from prepared renditions (2026-11-22)
Pin thumbnails at the container root (`Medium.thumbName`, shown by `PinMedia`) and photos under `restaurant-dishes/`,
`restaurant-images/`, `restaurant-galleries/` and `landing-galleries/` are shown
from 240/640/1280 px WebP copies at `r/v1/<width>/<name>[.webp]` in the same `thumb` container, loaded straight
from Azure (`PreparedImage`, `src/lib/preparedImage.ts`) instead of through the VM's `/_next/image` resizer. A missing
copy falls back to the resizer, so it still shows, but costs a failed request each time. `saveThumb` (every pin
picture saved through the app or the admin API) and `uploadDishPhotos.ts` make the copies on upload; `--prefix root`
covers pin thumbnails only. Any other upload into those folders needs
`native/target/release/jobs images:prepared --prefix <folder>/<slug>` afterwards. It only touches what changed: makes missing
copies, remakes copies older than their original (the original was replaced), deletes copies whose original was
deleted, leaves the rest alone, and reads each upload back. Run it with `--dry-run` first to see the counts.

## Near-duplicates and variety (Canon FPA-1200NZ2C shipment pin, 2026-11-02)
- `check_image` only catches the same file at another size. Two press shots of the same machine from different
  outlets (Canon's product photo, The Register's composite, eeNews Europe, Bits&Chips) pass it but look alike to a
  reader, and Ian rejected them. **View every candidate and keep one picture per subject.**
- Aim for different subjects across the three: the product or site in use (Canon's release photo of the tool in a
  cleanroom), a press image of the product, and an explainer (Canon's process diagram, `.../interview/nanoimprint/img/img3.png`).
  Read the release's own image list first (Canon: `/en/news/img/<year>/p<date>a.jpg`, `b.jpg`); outlets mostly repeat the
  `a` shot.
- Swap with `update_pin {removeMediumIds, addMedia}`. `addMedia` drops `authorName` / `authorUrl`, so after every
  add `PATCH /api/admin/db/Medium?id=<id>` with both (admin token), then expire the pin and read it back.
- When no photo of a place or institution turns up (the Texas Institute for Electronics), record the gap rather than
  using a look-alike.

## Curated landing-page backfills
- Count effective card media first: native photos/videos plus curated profile galleries, menu images and existing music artwork/videos. Do not backfill cars/music merely because native-image counts omit valid video or profile media.
- Consult the restaurant guide's recorded exact-branch operator website when a pin's news source contains only one photo. Do not treat another dining outlet in the same hotel as the same venue.
- When `www.trip.com` blocks an exact-branch restaurant gallery, try `us.trip.com` with the same path/place ID. Verify the numeric identity and branch name; retain that branch's gallery images only, excluding nearby restaurant recommendations.
- Check lazy `data-image`/background attributes and operator press pages when ordinary `<img>` scraping finds only logos. Visual review remains mandatory.
- Trip's newer restaurant pages keep exact-branch galleries in the JSON script's `props.pageProps.initialState.poiData.poiImage` and `otherImages.inner` / `outer` / `dishes`. Match the numeric `poiId` to the source URL and each photo's title to `poiName`; exclude nearby venues, recommendations and avatars. A single rendered cover does not mean the gallery has only one photo.
- DiningCity's outer HTML embeds `website.diningcity.asia/#/restaurants/<id>`. Read the public `/public/restaurants/<id>` and `/public/restaurants/<id>/pictures` endpoints on `api.diningcity.asia`; verify the `dirname`, branch name and address before using that gallery. The outer page's lone `og:image` is not the whole gallery.
- If a local image decoder cannot open a CDN response, inspect its actual format. Advertising AVIF in `Accept` can produce AVIF bytes even for a `.jpg` URL. Request JPEG/WebP instead or decode with an AVIF-capable tool, then visually review; do not treat a decoder failure as an unavailable source.
- Append native `Medium` and `PinMedium` rows through the audited admin API, expire each pin, and verify media URLs, attribution, preserved existing media and unchanged title/author/date in each environment. Remove a wrong stock/other-venue cover only after verified replacement media are saved.
- Distinguish pins touched from gaps closed: a pin starting with zero effective media needs at least two verified items. Recalculate effective coverage after saves and any incorrect-cover removals.
- Keep a per-pin source-gap report and resumable manifests. See `docs/landing-media-backfill-2026-11-05.md` for the curated backfill method.
- HotPepper restaurant galleries use working `imgfp.hotp.jp/IMGH/..._480.jpg` variants. Do not rewrite them to `_l.jpg`: that suffix returned 404 while the 480-pixel originals loaded. Verify the listing's branch/address before using its food or room images.
- Operator sites built with Vite, Square or similar frameworks may put galleries in public JavaScript bundles or embedded page JSON. Resolve only paths present in those assets, then verify each image against the exact venue. Article images after the main story often belong to unrelated recommendations.
- Verify Instagram photos against their individual post captions and dates. A current profile can still show an old location, another branch, a collaboration or a pop-up elsewhere.
- A branch's own published PDF menu can supply useful additional media when no second verified photo exists. Render and inspect the actual menu content page, skip logo-only covers, preserve readable resolution, and credit it as a published menu rather than a photograph. Record menu images separately from venue/food photos.
- For responsive `srcset` galleries, select the largest listed variant before applying a URL limit. Trying every tiny variant first can exhaust the limit on headers and recommendations while missing the article's actual restaurant gallery.
- Cached public source pages may expose working original image URLs even when the article itself returns 403. Download only URLs observed in the source, retain its caption/credit, and send the source page as `Referer` when required. Visually verify the downloaded file; a successful download alone does not establish branch identity.
- Exact restaurant listings can contain hotel-room photos and adjacent outlets. Check each photo separately; do not accept an entire Trip/Dianping gallery solely because the listing name matches. Future-opening coverage may contain only previous-location or service-concept images; label those accurately or record the missing venue media.

## Manual browser look is the standard step for thin pins (Ian, 2026-11-07, Groq thread)
When scraping and `curl` leave a pin with no usable picture (publisher CDNs that block curl, Cloudflare walls), do not
stop and report a gap: open the source in Chrome (`@browser`) and look. Order that worked for the Groq pins 20857-20862:
1. Navigate to the article, then run JS for `meta[property="og:image"]` and `document.images` (natural width over 400).
   DCD's og image was a real booth photo that `curl` never returned.
2. Search the topic in Google News in the same tab and open the linked publisher and the company's own newsroom
   (groq.com/newsroom pages expose a 2400px `cdn.sanity.io` og image).
3. Judge it: Chrome's `computer` screenshot is denied on some CDN hosts ("Permission denied on this domain"); then `curl`
   the image into the scratchpad and `Read` it. Reject stock banners (Tom's Hardware "premium" card, Shutterstock),
   AVIF/MP4 saved as .jpg, and anything under about 400px (DCD `groq_chip` was 315px).
4. `update_pin addMedia`, then `PATCH /api/admin/db/Medium?id=` with `authorName`/`authorUrl` on prod, read back.
5. Close your tab (`tabs_close_mcp`) when done.
If the only match is a related-event graphic, credit it exactly (event and date) and say so in the report.
