# Product spec

What Caskade does today, and what is planned. Last reviewed 2026-11-25, at version 0.2.2.

Why it exists is in the [mission](MISSION.md). How it is built is in the [tech spec](TECH-SPEC.md). How it looks and reads is in the [design guidelines](DESIGN-GUIDELINES.md).

## 1. Status

- [Installation and first launch](INSTALL.md) covers each package and platform.
- **Released**: 0.2.x native-UI builds are published as GitHub releases (Linux `.deb` and `.AppImage`, Authenticode-signed Windows NSIS setup installer, and Developer ID signed and Apple-notarized Apple silicon and Intel macOS `.dmg` and updater tarballs) with `SHA256SUMS` and changelog-backed updater notes. Installed copies update themselves from them.
- **Linux** (X11, including Cinnamon, GNOME and gamescope): the reference platform. Every feature runs and is tested here, with live checks under Xvfb.
- **Windows**: Authenticode-signed releases build and pass lint. CI runs the launch channel, elevation, and signed silent-install checks natively, and streaming, sync and launches have been verified in Windows VMs. Remaining real-hardware checks are tracked in [#120](https://github.com/krazyjakee/caskade/issues/120).
- **macOS**: Developer ID signed and Apple-notarized native builds run on macOS (Apple silicon and Intel), and the standalone installer and discovery libraries are tested on macOS in CI. Remaining real-hardware checks are tracked in [#120](https://github.com/krazyjakee/caskade/issues/120).
- **Languages**: English and Swedish. A translation ships as soon as its PO files are added.

## 2. Who it's for

- **The collector**: games across Steam, GOG, Epic, Xbox, itch, emulators and ROM folders, who wants one library with real artwork and one Play button.
- **The retro player**: wants emulators set up, BIOS files found, ROMs scanned and named correctly, and saves kept, without learning each emulator.
- **The household**: several people sharing PCs and several PCs in a home. Children with age limits, parents with a PIN, the game on the office PC played on the living-room TV, saves that follow the player.
- **The couch player**: a TV, a handheld or a Steam Deck, driven entirely with a pad.
- **The tinkerer**: themes, custom CSS, plugins, launch scripts and per-game actions.

## 3. Surfaces

Caskade's window is a native Dioxus/Blitz app; the earlier Tauri/React webview app was retired (#143), and installs that had it update to the native app with their library, settings and sign-ins as they were. Plugins draw their UI with API 0.2 component trees; an API 0.1 plugin's JavaScript UI no longer runs, though its backend still loads. Web games and videos still open in webview windows of their own.

Caskade has two modes over the same views:

- **Desktop mode**: a window with a sidebar, a topbar that is also the title bar, and a status bar. Mouse, keyboard and drag and drop.
- **Console mode**: fullscreen, larger type and cards, a hint bar showing what each pad button does, an on-screen keyboard, and a **Power** menu (Sleep, Restart, Shut down with confirmation and running-game warnings, and Exit Caskade; also available in desktop mode). Prompts always show controller buttons. They start with a generic layout and follow the last controller used. Console mode starts by itself under gamescope, on a handheld or TV (detected), with `--console`, or from the setting. The guide button brings Caskade back over a running game.

Views:

| View | What it holds |
| --- | --- |
| **Home** | A hero for the game to continue, then Recently Played, Recently Added, Recently Released, and optional **On this day** anniversary shelves (#224). A game last played on another device says which ("Last played on Den", or "another device" when this one isn't paired with it). |
| **Library** | Every game, filtered by Recently Played, Installed, Ready to Install (owned but not installed), Emulated, Web and All Games, with counts. Grid or list layout, sorts (recently played, title, popular, playtime, recently added, release date), a platform view, search with lightweight phrase suggestions and a dismissible active-filter strip (#221), a **Pick a game** randomizer (#223), selection mode (with plugin bulk actions, #232) and Save as collection. The Web filter shows web games as a mosaic. |
| **Game page** | Hero art, Play (or Stream from a device), playtime and its sources, details, screenshots and videos, **Personal notes** per account (#225), **Controls & mapping** (#214, #215), Libretro **Cheats** for emulated games (#216), achievements, saves, the game's releases (one per platform or store), owned releases still to install, other devices that have it, fan ports, the IGDB match, plugin tabs, and an offline **More like this** shelf (#222). |
| **Store** | A catalog of games from IGDB: search with filters, new and upcoming releases, popular sorts, and pages for games you don't own, linking to stores. It creates no library entries. |
| **Collections** | Manual lists and smart collections (a saved filter, platform, search and sort), pinned or not, each with a page that can play a random game. |
| **Activity** | Jobs (downloads, installs, updates, copies, questions waiting for an answer) and the notification feed, opened from the topbar's bell. |
| **Settings** | General, Appearance, Plugins · Discovery, Launchers, Store accounts, Storage, Installer · Emulation, Scripts · Devices, Streaming · Profile, Accounts · Backup, Statistics, About. Searchable. |

The Library's **This machine only** toggle starts on and hides games whose installed copies are all on other devices. Turn it off to see those games. Their device icon names the other machines on hover, and the library greys out the game when every machine with a copy is out of reach.

Choosing a game opens its quick look: a side panel in desktop mode, the page itself in console mode. Double-clicking a game in the library plays it, as its menu's Play does; its card and quick look say Starting… at once, until the game runs. Every game card, hero, search result and release row opens the same game menu: Play or Stop, Play with…, tools, open the page, favourite, Add to collection…, Edit…, Share with someone…, open or copy its folder, move, uninstall, hide, and plugins' actions.

## 4. Features in place

### 4.1 Finding games

- **Launchers and stores on the device**: Steam, Heroic, Legendary, Lutris, Epic, GOG, EA, Ubisoft, Battle.net, Xbox, itch, Amazon, Riot, Rockstar, Bottles, Faugus, Minigalaxy, Flatpak and Snap.
- **The OS**: Start Menu shortcuts, uninstall entries, Windows Game Explorer, `.desktop` files, macOS app bundles and Wine prefixes, with a classifier that keeps out things that aren't games. Setup summarises discovery warnings with details available on demand, and keeps the affected location and recovery guidance when choices cannot be saved.
- **Merging**: one game found by several sources becomes one game with several releases. Games that are the same game (the same IGDB id, or the same title released within five years) merge into one game with a release and a Play button per platform. Separate keeps a release apart for good.
- **Watching**: folders and launchers are rescanned when they change. Each launcher can be switched off in Settings → Launchers.
- **Adding by hand**: Add a game on this computer… takes a program, a shortcut (with its arguments, folder and environment) or a URI. Add by title… adds a record with no files. Likely duplicates ask whether to join or keep apart.
- **New games** found in the background arrive as one batched notification an hour.

### 4.2 Game information

- **IGDB metadata** through Caskade's metadata server: each game is matched by its RomM ROM, a Hasheous match by a hash supplied by RomM or by title, or its store ids (Steam, GOG, Epic and others); a game from another device that nothing here can match takes that device's match. It's then given a description, genres, tags, release date, alternative names, age ratings, cover, hero, icon, screenshots and videos. Answers are cached, so a matched library stays complete offline.
- **Hasheous** data dumps identify ROMs and games by hash and title, offline.
- **Games from your other devices** are matched and filled in on each device, with its own downloads, as soon as they arrive, while online lookups are on there. A match you chose by hand travels with the game.
- **The IGDB panel** on a game page shows the match and changes it: search by title, type an id, mark "not on IGDB", rematch or refresh. While online lookups are off on this device it says so, and turns them on.
- **Artwork**: covers, backgrounds and icons from IGDB, RomM and stores, each replaceable by the user's own image (a file or a drop), hidden or reset. Library and Home cards without a cover show initials from the title. Screenshots and the hero download only when the page first opens.
- **Videos** play in a dedicated video window over Caskade.
- **Age ratings** from every rating board give each game a minimum age, which account age limits use.
- **Popularity**: daily IGDB scores sort the Library, smart collections and the Store by Popular, from the last scores when offline.

### 4.3 Organising

- Favourites, hidden games, search (the topbar search, typing anywhere, or the `Ctrl+K` / `Cmd+K` **Command palette** with context-first game actions, #220), lightweight phrase suggestions (*"Understood as…"* with a dismissible active-filter strip, #221), a library-wide **Pick a game** randomizer (#223), filters, sorts and platform views.
- **Personal notes**: per-account, per-game notes on the game page (#225), synced across paired household devices, backed up, and editable from the mobile companion second screen (#226).
- **Offline rediscovery**: **More like this** on the game page computed locally from cached metadata (#222), **On this day** anniversary shelf on Home, and a private local **Your year in play** recap (with PNG card export) in Settings → Statistics (#224).
- **Collections**, manual and smart, belong to the local account that made them. The first visit offers one New collection action. Counts and filters appear once the account has a collection.
- **Editing**: the game editor changes title, sort title, description, dates, genres, tags, platforms, artwork, actions, scripts and save locations. A field you set stays set: background refreshes never undo it, including an intentional clear, and Reset to automatic gives it back.
- **Selection mode** picks games by click, Shift+click or pad, or all of them, then bulk-edits them with a preview, or refreshes their details from IGDB as a job you can follow, cancel and retry.

### 4.4 Playing

- **Play** starts the game through its launcher URI, executable, emulator, web window or stream, then finds the real game process (even when a launcher starts it as a child) to count playtime and to offer Stop.
- **Playtime** combines Caskade's own sessions with the totals stores report, without counting the same time twice. The page shows where the time came from.
- **Before play**, Caskade can offer a game update, restore a newer save from another device (or ask which save to use when both devices played), warn that the game is running on another device, and refuse a game above the account's age limit.
- **Launch actions**: a release can have named play actions (a mod loader, a different executable, other arguments) and utility actions (a config tool, a mod manager), with a default or a question at each launch, and a choice of how the game's process is tracked. On Linux, an action that runs a Windows program from a Caskade install picks its Proton build: Automatic (the best one installed when it starts) or one of the builds on this device.
- **Lifecycle scripts**: commands or shell scripts before launch, after the game starts and after it exits, globally, per emulator profile and per game, with a time limit, output capture, Test, and cleanup that always runs.
- **Focus**: in desktop mode Caskade minimises, hides or stays when a game starts (Settings → General). In console mode a curtain covers Caskade while the game runs and lifts when it exits or Caskade comes back.
- **`caskade --launch <game>`**: other programs (shortcuts, Sunshine, other launchers) start a library game through the same pipeline and live as long as the game.

### 4.5 Installing and storage

- **Install from** a file, a folder, a link (web page, Google Drive, Dropbox, GitHub releases and other hosts), a magnet link or a `.torrent` file. Windows installers, Linux and macOS packages, disc images, archives and portable games are all understood. On Linux, Windows installers and games run under Proton through umu-launcher, with the best build installed when they start: UMU-Proton (which umu keeps current), else the newest GE-Proton, else Steam's newest numbered Proton, then Experimental; Hotfix builds are never chosen on their own. With none installed, umu downloads UMU-Proton.
- **Nothing installs unasked**: links (`caskade://install?…`), drops on the library, pasted text and torrent links all land in a confirmation first. Caskade can become the system's handler for magnet links and torrent files (Linux and Windows).
- **Storage locations**: Caskade-managed install folders, with a default. A drive that comes back at another path is recognised. Games move between locations as a job, and a game moved outside Caskade is found again. **Settings → Storage** also checks for unused cached media directories (with a recency safety guard and confirmation before deletion, #219).
- **Game updates**: games installed from GitHub releases are checked every six hours (and before play when that check is overdue). An update keeps the user's own files and changes, backs up the ones upstream changed too, and rolls back on failure.
- **Uninstall** removes a game's files; removing a game Caskade didn't install never touches its files.

### 4.6 Emulation

- **21 emulators** are defined: RetroArch (with cores), ares, Azahar, Cemu, Dolphin, DuckStation, Flycast, gopher64, MAME, melonDS, Mesen, mGBA, PCSX2, PPSSPP, RMG, RPCS3, Ryujinx, shadPS4, xemu, Xenia and Ymir, across the platforms in `platforms.toml`.
- **One-click setup**: Settings → Emulation lists the platforms in your library with no working emulator and installs the recommended one (a download before a Flatpak), skips its first-run wizard, points it at the BIOS folder, adds its profiles and makes it the platform's default. Installed emulators update like games.
- **ROM scanners** turn ROM folders into library games named from their filenames, with metadata matched by title, per-platform defaults, per-game overrides, and optional smart filtering (prototypes, betas, demos, hacks, bad dumps) with region/revision/format variant grouping (#217). RomM games can also match by their server-supplied ROM hashes.
- **Controls, mapping, cheats, and DAT verification**: per-game **Controls at a glance** diagrams and combos (#215), per-system and per-game visual RetroPad button remapping writing RetroArch `.rmp` files (#214), Libretro `.cht` cheats on the game page that automatically switch RetroAchievements from hardcore to softcore when enabled (#216), and read-only offline No-Intro/Redump/MAME `.dat` verification (#218).
- **Profiles** set each emulator's arguments, and launches add fullscreen flags in console mode.
- **BIOS** files missing for a platform come from your RomM server's firmware.
- **RomM servers** are a library source: their ROMs, artwork and metadata sync into the library, and ROMs download on demand. Servers can be the same on your other devices, but each device signs in on its own: a server without a sign-in here, or whose sign-in the server refused, says so and offers Sign in, and waits for it instead of retrying in the background.
- **Emulator saves** are found from each definition's save rules.

### 4.7 Web games

- The Library's **Web** tab holds games that run in a web page, shown as a mosaic. **Add web game** takes a page address and nothing else.
- Web games get artwork from their page and the usual metadata matching. Without store ids or another match, a single exact title match on IGDB supplies details and artwork even when the page offers no pictures. Ambiguous titles stay unmatched; tiles without artwork always show their title.
- Web games play in Caskade's own game window, so playtime counts, console mode is fullscreen and the guide button works.
- **Play offline** (Linux): a guided capture saves the game and its files into a storage location, without the site around it, its ads or its trackers, and checks that it plays with no network.
- Pages that fetch the player as HTML and put it in a temporary Blob iframe are saved with the original player as their start page, including Unity wrappers.

### 4.8 Fan ports

Game pages show fan decompilations, recompilations and source ports of that game (from Decomp Buddy's plans), matched by platform and IGDB id or title. Installing one adds it to the same game as another release, using your ROM where the port needs one.

### 4.9 Store accounts and the Store

- **Steam, GOG and Epic accounts** import the complete owned library, including uninstalled games, which appear in Ready to Install. Install opens the store's launcher, and Caskade picks up the copy when it lands.
- Play time the stores report is imported (never, for new games only, or always).
- Sign-ins are kept encrypted on this device and never backed up or synced. Disconnect signs out and keeps the library; removing an account previews what goes and keeps anything installed or owned another way.
- **The Store** browses IGDB's catalog and links to stores. It sells nothing. When the same error prevents both release shelves and the results grid from loading, one Try again action retries all three. A partial failure leaves the other results available. A new search supersedes any pending retry so a late response cannot replace the new results.

### 4.10 Achievements

Read-only achievement progress for Steam, GOG, Epic and RetroAchievements (emulated games, linked by a verified ROM hash, hardcore and softcore apart). The game page lists them with rarity, hides spoilers, and announces new unlocks after a session. Each store account's achievements stay its own.

### 4.11 Devices and sync

A household's devices pair once and then keep in step directly, with no server and no internet needed on a local network.

- **Pairing** by a short code or a single-use link (copyable or shown as a QR code), accepted by an admin. Only admins pair.
- **Library sync**: games, edits, collections, favourites, play sessions (with the device each was played on), accounts and settings, merged field by field. Paths, folders, emulators, store sign-ins and caches never leave a device. Each settings section can be kept to this device. New handhelds and TVs start in console mode.
- **Saves** follow the player: after each session a game's saves are kept as versions (from the Ludusavi manifest or emulator rules, mapped into a Wine or Proton prefix where needed), sent to the other devices, restored before play, and browsable on the game page.
- **Playing elsewhere**: a game running on another device shows as such, and Play warns before starting it twice.
- **Copies**: a game installed on one device can be copied to another over the local network, as an independent install. A web game's offline copy arrives as that game's offline copy; one that plays from its page has nothing to copy. Downloads a nearby device already has come from it instead of the internet.
- **Other devices' games** show on the game page, with copy and stream offers. Offline wakeable paired devices and sleeping streaming hosts can also be woken directly from **Settings → Devices** and **Settings → Streaming**.
- **Backups kept on a paired device**, restorable on a fresh install.
- **Set up from another device**: choose a paired device or pair a new one. Setup distinguishes a fresh sync from a cached library and offers compatible games, including portable ROMs. It checks the space required on each disk and lets the user retry unqueued games.
- **Emulators across devices**: a preferred emulator missing here is offered for install, and emulator configuration can follow.
- Relays are used only when allowed and nothing direct works, and never for game files. Never use relays turns them off.

### 4.12 Sharing a game once

Share with someone… gives a game to a person outside the household through a link (and a QR code in console mode) that expires and can be stopped at any time. The recipient installs it from the sharer and the share's other recipients at once.

### 4.13 Streaming

Play a game installed on another device in the house, streamed over the local network.

- **Hosting** is one switch per device (and one administrator prompt). Caskade installs, configures, updates and repairs the streaming host itself, publishes the device's games to it with their covers, and runs it only while Caskade runs.
- **Clients** install the streaming client on the first stream, without asking.
- **Pairing** with a code entered in Caskade on the host, or automatically between devices already paired through sync.
- **Stream from <device>** on the game page and in the game menu. A sleeping host is woken (Wake-on-LAN), a host busy with another game asks before stopping it, and End stream is in the guide menu.
- Stream quality is a per-device setting. Playtime counts on the host.
- The user never sees the underlying programs (Sunshine and Moonlight), their windows or their settings, except on a phone.
- **Phones** stream through their own Moonlight app, from the companion app's **Stream to this phone** on a game page. On Android it opens the game in Moonlight directly; iOS Moonlight can't be opened from another app yet (moonlight-stream/moonlight-ios#742), so the companion lists the steps there. The four-digit code Moonlight shows while pairing can be entered in the companion, which relays it to the host for an admin.

### 4.14 People

- **Local accounts**: admin or standard, permissions, an age limit, an optional 4–8 digit PIN (a household lock, not data protection), and a switcher. Choosing an account with a PIN automatically focuses the PIN field so typing can start immediately. A library from before accounts starts with one admin and no PIN.
- Collections and some preferences belong to each account. Settings that change the device are admins'.

### 4.15 Activity and notifications

- Jobs show progress, wait for answers, recover after a failure (try again, download again, locate the installer, choose another location) and survive restarts. A download can pause and resume where it stopped, even after a restart (#131); a store's own launcher pauses its downloads itself, and the game page says so. In desktop mode, a downloading job's download folder can be opened from Activity. A failed or cancelled job can be removed from Activity; what it downloaded or installed stays.
- The notification feed keeps finished work, failures, updates found, new games and achievement unlocks, with read state that survives restarts.

### 4.16 Backups

Settings → Backup (admins): back up now, daily or weekly automatic backups with retention, and inspect or restore any backup, applied at the next start. Each backup is verified before it counts. A library that won't open offers Restore from backup…, and `caskade --restore` restores from the command line. An older Caskade opens a library a newer one changed when the changes don't affect it; when they do, it offers Update Caskade, which installs the newest release and restarts.

### 4.17 Making it yours

- **Themes**: four built in: Nexus, the default (dark, sci-fi accents), and three in the spirit of today's console home screens with names of their own: Cobalt (deep cobalt and white), Emerald (near-black and emerald) and Engage (light, white with red and teal); Paper, Ember and more from the add-on catalogue, and any theme folder you add. An accent colour, density, reduced effects and motion, a UI scale, and custom CSS on top. A theme's animated backdrop is drawn on the GPU (#149): layers of gradients, a grid, images or the theme's own shaders, in the theme's and your colours, moving without repainting the window and costing nothing while the window is hidden or minimised. Without a GPU it shows still.
- **Plugins**: WebAssembly backends with the permissions you grant, and optional UI parts (views, game page tabs, menu actions, bulk selection actions, settings). Settings → Plugins installs, updates and removes plugins and themes from a signed catalogue, rolling back a failed update and asking again for any new permission. Official ecosystem plugins cover retro hardware/frontend deployment (MiSTer FPGA, Batocera, ES-DE, RetroPie, SD cards, #227), an opt-in localhost MCP server (#228), opt-in Discord Rich Presence (#229), game manuals & PDF magazines (#230), shareable Gaming Journeys (#231), and side-by-side game comparison (#232).
- **Languages**: the UI, the core's messages and plugins are translatable.

### 4.18 The app itself

- **Caskade updates** are checked every six hours, downloaded and installed only when you press the button, and run after Restart now.
- **Tray icon** with Show and Quit. Closing the window hides it to the tray by default. A second start shows the running window.
- **Startup** (Settings → General): Launch on system startup starts Caskade when you log in, Start minimized keeps that start in the tray with no window, and Open to picks the first view: Home (the default), Library, Collections or the view open when Caskade last quit. Console mode keeps its own start.
- **Settings → Statistics**: CPU, GPU, memory, network and storage use, sampled only while you watch.
- **Self-healing**: a lost web game or video webview reloads, the app restarts itself after a crash (with a cap), interrupted installs and updates finish or roll back at start, and failures say what happened and what to do.
- **First-run setup**: choose the language, a writable games folder, sources, mode and account. Console mode uses the in-app picker throughout. Running setup again preserves discovery, play time and online choices. Automatic discovery waits for completion. Unfinished saves and failed discovery tasks are visible, including failures after opening the library.
- **About**: version, build and renderer details, Open logs folder, Copy system info, terms, privacy policy and third-party licences.

## 5. Planned

### 5.1 Open issues on GitHub

| Issue | What it needs |
| --- | --- |
| [#120](https://github.com/krazyjakee/caskade/issues/120) | Real-hardware checks for closed issues across macOS, Steam Deck (gamescope), Wayland, Windows 11, and Cinnamon (login start, GPU/scroll pacing, screen readers, IME, tray, notarized macOS updates, streaming, L8 real-library idle memory, and paired-device checks). |
| [#177](https://github.com/krazyjakee/caskade/issues/177) | Verify branded Windows NSIS installer (signed + silent install) and branded macOS DMG layout (notarization + stapling) on Windows/macOS runners or release tag (refined icons and Linux `.desktop`/AppStream metadata are landed and verified). |

The procedures for manual hardware checks, grouped by the machines they need, are in [manual checks](manual-checks.md).

### 5.2 Next, not yet filed as issues

Carried over from the retired design plans. Each needs an issue before work starts.

- **macOS**: compile, run and verify the app on a Mac. Streaming clients are in scope there. Hosting waits for Sunshine's own macOS support.
- **Web games**: simple routes for direct files, itch.io and Newgrounds, Ruffle for Flash, stand-ins for ad SDKs, offline bundles on Windows and macOS, RomM's browser games, a pad-to-key mapping and Gamepad API support fed by Caskade's own pad input, and per-game tile sizes in the mosaic.
- **Emulation from plugins**: plugin-supplied emulator definitions and ROM importers (an RPCS3 importer first), with the emulator's details passed to launch interceptors.
- **Plugin metadata providers**: the hook is reserved in the plugin contract but doesn't run.
- **JavaScript plugin backends**: backends are Rust-only for API 0.1. An embedded JS runner behind the same contract is an open question.
- **Untrusted UI plugins**: whether signing and review are enough, or plugin UIs need an isolated tier.
- **Windows hosts' gamepads** depend on ViGEmBus, which is archived. If Windows stops loading it, a signed replacement is needed.
- **Mobile companion app (`apps/caskade-app`)**: Flutter iOS and Android companion app (`krazyjakee/caskade-app`) with a live `iroh` Rust bridge (`flutter_rust_bridge`) speaking `caskade/sync/1` (`Purpose::Control`, implemented in desktop Caskade for state pushes including Wake-on-LAN MACs, opt-in remote power capabilities, live second-screen session context — timer, personal notes with live `UpdateGameNotes` editing, controls, active cheats, achievements, and manuals, #226 — library browsing, remote play/stop, console mode, pad input, view navigation, opt-in remote Sleep/Restart/Shut down, and install requests from a scanned QR code or `caskade://install?url=` link: an HTTP(S) URL or magnet link that waits in the desktop's install requests for its user to confirm, refused when remote control is off or the signed-in account may not install; and, while the desktop hosts streams, its streaming id, each offered game's app name there, and pairing codes relayed from the phone's own Moonlight, entered only for an admin and only when exactly one device waits to pair). Home shows an unreachable paired computer as offline, offers **Try again** and **Wake** where available, and reconnects when the phone regains network access. Cached games remain browsable. If the device list itself cannot load, Home offers a retry within eight seconds.

### 5.3 Decided against

- Backlog and completion tracking, advanced library filters, and custom metadata sources or provider selection.
- Store account adapters beyond Steam, GOG and Epic for now, wishlists, social features, and importing a Playnite database or Playnite plugins.
- A Caskade cloud or account. Sync is device to device.
- Streaming through relays or over the internet.
- Linking or patching GPL programs (Sunshine, Moonlight, emulators). They stay separate programs.
- Telemetry and advertising.
