# Caskade website

The public landing page at <https://caskade.app/>, hosted by GitHub Pages
separately from the desktop app. Building and checking require Node 22 and
Python 3 only — no package installation, network access, backend or external
font service. The page ships no first-party runtime JavaScript; its embedded
YouTube player loads third-party content when viewed.

Build, check and preview from the repository root:

```sh
node apps/website/build.mjs
python3 apps/website/check.py
python3 -m http.server 1431 --directory apps/website/dist
```

Open <http://localhost:1431/> for English and <http://localhost:1431/sv/> for
Swedish. Git ignores `apps/website/dist/`.

## Editing

- `index.html` is the shared template. All player-facing text is in
  `locales/en.json` and `locales/sv.json`, including metadata and accessibility
  labels. The build rejects missing, blank and unused translations. Brands and
  language autonyms are proper names. The native language popover shows flags
  alongside language names, marks the current language, and supports Escape
  and clicking outside without runtime JavaScript.
- `site.css` uses the app's generated `--cs-*` tokens. The build copies those
  tokens and the Caskade logo (`apps/native/icons/caskade.svg`). The website's `data-cs="website"` root
  and parts are in the anatomy catalogue (`WEBSITE` in
  `apps/native/src/anatomy.rs`); after changing them, regenerate the contract
  `check.py` reads with `CASKADE_WRITE_ANATOMY=1 cargo test -p caskade-native anatomy`.
- `assets/` bundles the Latin variable Inter and Oxanium fonts and their OFL
  licences, the same families the app bundles (`apps/native/assets/fonts`). Keep the
  licences when replacing font files.
- `desktop-en.jpg`, `desktop-sv.jpg`, `console-en.jpg` and `console-sv.jpg` are
  captures of the native app's Home view (generated with `just website-shots`),
  using a sample library. The page links to both full images and shows them
  uncropped, side by side on wide screens and stacked on narrow screens.
  The sample artwork comes from Steam's public artwork CDN; game artwork belongs
  to its respective owners. No personal library, account or device data is used.
- Download buttons link directly to the published AppImage, Debian package,
  Windows setup and Apple silicon / Intel disk images, and the download heading
  displays `tag_name` from the release metadata. `downloads.mjs` selects
  exactly one asset per format from GitHub release metadata and rejects missing,
  ambiguous or unexpected URLs. Keep platform caveats aligned with
  `docs/PRODUCT-SPEC.md`.
- `releases.json` is a snapshot for offline builds. To preview newer metadata,
  run `gh api repos/krazyjakee/caskade/releases/latest > /tmp/caskade-release.json`,
  then `node apps/website/build.mjs /tmp/caskade-release.json`. Refresh the snapshot
  with the five installer assets when updating it; filenames are read from the
  metadata rather than constructed from the app's version. Run
  `node --test apps/website/downloads.test.mjs` to check asset selection.
- The video below the introduction uses a responsive, lazy-loaded YouTube
  privacy-enhanced embed (`youtube-nocookie.com`) with no autoplay and a direct
  YouTube link. Both languages share the video, with translated headings and
  accessibility labels. Video playback requires an internet connection.

The offline checker verifies both languages, headings, image alternatives,
local assets, section anchors, CSS asset URLs and the website anatomy. All local
URLs are relative, including Swedish's parent-directory asset links. The output
works at the root of `caskade.app`, below `/caskade/` on project Pages and at
the root of a local server. If the domain changes, update the canonical,
alternate and social-image URLs in `build.mjs` and `index.html`.

## Refreshing screenshots

`just website-shots` writes the four captures (`desktop-en.jpg`,
`desktop-sv.jpg`, `console-en.jpg`, `console-sv.jpg`) from the native app's
Home, in the default theme, on the desktop (1440x780: the hero and first
shelf of a 1440x900 window) and in console mode (1440x900). First
`scripts/website-art.sh` downloads the covers, Steam's public library art
(`library_600x900.jpg`), into `~/.cache/caskade-website-art` (or
`CASKADE_WEBSITE_ART`); covers already there are kept. Then the app renders
headless with the reference screenshots' machinery
(`apps/native/src/shots.rs`, `caskade-native --shots <folder> --website-art
<folder>`): no window, display, session bus or network, and none of your
settings, themes or library. The library is a fabricated sample of eight
games (`WEBSITE_GAMES` in `apps/native/src/frame/shot.rs`), as the retired
capture had, with made-up play times. To check the renders without replacing
the committed ones, set `CASKADE_WRITE_WEBSITE=<folder>`.

Review all four images, then rebuild the website and commit them.

## Deployment

`.github/workflows/pages.yml` builds and checks pull requests without deployment.
Changes to the site, shared logo, token CSS or the workflow on `master` publish
the checked artifact. Publishing a release also rebuilds and publishes the site
from `master`. Deployment reads the latest stable release metadata through the
GitHub API before the offline build, so download links follow new releases without
runtime JavaScript or a browser API request. A manual workflow dispatch also
publishes `master`.
Deployment uses the `github-pages` environment with `pages: write` and
`id-token: write`; the build only has read access. Actions are pinned to commit
SHAs. No `gh-pages` branch or generated files in `master` are needed.

The repository's **Settings → Pages → Build and deployment → Source** must be
**GitHub Actions**. A maintainer can also initialise this once with:

```sh
gh api --method POST repos/krazyjakee/caskade/pages -f build_type=workflow
```

Build and deployment results appear in the **GitHub Pages** Actions workflow.
