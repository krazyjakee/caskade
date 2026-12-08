# Blitz, anyrender, Stylo and Taffy with Caskade's patches

`crates/` holds the Blitz, anyrender, Stylo and Taffy crates Caskade's native UI
builds: the upstream revisions in [`PINS`](PINS) with the patch series in
[`patches/`](patches/) applied, each crate rewritten as a standalone package.
The root workspace's `caskade-native` takes them through `[patch]` entries
for the four git sources (root `Cargo.toml`).

`apps/native/Cargo.toml` keeps its upstream git dependencies at the same
revisions; the patches redirect them here, so `Cargo.lock` only records these
crates without a source.

Don't edit `crates/` by hand: it is generated. The root workspace excludes
`vendor/`, so these crates are not workspace members and Caskade's clippy,
formatting and i18n checks skip them.

## The series

| Repo | Patches | Upstream |
| --- | --- | --- |
| blitz | 0001–0005: gradient centring and tiling, inline SVG snapshots, damage-limited repaint of animation frames, `prefers-reduced-motion`; 0006–0013: screen readers (ARIA states and properties, bounds, actions routed to DOM events, controls named by their labels, no stray `<main>` around a Dioxus app, the AT-SPI backend built, text as labels, the window named); 0014–0020: text fields (composition events, IME placement and purpose, preedit underline, read-only and password fields, clipboard fixes and commands, selection past the edge and by long press, `::selection`, setting the value); 0021–0022: `text-overflow` (ellipsis and string markers, from blitz#893) and placeholders in the `::placeholder` style; 0023: images with an empty `alt` are decorative; 0024: `position: sticky` (blitz#887, ported); 0025: SVG background images tiled at `background-size`, and SVGs that use filters drawn (rasterised by resvg, once per size); 0026: dioxus-native's `gpu-cpu-fallback` renderer (vello_hybrid, or vello_cpu without a usable GPU); 0027: the mutator skips nodes dropped before it flushes (a form control created and removed in one render panicked in `reset_form_owner`; blitz#1298, not ours); 0028: skip zero-width border edges and keep rounded corners finite beside missing edges (#144; blitz#837/#902); 0029: a renderer-drawn backdrop on its own clock (the shell presents its frames without resolving the document, and not while the window is hidden or minimised), an embedder hook before each paint, and dioxus-native's renderers forwarding it, with an opt-in software GPU (#149); 0030: password fields hold a mask per character, not their value, so it's never drawn; 0031: a sizing run that re-breaks a paragraph's lines makes its cached layout, and its ancestors', stale, so the lines are broken again at the final width (text drawn wrapped at its min-content width after an edit re-measured a grid); 0032: the document drops decoded images no element shows beyond 16 MiB, least recently used first (it kept every image it ever decoded, so a long scroll through covers kept them all, #111); 0033: overlay scrollbars rest dimmed instead of fading out, so a scroll area always shows its thumb (#160); 0034: a wheel's notch scrolls 100 px (40 px a line on macOS) and glides there, easing out, unless reduced motion is preferred, and animated scrolls dispatch `scroll` events through a `UiEvent::ScrollAnimationFrame` the shell sends each frame (#160); 0035: `overscroll-behavior: contain` and `none` stop scroll chaining on their axes, a wheel's notches included (#164; blitz#1636, ported); 0036: trackpad scroll gestures lock to their main axis, carrying the lock into momentum scrolling and releasing it when the gesture turns or ends (#164; blitz#1638, ported) | [#127](https://github.com/krazyjakee/caskade/issues/127) |
| anyrender | 0001–0002: damage rendering in vello_hybrid; 0003–0004 measurement only (`ANYRENDER_PRESENT_MODE`, `ANYRENDER_FRAME_LIMIT_HZ`); 0005: damage rendering in vello_cpu over softbuffer; 0006: vello_hybrid reports a failed start (and can refuse software adapters) instead of panicking; 0007: a type-erased `PaintScene`; 0008: measurement-only adapter identity and opt-in hardware GPU timestamps (`ANYRENDER_GPU_TIMINGS=1` with `log_frame_times`); 0009: a backdrop drawn on the GPU beneath the kept scene (gradient, grid, image and embedder-shader layers in one WGSL pass, embedder shaders timed and stopped over budget) and frames of the backdrop alone (#149); 0010: prefer the low-power adapter on macOS, preserving explicit wgpu overrides, to avoid growing AMD Metal layer allocations on dual-GPU Macs (#156); 0011: match the backdrop WGSL shader placeholder regardless of LF/CRLF line endings so Windows checkouts don't omit `CsInput` and panic on startup | [#127](https://github.com/krazyjakee/caskade/issues/127) (0003–0004 and 0008 stay local) |
| stylo | 0001–0002: when a stepped animation next changes, the `prefers-reduced-motion` media feature | [#127](https://github.com/krazyjakee/caskade/issues/127) |
| taffy | 0001: an auto-height column flex container sizes from its items' hypothetical main sizes, not their content (`flex: 1 1 0` with a min-height kept a scroll area the view's height) | [#127](https://github.com/krazyjakee/caskade/issues/127) |

What each does and why: [`docs/spikes/blitz-3.md`](../../docs/spikes/blitz-3.md)
(#82, with measurements), [`docs/spikes/blitz-4.md`](../../docs/spikes/blitz-4.md) (#83), [`docs/spikes/blitz-5.md`](../../docs/spikes/blitz-5.md) (#84), [`docs/spikes/blitz-6.md`](../../docs/spikes/blitz-6.md) (#85) and [`docs/spikes/blitz-2.md`](../../docs/spikes/blitz-2.md) (#81). [#127](https://github.com/krazyjakee/caskade/issues/127) lists every patch and
workaround with its upstream issue or PR and its state. When a patch lands
upstream, drop it from the series at the next pin bump.

## Regenerating

```sh
vendor/blitz/update.sh [work dir]   # default ~/.cache/caskade-blitz-vendor, outside the repo
```

It clones each repo at its pin into the work dir, applies the series on a
`caskade` branch, resolves every crate with `cargo metadata` in a scratch
workspace, and writes `crates/` with [`normalize.py`](normalize.py):
standalone manifests (no `workspace = true`), path dependencies between the
vendored crates, no dev-dependencies, tests or examples (and only what a
manifest's `include` lists, when it has one: Taffy's crate is its
repository's root). Optional
dependencies outside the set (Blitz's devtools server) are left out with the
features that enable them. Run it twice and nothing changes.

## Changing a patch

1. `vendor/blitz/update.sh <work dir>`, then edit the checkout in
   `<work dir>/<repo>` and commit there (one commit per change, with a
   message that can go upstream).
2. Export the series again: delete `patches/<repo>/*.patch`, then, from
   the repo's root,
   `git -C <work dir>/<repo> format-patch --zero-commit -N --no-signature -o "$PWD/vendor/blitz/patches/<repo>" <pin>..caskade`
   (`-o` must be absolute: with `-C`, a relative path lands in the
   checkout). Export before running `update.sh` again: it resets the
   `caskade` branch to the exported series, and unexported commits are
   left only in the checkout's reflog.
3. `vendor/blitz/update.sh <work dir>` and build:
   `cargo build -p caskade-native`.
4. Commit `patches/`, `crates/` and any lockfile change together.

## Bumping a pin

Blitz, anyrender, Stylo and Dioxus move together (#113, condition 6).
Taffy's revision is the one Blitz's workspace names for its `taffy`
dependency: bump it with Blitz's.

1. In `PINS`, set the new revisions (and the crate lists, if the upstream
   crates changed).
2. Bump the git `rev`s to match in `apps/native/Cargo.toml` (Blitz's
   `dioxus-native`, `blitz-*`), and Dioxus's crates.io versions there if
   Blitz's workspace moved them.
3. `vendor/blitz/update.sh <work dir>`. A patch that no longer applies stops
   it: rebase it in the checkout (`git am --abort`, fix, commit), then export
   the series again as above. Drop patches that landed upstream: go through
   [#127](https://github.com/krazyjakee/caskade/issues/127), tick the rows the new pins contain, and remove the
   workarounds those rows name.
4. If the set of crates the root lockfile takes from these repos changed,
   update the root `Cargo.toml`'s `[patch]` lists (one entry per crate the
   lockfile names).
5. `cargo update -p dioxus-native` for the new revisions; check that the root lockfile
   moved only these crates and their new dependencies: iroh's crates keep
   their versions (never `cargo update` them), and no `aws-lc-*` package
   appears (`grep aws-lc Cargo.lock`; nothing checks this automatically).
6. Run the native app's checks (`just test-native`, `just test-native-window`)
   and the idle bench (`scripts/idle-bench`), and note what moved. The
   BLITZ-0 prototype whose scripts `docs/spikes/blitz-0.md` and `blitz-3.md`
   cite (`apps/native-proto`) is in git history.
