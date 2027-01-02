# Responsive screenshot checks

The browser suite renders login, advertising, membership, notifications and ticker settings at 1440 × 900 (light) and 390 × 844 (dark). It uses disposable fixture accounts, waits for fonts and images, removes animation and normalizes changing times. A separate geometry test checks Trending and New pins at 1440, 390 and 320 pixels.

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
