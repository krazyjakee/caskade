# AGENTS.md

Guidance for coding agents in this repository. `CLAUDE.md` imports this file; edit only this one.

Caskade is a cross-platform game library and launcher in Rust with a native Dioxus/Blitz UI (`apps/native`). The Tauri/React webview app it replaced was removed (#143); web games and videos still open in webview windows (`caskade-player`). Read these before changing anything substantial:

- [docs/MISSION.md](docs/MISSION.md): what Caskade is for.
- [docs/PRODUCT-SPEC.md](docs/PRODUCT-SPEC.md): what it does and what is planned.
- [docs/TECH-SPEC.md](docs/TECH-SPEC.md): architecture, data, subsystems, errors, security, build and test.
- [docs/DESIGN-GUIDELINES.md](docs/DESIGN-GUIDELINES.md): look, input, components and wording.

Keep the specs true: a change that alters what Caskade does or how a subsystem works updates the product or tech spec in the same commit.

## Git workflow

- Commit all work to `master` in the main checkout. Don't create branches or git worktrees: several agents work in this checkout at once, and work kept off `master` drifts.
- Commit only the files you changed: `git add <paths>`, never `git add -A`, `git add .` or `git commit -a`. Other sessions' uncommitted changes share the working tree; leave them alone. Never `git stash`.
- `origin` is https://github.com/krazyjakee/caskade; issues, milestones and pull requests live there (`gh issue …`). Push with `git push origin master`; never force-push. Old commit messages cite archived Gitea issue numbers (the read-only `gitea` remote), not GitHub's.
- Format only the files you touched (`rustfmt <file>`, `biome format <file>`), never the whole tree.

## Commands

Rust toolchain: CI pins one stable release in every workflow (`rustup toolchain install 1.100.0`), never floating `stable`, so a new release's lints can't turn master red on their own. Bump it in a commit of its own: install the new version (`rustup toolchain install <v> --component clippy,rustfmt --target x86_64-pc-windows-gnu`), fix `cargo +<v> clippy` on Linux and windows-gnu, then change every workflow's pin. Run local Clippy gates with `cargo +1.100.0` when your default toolchain is older.

Cargo commands share one heavy lane: run them under `flock /tmp/caskade-heavy.lock …`. `just` recipes take the lock themselves; never wrap a `just` recipe in `flock`.

| Task                                             | Command                                                                                                                                                                                                                                               |
| ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Install                                          | `pnpm install` (the stylesheet, Tauri bundler, website and plugin scaffolder tooling)                                                                                                                                                                 |
| Run the app                                      | `just dev`                                                                                                                                                                                                                                            |
| Build                                            | `flock /tmp/caskade-heavy.lock cargo build` (the native app is the default workspace member)                                                                                                                                                          |
| Lint                                             | `flock /tmp/caskade-heavy.lock cargo clippy --workspace --all-targets -- -D warnings`; Windows: add `--target x86_64-pc-windows-gnu -p caskade-core -p caskade-app -p caskade-native`                                                                 |
| Test the app                                     | `just test-app` (core, application layer, native UI, then `pnpm test`), `just test-native` and `just test-native-window` (the native UI, [docs/native-testing.md](docs/native-testing.md))                                                            |
| One integration test file                        | `cargo test -p <crate> --test it <file>::` (each crate's `tests/*.rs` compile into one `it` binary; a new file needs `mod <file>;` in `tests/main.rs`)                                                                                                |
| Installer, discovery, plugin host, theme         | `just test-installer`, `just test-discovery`, `cargo test -p caskade-plugin-host` (needs `rustup target add wasm32-wasip2`), `cargo test -p caskade-theme`                                                                                            |
| JavaScript tooling                               | `pnpm typecheck` (under RTK: `rtk proxy pnpm typecheck`), `pnpm lint` (Biome)                                                                                                                                                                         |
| Stylesheet                                       | `just native-css` after changing classes in `apps/native/src` or `apps/native/styles`; CI fails while it's stale                                                                                                                                      |
| Translations                                     | `just i18n`, then commit the `.pot` and `.po` changes; `just i18n-check` gates CI                                                                                                                                                                     |
| Tokens and anatomy docs                          | `pnpm --filter @caskade/tokens build`, then `CASKADE_WRITE_ANATOMY=1 cargo test -p caskade-native anatomy` (writes `docs/theming/anatomy.md` and `crates/caskade-theme/anatomy.json`; generated: never edit them or `docs/theming/tokens.md` by hand) |
| Legal notices                                    | `python3 scripts/legal-notices.py` after changing shipped dependencies, fonts or icons (writes `apps/native/assets/notices.generated.json`)                                                                                                           |
| Plugin schema                                    | `CASKADE_WRITE_SCHEMA=1 cargo test -p caskade-plugin-host`                                                                                                                                                                                            |
| Backdrop schema docs                             | `CASKADE_WRITE_BACKDROP=1 cargo test -p caskade-theme --test backdrop` (generated; never edit `docs/theming/backdrop.md` by hand)                                                                                                                     |
| App bundle                                       | `just build-app` (deb and AppImage of the native app; config `apps/native/Tauri.toml`, bundled by the Tauri CLI as a build-only tool)                                                                                                                 |
| Anything that starts the app outside a Rust test | `scripts/private-desktop.sh -- <command>` (its own Xvfb and D-Bus); `scripts/tray-race/run.sh <binary>` (tray quit race, #122); `scripts/tray-race/decoy.sh -- <command>` (checks a command leaves a desktop alone)                                   |

## Rules that tests or reviews enforce

- `caskade-core` and `caskade-app` (the application layer) depend on no UI toolkit. Command logic goes in `crates/caskade-app/src/commands/<area>.rs` as plain async fns, tested beside it (`<area>_tests.rs`); the native UI reaches them through `caskade-ui-data`.
- The UI reaches files, processes and the network through the application layer's commands, which check the active account's permissions. The active account comes from the application layer, never from UI state.
- Secrets (device key, store sign-ins, RomM and streaming credentials) live only in the encrypted local secret store (`<config>/secrets/`): never in the database, settings, logs, events, backups, sync or the UI.
- A new migration starts with `-- older Caskade: compatible` or `-- older Caskade: incompatible` (see `db/compat.rs`); a test fails otherwise.
- A new table or setting needs its `sync::policy` classification (guard tests fail otherwise) and is backed up unless `caskade_backup::policy` excludes it.
- Game files move only over relay-free endpoints, never through a relay.
- Never `cargo update` iroh, iroh-base, iroh-relay, iroh-dns or noq: `Cargo.lock` pins them together.
- Automatic writers never overwrite a field the user set: go through `update_automatic_game` / `upsert_game`.
- Every error code and recovery hint is listed in `docs/TECH-SPEC.md` §7 and labelled in `crates/caskade-ui-data/src/labels.rs` (a test checks both).
- UI: style through `--cs-*` token utilities only, never raw colours; give components `data-cs`/`data-part` attributes, declare their anatomy entry beside the component and list it in `apps/native/src/anatomy.rs`; never select on classes; animations use the motion tokens. Follow the verbs and ellipsis rules in the design guidelines.
- Every visible string is translatable (`t!` in the native UI, `tr!` in the core).
- Tests never reach the internet (wiremock, fixtures, fakes); live tests are `#[ignore]`d.
- Nothing a test, check or measurement starts may reach the developer's desktop: no synthetic input, windows, tray icons or notifications on its display or its session bus, and never kill processes by name. Rust tests start the app on `caskade_test_desktop::PrivateDesktop` (its own Xvfb and D-Bus); scripts run it under `scripts/private-desktop.sh`, whose `--guard` refuses a login session's display or bus. `xvfb-run` alone isn't enough: the bus is still the desktop's, and a test's tray icon vanishing crashed Cinnamon (#122). Real-display runs are the user's (#120).
- Don't start threads, re-read whole tables on a timer, parse large files whole, or watch large trees recursively: see the tech spec's performance section.
- caskade-server (the IGDB metadata server) is closed source: never link to it.
