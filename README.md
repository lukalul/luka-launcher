# luka launcher

A new desktop launcher for luka: Tauri 2 (Rust + the system WebView2) with a Svelte 5 + TypeScript window. It is meant
to replace the Java Swing launcher's look while doing the same work, on the same files: it reads and writes the same
`launcher.properties` and `accounts.properties`, checks the same signed update list, and installs into the same folder
layout, so a player can switch between the two launchers without losing settings, accounts or downloads.

Status: the launcher luka ships today, on Windows and Linux (not code-signed). Licence: GPL-3.0-or-later (LICENSE),
like the rest of luka ([lukalul/luka-client](https://github.com/lukalul/luka-client)). What it connects to:
PRIVACY.md. Parts by others: THIRD_PARTY_NOTICES.md.

## Build and run

Needs Node 20+ with npm, Rust (stable, MSVC on Windows) and the WebView2 runtime (part of Windows 10/11).

```sh
npm install
npm run tauri dev          # window with hot reload (Vite on http://localhost:1420)
npm run tauri build        # release exe (luka.exe) + NSIS installer in src-tauri/target/release/(bundle/nsis/)
npx tauri build --no-bundle  # just the exe
npm run dev                # the window in a plain browser, answering from src/lib/mock.ts (design work)
npm run check              # svelte-check (TypeScript)
cd src-tauri && cargo test # Rust unit tests (signature, properties files, Java options, scrubbing, diagnosis ...)
```

The launcher uses the player's luka folder, `%LOCALAPPDATA%\Luka\luka`, like Luka.exe does for the Java launcher.
For tests point it somewhere else:

| Variable / argument | What it does |
| --- | --- |
| `LUKA_HOME=<dir>` or `--home <dir>` | the luka folder to use (settings, accounts, Java, game files) |
| `LUKA_MANIFEST=<url>` | another update list (HTTPS, or `http://127.0.0.1`/`localhost`); its signature is still checked with the release key |
| `LUKA_DEV_MANIFEST_KEY=<base64 Ed25519 public key>` | a test key a loopback update list may be signed with (like the Java launcher's `-Dluka.devManifestKey`); ignored for any other address |
| `LUKA_OFFER_1211=1` | offers Minecraft 1.21.11 before its release (`dev::OFFER_1_21_11`, the same switch as `GameVersion.OFFER_1_21_11` in the Java launcher) |
| `LUKA_NEXT_SIMULATE=novulkan` | pretends the PC has no Vulkan driver |
| `--moved` | set by the Java launcher after it moved a player here: one welcome notification |
| `LUKA_NEXT_PAGE=home\|news\|settings\|accounts` | opens that screen (screenshots) |
| `LUKA_NEXT_AUTOTEST=play\|signin` | presses Play, or opens Microsoft sign-in, once the window is up (scripted end-to-end runs) |
| `LUKA_MS_TEST_SCOPE=<scope>` | asks Microsoft's sign-in window for that scope; a made-up one makes Microsoft answer at once with an error, which tests that the window catches the answer |
| `LUKA_NEXT_DEMO=<state>` | screenshot states: `toasts` (four notifications stacked), `error` (a long error with Show log), `offline:<text>` (Accounts with the name field filled in, e.g. `offline:ab`), `add:<name>` (adds that offline name through the real path), `switcher` (sidebar account menu open), `about` (Settings scrolled to the end). In `npm run dev` the same works as `?demo=<state>` |
| `LUKA_TEST_UPDATE_JSON=<file>` | `cargo test`: also checks a saved real `update.json` against the release key |

`.testhome/` (git-ignored) is the test folder used during development: an offline account, sound off in
`game/options.txt`, and `-Dluka.discordAppId= -Dluka.noDiscord=true` as Java options so a test game never shows on
anyone's Discord. `tools/capture-window.ps1 -Process luka -Out x.png` saves a picture of the launcher window only
(PrintWindow), never the desktop.

## Code signing policy

See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md). `.github/workflows/build.yml` builds the Windows launcher on GitHub and,
for a version tag, has it signed at SignPath (`signing/signpath-*.xml` are the settings there). `signing/azure.ps1` signs a
build on one's own PC with Azure Artifact Signing instead: `npx tauri build --config signing/tauri.azure.conf.json`.

## Installer, updates and the move from the Java launcher

- **Installer**: Tauri's own NSIS installer (`bundle/nsis/luka launcher_<version>_x64-setup.exe`, served as
  `luka-launcher-setup.exe`): per user (`%LOCALAPPDATA%\luka launcher`, no administrator), luka's icon and version
  information, nothing appended or packed. `src-tauri/nsis/hooks.nsh` adds one thing: with `/MIGRATE` (the move below)
  the old "luka" Start menu and desktop shortcuts are pointed at the new launcher, and uninstalling points them back to
  the Java launcher if it is still there.
- **Update list entry** `nextLauncher` `{version, file, url, sha512}` (signed with the rest of the list). The new
  launcher updates itself from it (`selfupdate.rs`: download, SHA-512 check, the installer runs as `/S /UPDATE /R` and
  opens the new version; a version that did not take is not tried again).
- **Move from the Java launcher** (`NextLauncher.java` in the Java launcher): on Windows, when the list has
  `nextLauncher`, the Java launcher downloads the installer, checks its SHA-512, shows a one-time notice, runs it as
  `/S /MIGRATE`, starts the new launcher with `--moved --home <luka folder>` and closes. Both use the same luka folder,
  so settings, accounts and game files are simply there. If anything fails, the Java launcher stays and tries again a
  day later. Afterwards an old Luka.exe shortcut opens the new launcher (a second start within two minutes opens the
  Java one, in case the new one does not open); if the new launcher is uninstalled, the Java launcher stays for good.
  The Java launcher stays installed: the game's account button still opens it (`-Dluka.launcher`).

## Architecture

```
src/                         the window (Svelte 5, TypeScript)
  App.svelte                 shell: title bar, sidebar, screen transitions, dialogs, notifications
  screens/                   Home (Play), WhatsNew, Settings, Accounts
  components/                TitleBar, Sidebar (+ AccountSwitcher), PlayButton, Segmented, Modal, Dialogs (sign-in, Send logs),
                             Toaster + Toast, OfflineNameField, LogPanel, Avatar (drawn 8x8 head, no skin service)
  lib/api.ts                 typed calls into Rust (+ mock.ts outside Tauri)
  lib/state.svelte.ts        shared state (runes): settings, accounts (add/switch/remove/undo), update list, progress, log
  lib/notify.svelte.ts       notifications: notify({kind, title, detail, action, duration})
  app.css                    design tokens and shared classes
src-tauri/src/               the launcher itself (Rust)
  lib.rs                     Tauri commands, Play/Repair flow, events (progress, game-log, notice, ms-code, ms-status)
  dev.rs                     release switch for 1.21.11 (OFFER_1_21_11) and the test switches
  selfupdate.rs              the launcher's own updates from the list's nextLauncher entry
  manifest.rs                update.json: Ed25519 check with the release key's public half, sequence check, offline copy
  settings.rs props.rs       launcher.properties (Java Properties format), Java options rules
  accounts.rs                accounts.properties (offline names, Microsoft accounts with refresh token); Undo of a removal
                             is kept in memory on this side, so a refresh token never goes to the window
  branches.rs                test versions for chosen accounts: luka's API decides who gets the list and the files (signed in),
                             asked again at every Play; the signed branch list replaces the public one's mods and renderers
  install.rs                 Java runtime, Minecraft + libraries, natives, assets, luka's mods/dependencies/renderer set
  game.rs                    the game's command line (1.8.9, 1.7.10, 1.21.11), start, output, exit
  diagnosis.rs               plain-words problems (ported texts), crash and Windows-block detection, GPU/CPU names
  msauth.rs                  Microsoft device-code sign-in -> Xbox -> XSTS -> Minecraft
  linux.rs                   Linux only: menu entry, videos folder, graphics card names, NVIDIA window fix, background priority
  report.rs scrub.rs         Send logs (zip, secrets and personal details removed) and LogScrub
src-tauri/res/               classpath and Java flag lists for 1.8.9 and 1.7.10 (copied from luka-launcher/res)
```

The window never touches files or the network; it calls commands and listens to events. Every long job runs on a
blocking thread. Game output is scrubbed (LogScrub patterns) before it reaches the window and is sent in 200 ms
batches.

## What is ported (from the Java launcher, `luka-launcher/src/dev/luka/launcher` in lukalul/luka-client)

| Java | Here | Notes |
| --- | --- | --- |
| `Manifests` | `manifest.rs` | same key, same envelope, older `sequence` refused, `manifest.json` cache, 24 h offline grace |
| `Settings` | `settings.rs` | ramMb (default: half the PC's memory, 1-3 GB), renderer (default: Vulkan, or Normal without a Vulkan driver), mcVersion, javaArgs (same split/join/ignore rules and warning), onLaunch, msClientId/msLiveFlow, updateUrl, seenChangelog |
| `Accounts` | `accounts.rs` | same file and keys; read fresh for every change (the game edits it); offline UUIDs match Java's |
| `Installer` | `install.rs` | pinned Java from `javaByOs`/`java` (SHA-256), Temurin then Corretto fallback; Mojang client + libraries (SHA-1, Maven repo order); LWJGL 2 natives; asset index; mods, dependencies, renderer set (SHA-512, mirror fallback); managed-mods.txt, leftovers, twins, retired mods, defaults zip, first-run options; modern (1.21.11) install from Mojang's json + Fabric's profile |
| `GameRunner` | `game.rs` | identical flags and order for 1.8.9/1.7.10 and the modern path (`preferIPv4Stack`, jvmargs, `-Xms/-Xmx`, `-Dluka.*`, `-Dfabric.addMods`, player options with GC swap and `IgnoreUnrecognizedVMOptions`, StackShadowPages); assets download; natives unpack; game logs scrubbed before and after |
| `LauncherFrame.play` | `lib.rs` `run_play`/`after_game` | Vulkan driver check, 45 s Vulkan fallback (starts again with Normal), Windows Smart App Control detection, crash detection (exit code, crash-reports, hs_err), Diagnosis pop-up with Send logs |
| `Diagnosis` | `diagnosis.rs` | all matches and texts |
| `MicrosoftAuth` | `msauth.rs` | both flows (login.live.com with the default id, Entra device code with an own app id), Xbox error texts |
| `LogScrub`, `LogReport` | `scrub.rs`, `report.rs` | same patterns, same parts and limits, same API call (`/v1/report/logs?installId=...&version=...&source=launcher`) |

## Not ported yet

- **Discord status** (`DiscordPresence`/`DiscordIpc`): no `-Dluka.discordState` is passed, so the game runs its own
  Discord status as it does when started without the launcher.
- **NVIDIA profile** (`NvidiaProfile`, the `nvOptimize` setting), **settings backup/sync** (`SettingsBackup`,
  `SettingsSync`, `PrismSync`), **debug sessions** (`DebugSession`), **PackSquash** (resource pack optimizer),
  the **replay editor** and the **Servers** list.
- **The game's account button** opens `-Dluka.launcher`, which must be a jar (cbui starts it with `java -jar ... --accounts`).
  This launcher passes the Java launcher's jar (`%LOCALAPPDATA%\Luka\app\luka-launcher.jar`) when it exists; both share
  accounts.properties. A native `--accounts` mode needs a cbui change.
- `-Dluka.devApi` and `file:` test lists (`Dev.java`); a loopback test list with a test key works (`LUKA_DEV_MANIFEST_KEY`).
- Linux packaging (the Rust code has the Linux paths; only Windows was built and tried).

## Design

The bar: calm, consistent, professional. One picture from the game, dark glass on it, one white button, real
hierarchy, aligned edges, short purposeful motion.

**Window**: a picture taken in luka fills it (`src/assets/scene-*.webp`, one per Minecraft version; pages other than
Play get the soft copy `scene-blur.webp`). Left an 84 px rail: Play, Replays, News, Settings, and the account's head at
the bottom. Play shows the account's character (`Player.svelte`: a 2D canvas, drawn only when the pointer moves), what
is new, the player's own servers and one bar with version, renderer, folder, log and the Play button.

**Colour**: tokens in `src/app.css`; components use tokens only. White is for the one main action of a view (Play, Open
the editor, Sign in). Violet `--accent` marks what is chosen, focus and progress. Glass (`--glass`, `--glass-line`)
only for things that lie on the picture; pages use the plain surfaces.

**Type**: Inter Variable (OFL, bundled via @fontsource), Cascadia Mono/Consolas for paths, codes and logs.
Scale 11 (caption: uppercase, 600, +0.06em) / 12 (hints, descriptions) / 13 (body, controls) / 15 (dialog and
section titles, Play label) / 20 (page titles) / 28 (Play hero). Weights 400 / 500 (controls, labels) / 600 (titles).

**Spacing**: 8 px grid: 4 (icon to label, label to hint), 8, 16, 24, 32, 40, 48. Page padding 24 top, 32 sides.
Controls 32 px high, Play 52. Radius 8 (controls) and 14 (cards, dialogs). Window 1000x620 (min 900x580, max 1400x900).

**Messages**: no message boxes and no status bar. Anything the player should know goes through `notify()` (bottom
right, newest nearest the corner, at most four): info and success close after 4 s, warnings after 6 s, errors stay until
dismissed; hovering pauses them. The kind shows only as a small icon colour; title in one line, detail clamped to two
lines with "Show more"; one optional action (Undo, Retry, Show log). Progress lives on the Play button (and on the
Repair row). The only dialogs are forms: Microsoft sign-in and Send logs.

**Icons**: Lucide only (ISC), 16 px in navigation and buttons, 14 in links, stroke 1.75.

**Motion**: 120 ms for hover and press colours, 180 ms for components (segmented pill, dialog scale 0.98 -> 1,
notification enter, 120 ms leave), 220 ms for page entrances (6 px rise + fade) and the nav marker. Easing `cubic-bezier(0.2, 0, 0, 1)`.
Only progress (spinner, bar) and the 2.4 s "Playing" dot loop. `prefers-reduced-motion` turns every transition and
animation off (CSS tokens and `lib/motion.ts`).

**Words**: sentence case, plain words, no exclamation marks, no emoji. Errors say what happened and what to do.

## Licences

Inter (OFL-1.1, @fontsource-variable/inter), Lucide icons (ISC, @lucide/svelte), Tauri (MIT/Apache-2.0),
Svelte (MIT). The mark `src/assets/logo.png` and `src-tauri/icons/` are luka's own files, used as they are.
