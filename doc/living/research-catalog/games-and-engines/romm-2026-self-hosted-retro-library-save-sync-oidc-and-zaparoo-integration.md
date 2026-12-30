# RomM `5.3`–`5.5.0`: Self-Hosted Retro Library, Cross-Device Save Sync, OIDC & Zaparoo Integration (Late 2026)

- **Slug**: `romm-2026-self-hosted-retro-library-save-sync-oidc-and-zaparoo-integration`
- **Lane**: `games-and-engines` (`lane1-b065`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [Wasm-First PWA Cartridge Delivery for ROC Arcade (Starter)](./wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter.md)
  - [SuperStation One & MiSTer Pi FPGA Hardware Cost Curve (2026)](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)
  - [TIC-80 1.4.1 WebGPU Player & Sokol Wasm (2026)](./tic-80-141-webgpu-player-sokol-wasm-pcm-channel-and-zig-017-2026.md)
  - [WASM-4 & Firefly Zero WebAssembly Fantasy Consoles (2026)](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [STATUS-lane1-b061](../STATUS-lane1-b061.md)

## Executive Summary

**RomM** (ROM Manager, AGPL-3.0) evolved across its `5.3`–`5.5.0` release cycle in late 2026 from a self-hosted web ROM browser into a full multi-device retro library platform supporting **400+ platforms**, **10+ metadata providers** (with hash-first matching via Hasheous), **in-browser play** (EmulatorJS, Ruffle, js-dos, PICO-8, EasyRPG), **server-side emulator streaming** (PS2, GameCube), **OIDC single sign-on**, and **cross-device save/state synchronization with conflict branching** ([The RomM Project](https://romm.app/), [RomM Docs](https://docs.romm.app/)).

For the **ROC Arcade Catalog (`#28437`)**, `id`, and homelab arcade setups, RomM `5.5.0` provides a battle-tested reference architecture for four hard problems: (1) hash-first game identity independent of filenames, (2) offline-tolerant browser SRAM auto-sync with device-scoped state isolation and conflict-branch pruning, (3) QR-paired handheld/desktop clients (**Argosy** on Android, **Grout** on Linux CFWs, **Playnite**, **RetroArch Cloud Sync**, and **Zaparoo Core `v2.23+`** linking), and (4) hardened self-hosted container security (OIDC session rotation, authenticated feeds, strict `known_hosts` push-pull SSH).

## Architecture & Evolution (`4.0` -> `5.3` -> `5.5.0`)

### 1. Hash-First Library & Custom Structure (`5.3+`)

- **Hash-based matching**: RomM `5.x` matches ROMs primarily on file hashes (with **Hasheous** requiring no account/API key via `HASHEOUS_API_ENABLED=true`) plus IGDB, ScreenScraper, LaunchBox, MobyGames, SteamGridDB, and RetroAchievements, supplemented by binary title-ID extraction for unhashed platforms (`#3925`) so renamed/moved files keep their saves and collections ([RomM Servers@Home Wiki](https://wiki.serversatho.me/romm), [RomM 5.3.0-alpha.1 Release Notes](https://winterflow.io/catalog/romm/releases/5.3.0-alpha.1/)).
- **Explicit `filesystem.structure`**: RomM `5.3` dropped legacy automatic "Structure B" (`{platform}/roms/`) detection and refuses to start without an explicit `filesystem.structure` block in `config.yml`, preventing accidental empty-library wipes when mounts fail.
- **Physical & patched media**: Supports physical cartridges/discs (added by name or barcode), walkthroughs, a Jukebox soundtrack player, and an on-the-fly **IPS/BPS ROM patcher** that applies hacks/translations without mutating original ROMs ([RomM Open Source Alternatives](https://www.opensourcealternatives.to/item/romm)).

### 2. Cross-Device Save & State Sync (`5.5.0`)

RomM `5.5.0`'s save-sync model separates portable battery/SRAM **saves** from core-specific **save states** ([RomM 5.5.0 Saves & States Docs](https://docs.romm.app/5.5.0/using/saves-and-states/)):

- **Automatic browser SRAM sync**: `emulatorjs.auto_save_sync` (enabled by default in `5.5.0`) watches browser emulator SRAM and uploads the full save file seconds after each write, plus a final flush on exit with navigation confirmation.
- **Offline resilience & account isolation**: If the server is unreachable or rejects an upload, the browser holds the save (with its captured screenshot) locally under the signed-in account—preventing cross-user leakage on shared browsers—and displays a "kept for later" notice until retry succeeds.
- **Cross-device state safety**: On launch, the picker defaults to the newest compatible save/state and **skips save states written by other devices** (because different emulator cores/versions often cannot load each other's raw states) unless no other save exists.
- **Snapshot retention & race branching**: Configured in `env.template` (Dec 14, 2026) via `SNAPSHOT_RETENTION=10` (newest-first per save channel; current and pinned snapshots always preserved) and `SNAPSHOT_BRANCH_LIFETIME_DAYS=30` (pushes that lose a concurrent sync race are kept as a branch for 30 days before hourly pruning unless pinned) ([RomM `env.template`](https://github.com/rommapp/romm/blob/master/env.template)).
- **Push-pull & cross-emulator conversion**: Supports scheduled SSH/FTP push-pull sync (`ENABLE_SYNC_PUSH_PULL`) with strict `[host]:port` `known_hosts` enforcement (`#5460`) and cross-emulator save format conversion (`#5198`, `#5694`) ([RomM GitHub Releases](https://github.com/rommapp/romm/releases)).

### 3. In-Browser Play, Streaming & Client Ecosystem

| Client / Runtime                                           | Target                                      | Capabilities                                                                                                                          |
| ---------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| **EmulatorJS / Ruffle / js-dos / PICO-8 / EasyRPG**        | Any browser (Wasm)                          | Zero-install play, EmulatorJS Netplay rooms, automatic SRAM save sync, per-platform `default_cores`                                   |
| **Server Emulator Streaming (`webstation`)**               | Browser from server                         | Streams PS2 / GameCube from containerized emulators (`5.3` one-entry-per-container config), pulling saves/memory cards back into RomM |
| **Argosy** (`@tmgast`)                                     | Android handhelds (Anbernic, Retroid, Odin) | Gamepad-first UI, QR code pairing, on-demand downloads, achievements, automatic save sync                                             |
| **Grout** (`@BrandonKowalski`)                             | Linux handheld CFWs (muOS, Knulli, ROCKNIX) | Wireless ROM/art/BIOS download and automatic save sync                                                                                |
| **Playnite / LaunchBox / RetroArch Cloud Sync / RommDeck** | Windows, Steam Deck, RetroArch              | Library import, bi-directional save sync, emulator profiles                                                                           |
| **Zaparoo Core (`v2.23+`)**                                | MiSTer, SteamOS, Linux/handhelds            | Physical NFC token linking to RomM collections                                                                                        |

## Failure Modes, Security Hardening & Trade-Offs

1. **Full-save upload amplification**: Because `emulatorjs.auto_save_sync` uploads the _entire_ save file on every SRAM write, games that write SRAM continuously can create heavy traffic on multi-user instances; operators must disable `emulatorjs.auto_save_sync: false` instance-wide if needed ([RomM 5.5.0 Saves & States Docs](https://docs.romm.app/5.5.0/using/saves-and-states/)).
2. **Operational & security hardening (`5.5.0`)**:
   - **OIDC & sessions**: `OIDC_AUTH_PARAMS` validates against overriding managed OIDC parameters (`#5649`); password accounts colliding on email return `403` without auto-linking (`#5815`); logins rotate session IDs and delete prior sessions (`#5630`); `AUDIT_LOG_RETENTION_DAYS=90` tracks plays/downloads/account changes.
   - **Container & feed hygiene**: `/api/feeds/tinfoil` now enforces auth (`#5344`); console encryption keys were stripped from images (`#5868`/`#5869`); `s6-overlay` runs as PID 1 (`#4019`, rejecting `--init` and requiring `exec` on `/run` for read-only rootfs); strict `config.yml` dictionary validation (`#5737`).
   - **Database gotcha**: Existing shared MariaDB instances with binary logging enabled require `log_bin_trust_function_creators = 1` or `GRANT BINLOG ADMIN` for trigger DDL migrations ([RomM Servers@Home Wiki](https://wiki.serversatho.me/romm)).
3. **AGPL-3.0 license boundary**: RomM's core server is **GNU AGPLv3** (umbrella clients vary across GPLv3/MIT). Any ROC Arcade or `id` integration must interact strictly over RomM's HTTP REST/WebSocket API or re-implement concepts cleanly without copying AGPL server code into permissive crates.
4. **Evidence vs. speculation**: Feature set, `5.3`–`5.5.0` release behaviors, `env.template` keys, PR numbers (`#3925`, `#4019`, `#5198`, `#5344`, `#5460`, `#5630`, `#5649`, `#5694`, `#5737`, `#5815`, `#5868`), and client names are verified directly from RomM docs, GitHub releases, and `env.template`. Production benchmark numbers for concurrent `webstation` PS2 streaming sessions were not published in primary sources and remain unverified.

## Cross-Platform, Wasm & Android Implications

- **Android**: QR-code device pairing + gamepad-first browsing (**Argosy**) proves a clean UX pattern for pairing the `id` Android app or a ROC Arcade Android shell to a self-hosted homelab/Launchpad library without typing OIDC URLs on a D-pad.
- **Wasm / PWA**: Account-scoped browser IndexedDB hold-for-retry (`kept for later`) with screenshot metadata is directly transferable to our Wasm-first ROC Arcade PWA cartridge runner.

## Concrete Relevance to Our Projects

- **ROC Arcade Catalog (`#28437`)**: Adopt RomM's three core save-sync invariants in the ROC Arcade cartridge runtime: (1) separate portable SRAM saves from core-specific save states and never auto-load another device's raw state, (2) preserve losing concurrent sync pushes as time-bounded conflict branches (`30` days / pinned) instead of silent LWW overwrites, and (3) hash-first cartridge identity rather than filename parsing.
- **`id` & `Fleet` / Homelab**: RomM's QR-code device pairing + OIDC (`Authelia`/`Authentik`/`Keycloak`) + Zaparoo NFC linking is a strong homelab arcade control-plane model; we can expose ROC Arcade Wasm cartridges alongside retro ROMs or mirror RomM's REST/save-channel semantics over `id` + Iroh blobs.

## Newly Queued Follow-Ups (`lane1-b066+`)

- `sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026` (`r2` candidate — SDL3_mixer `3.2.6` API rewrite, tracks, DSP effects, offline memory-buffer mixing).
- `muos-knulli-rocknix-2026-linux-handheld-cfw-and-grout-zaparoo-support` (`r2` candidate — Allwinner H700/Snapdragon Linux CFWs, boot times, BT/HDMI, Grout & Zaparoo support).
- `godot-46-47-2d-webgpu-gdextension-late-2026-refresh` (`r2` refresh candidate).

## Citations

- [The RomM Project](https://romm.app/)
- [RomM Documentation — Introduction](https://docs.romm.app/)
- [RomM `5.5.0` Documentation — Saves & States](https://docs.romm.app/5.5.0/using/saves-and-states/)
- [RomM GitHub Releases (`rommapp/romm`)](https://github.com/rommapp/romm/releases)
- [RomM `env.template` (`rommapp/romm`, Dec 14, 2026)](https://github.com/rommapp/romm/blob/master/env.template)
- [RomM 5.3.0-alpha.1 Release Notes (WinterFlow.io)](https://winterflow.io/catalog/romm/releases/5.3.0-alpha.1/)
- [RomM Deployment & Troubleshooting Guide (Servers@Home Wiki, Nov 4, 2026)](https://wiki.serversatho.me/romm)
- [RomM Overview & Ecosystem Summary (Open Source Alternatives, Dec 17, 2026)](https://www.opensourcealternatives.to/item/romm)
