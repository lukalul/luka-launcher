# Third-party notices

The luka launcher is GPL-3.0-or-later (see LICENSE). It is built with, and its programs contain, these parts by others,
each under its own licence:

| Part | Licence | Where |
| --- | --- | --- |
| Tauri, its plugins and its NSIS installer template | MIT or Apache-2.0 | https://tauri.app |
| Svelte | MIT | https://svelte.dev |
| Inter (font, bundled into the window) | SIL Open Font License 1.1 | https://rsms.me/inter, via @fontsource-variable/inter |
| Be Vietnam Pro (font of the replay editor, bundled into the window) | SIL Open Font License 1.1, text in src/assets/fonts/OFL.txt | https://github.com/bettergui/BeVietnamPro |
| Lucide icons | ISC | https://lucide.dev, via @lucide/svelte |
| Rust crates (serde, serde_json, reqwest, ed25519-dalek, sha1/sha2/md-5, base64, hex, zip, flate2, fancy-regex, uuid, chrono, tar, windows-sys, rfd) | MIT and/or Apache-2.0 (zip: MIT) | crates.io; the full list with versions is in src-tauri/Cargo.lock |
| NSIS (the installer) | zlib/libpng licence and others | https://nsis.sourceforge.io |
| WebView2 (part of Windows; the installer fetches Microsoft's bootstrapper only when it is missing) | Microsoft's licence | https://developer.microsoft.com/microsoft-edge/webview2 |

The luka mark (`src/assets/logo.png`, `src-tauri/icons/`) is luka's own.

The launcher downloads Minecraft from Mojang and mods by other authors from their own pages when a player presses Play;
none of them are part of this repository or its programs.
