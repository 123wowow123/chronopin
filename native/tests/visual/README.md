# Responsive screenshot checks

The browser suite renders login, advertising, membership, notifications and ticker settings at 1440 × 900 (light) and 390 × 844 (dark). It uses disposable fixture accounts, waits for fonts and images, removes animation and normalizes changing times. A separate geometry test checks Trending and New pins at 1440, 390 and 320 pixels.

The page inventory also captures all 86 routes at 1440 and 390 pixels, with separate layout checks at 820 and 320 for account and admin screens. `pages.png` is a contact sheet with ten columns. `pages.txt` identifies each tile from left to right and top to bottom. The inventory uses only local test data. The screenshots in `panels/` isolate open menus, search, filters, dialogs and the mobile drawer during pointer and keyboard tests.

These additional comparisons use 72 × 48 samples of each page or panel to tolerate changing dates and font smoothing. They fail when the mean RGB difference exceeds seven levels or more than seven percent of samples change by over 30 levels. They detect large layout or color shifts. Separate geometry, visibility and input checks catch smaller issues such as a clipped touch target. Inspect the changed page tiles or the panel detail image in the failure report before approving a new reference.

The chat snapshot uses the empty Marketplace tab so that prior message delivery tests cannot change it. The reactions check verifies each visible emoji before temporarily marking its position with a circle for comparison across system fonts. The two mobile Activities views have separate Linux references because the serif fallback wraps differently. To refresh them, review the Linux report and extract the two 72 × 48 tiles from `pages-actual.png` using `pages.txt`.

Run `make image` and `make browser` from the repository root with the project's Docker and Chrome setup. On the owner's Mac use the SD guard for each command.

```sh
"/Volumes/SD Card/chronopin/with-sd" make image
"/Volumes/SD Card/chronopin/with-sd" make browser
```

The test checks the image dimensions, average color difference and concentrated differences within 64-pixel blocks. Sampling in 8-pixel neighborhoods tolerates minor font smoothing differences. A missing button fails the negative control.

On a mismatch compare the expected, actual and highlighted difference PNGs in the workflow's `visual-differences` artifact. Locally these go to `visual-diffs` under the guarded temporary directory, or to `VISUAL_REPORT` when set.

After an intentional design change, regenerate the reference renders locally with the following command. Review each changed PNG and commit only intended changes. Rerun without the update flag to verify. CI always compares against committed screenshots.

```sh
"/Volumes/SD Card/chronopin/with-sd" env UPDATE_VISUAL=1 make browser
```
