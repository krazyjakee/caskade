# Caskade

A game library and launcher for Windows, Linux and macOS, written in Rust with a native Dioxus/Blitz UI.

Every game you own, on every device in your home, in one library: store and launcher games, emulated games with emulators set up for you, web games, fan ports, and games streamed from another PC in the house. Devices pair and keep the library, saves and playtime in step directly, with no account and no server. It has a desktop mode, a fullscreen console mode for gamepads, themes and WebAssembly plugins.

- [Website](https://caskade.app/) · [Downloads](https://github.com/krazyjakee/caskade/releases/latest) · [Installation guide](docs/INSTALL.md) · [Discord](https://discord.gg/3bRsXswsfv) · [Changelog](CHANGELOG.md)
- [Mission](docs/MISSION.md)
- [Product spec](docs/PRODUCT-SPEC.md): what it does today and what is planned
- [Tech spec](docs/TECH-SPEC.md): how it is built
- [Design guidelines](docs/DESIGN-GUIDELINES.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

## Status

Version 0.2.x is published as [GitHub releases](https://github.com/krazyjakee/caskade/releases) with signed Linux (`.AppImage` and `.deb`), Authenticode-signed Windows (NSIS), and Apple-notarized macOS (Apple silicon and Intel `.dmg`) bundles, and installed copies update themselves. Linux is the reference platform; Windows and macOS are built, signed, and tested with remaining real-hardware checks tracked in [#120](https://github.com/krazyjakee/caskade/issues/120). Details are in the product spec's Status section.

## Build and run

You need:

- Rust 1.94 or newer
- Node with pnpm 9 (the stylesheet, website and plugin scaffolder tooling)
- `just` for the Linux recipes
- Python 3.11 or newer, which fetches the pinned 7-Zip sidecar
- On Windows, Visual Studio Build Tools with Desktop development with C++, the Windows SDK and Rust's MSVC toolchain
- On macOS, the Xcode command line tools (`xcode-select --install`)
- On Linux, GTK and WebKitGTK build dependencies (web games and videos use a webview), `libudev-dev` and `libasound2-dev` (the first-run sounds)
- For the plugin host tests: `rustup target add wasm32-wasip2`

```sh
pnpm install
python3 scripts/dev.py   # Windows PowerShell uses py -3 scripts/dev.py
```

The first build downloads and verifies the pinned 7-Zip extractor. The script puts it beside the debug executable in Cargo's target directory, including `7z.dll` on Windows. Pass `--build-only` to stage without launching, or `--` before arguments for Caskade. A bare `cargo run` skips staging.

On Linux, `pnpm dev` and `just dev` use the same script. Run `just test-app` for the app and tooling tests.

`just --list` shows the other recipes: `test-native`, `test-installer`, `test-discovery`, `i18n`, `build-app` and `plugin-new`. The Cargo recipes serialize builds through `flock` (util-linux), so they assume Linux.

## Layout

The crates, apps and packages are described in the [tech spec](docs/TECH-SPEC.md#3-repository).

The [documentation index](docs/README.md) links to the specs, the plugin and theme contracts, and the guides.
