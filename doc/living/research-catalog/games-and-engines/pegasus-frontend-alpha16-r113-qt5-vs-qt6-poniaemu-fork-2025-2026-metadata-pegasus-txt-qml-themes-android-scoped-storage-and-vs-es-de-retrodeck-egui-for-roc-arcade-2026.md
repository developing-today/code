# Pegasus Frontend (`mmatyas/pegasus-frontend`, `Alpha 16 r113`, Qt 5.15 vs. Qt 6 / `PoniaEmu` Fork in 2025–2026): Declarative `metadata.pegasus.txt`, QML Themes, Android Scoped Storage `{file.uri}` Friction, and Comparison vs. `ES-DE`, `RetroDECK`, and `egui` for ROC Arcade

- **Catalog lane:** Lane 1 — Games & Engines (`#28437` ROC Arcade Catalog)
- **Status:** Living research brief (2026-Q4 baseline, verified 2027-01-01)
- **Primary sources:**
  - [Pegasus Frontend Docs — Metadata Files (`metadata.pegasus.txt`)](https://pegasus-frontend.org/docs/user-guide/meta-files/), [Asset Searching](https://pegasus-frontend.org/docs/user-guide/meta-assets/), & [Installing Themes](https://pegasus-frontend.org/docs/user-guide/installing-themes/)
  - [`mmatyas/pegasus-frontend` GitHub Issue Tracker (2025–2026: `#1167` Qt 6 Port, `#1196` `PoniaEmu` Qt 6 Fork, `#1185` Dual-Screen, `#1159` HDR, `#1152` Android Launching)](https://github.com/mmatyas/pegasus-frontend/issues)
  - [`mmatyas/pegasus-frontend` `#1159` (Windows HDR / Qt 5 Limitation)](https://github.com/mmatyas/pegasus-frontend/issues/1159), [`#1142` (Qt 5.15 QML Modules & Multi-Assets)](https://github.com/mmatyas/pegasus-frontend/issues/1142), & [`#1152` (Android App `am start` Launching)](https://github.com/mmatyas/pegasus-frontend/issues/1152)
  - [Emu-France Frontend Tracker (`Pegasus Frontend Alpha 16 r113`, Nov 7, 2026)](https://www.emu-france.com/utilitaires/24-utilitaires-multi-systemes/294-interfaces-utilisateur-gui-frontends/)

## 1. Executive Summary

**Pegasus Frontend** (`mmatyas/pegasus-frontend`, GPL-3.0) is a cross-platform, controller-first game launcher built in **C++ with Qt/QML**, targeting Linux (native and Flatpak), Windows, macOS, Raspberry Pi, Steam Deck, and Android. Unlike frontends that rely on XML system/gamelist schemas and built-in media scrapers (`ES-DE`), Pegasus decouples presentation completely via **scriptable QML themes**, ingests existing third-party libraries (EmulationStation, Steam, GOG, Android apps), and introduces a clean, human-editable plain-text catalog schema (**`metadata.pegasus.txt`**).

Across 2025–2026 (rolling `Alpha 16 r113` builds through November 2026), Pegasus illustrates both a **great catalog-schema design** and a **severe UI-toolkit maintenance bottleneck**:
- **What Pegasus gets right:** Its flat `key: value` `metadata.pegasus.txt` format (supporting multi-directory collection merging, per-collection `launch:` command templates, multi-asset declarations, and explicit `{file.path}` vs. Android `{file.uri}` placeholders) is far cleaner to generate from Nix/Git/CI pipelines than `gamelist.xml`, and its **GPL-3.0 open-source Android build** contrasts with `ES-DE`'s paid, partially closed-source Android release.
- **Where Pegasus stalls in 2026:** Upstream remains pinned to **Qt 5.15** (`#1167` Qt 6 port opened Sep 2025 remains slow-moving, prompting the community **`PoniaEmu` Qt 6 fork** in Dec 2026, `#1196`), causing Windows HDR issues (`#1159`), missing modern QML modules (`#1142`), Android Home-launcher crashes (`#1139`/`#1140`), and no native dual-screen support (`#1185`) or built-in scraper (`#1162`).

For **ROC Arcade Catalog (`#28437`)**, we should **not** build our launcher on Qt 5/QML or GPL-3.0 Pegasus, but we *should* borrow Pegasus's **declarative multi-file metadata merging**, **explicit launch-command templating**, and **content-URI vs. file-path separation** inside our own Rust/Wasm/Android catalog shell.

## 2. Architecture: `metadata.pegasus.txt`, Providers, and QML Themes

### Declarative Plain-Text Metadata (`metadata.pegasus.txt`)
Pegasus scans configured game directories (and `<config dir>/metafiles`) for `metadata.pegasus.txt`, `metadata.txt`, or `*.metadata.pegasus.txt`. Each file consists of sequential `collection:` and `game:` blocks with `key: value` pairs (supporting multi-line descriptions, multiple `files:` / `ignore-file:` entries, and multiple `assets.<type>:` images per game):
- **Cross-directory collection merging:** Any two metadata files declaring the same `collection:` name merge seamlessly into one logical collection—ideal for combining local ROM/cartridge directories, SD cards, and synced libraries without rewriting a monolithic catalog file.
- **Asset auto-discovery fallback:** When `assets.box_front`, `assets.logo`, etc. are omitted, Pegasus automatically resolves `<dir>/media/<gamename>/` by either game title or filename stem.
- **Pluggable data providers & scan caching:** Pegasus can import games directly from EmulationStation, Steam, GOG, and installed Android apps (each toggleable under Settings), and caches game metadata between scans (`backend: cache game metadata between scans`, commit `7334033`) to keep startup snappy.

### Scriptable QML Theme Engine
Rather than hardcoding fixed carousel/grid views, Pegasus exposes collections, games, and asset lists to **QML themes** (`~/.config/pegasus-frontend/themes/` on Linux, Flatpak `~/.var/app/org.pegasus_frontend.Pegasus/...`, Android `Android/data/org.pegasus_frontend.android/files/...`). This enables radical UI skins (console dashboards, arcade attract modes, handheld grids), but tightly couples the entire theme ecosystem to the host Qt/QML version.

## 3. 2025–2026 Operational Caveats & Failure Modes

1. **Qt 5.15 Technical Debt & Fork Pressure (`#1167`, `#1159`, `#1196`):** Staying on Qt 5.15 into late 2026 breaks Windows HDR rendering (`#1159`), restricts theme authors from newer QML modules (`#1142`), and triggered the December 2026 **`PoniaEmu` Qt 6 fork** (`#1196`).
2. **Android Scoped Storage (`API 30+`) & Intent Fragmentation:** On Android 11+, Pegasus cannot grant filesystem permissions to child emulator apps; launch templates must manually choose between raw `{file.path}` and Android content URIs `{file.uri}`, which breaks across emulators with inconsistent URI handling (`#1136` Dolphin, `#1158` Azahar/melonDS). Native Android apps require manual `am start --user 0 -n <pkg>/<activity>` templates (`#1152`), and setting Pegasus as the Android Home launcher triggers crashes (`#1139`/`#1140`).
3. **High Onboarding Friction (`#1162`):** Because Pegasus ships **no built-in metadata/media scraper** and relies on external tools (e.g., Skraper) or hand-written `metadata.pegasus.txt` files, non-technical users consistently report steeper setup friction than `ES-DE` or `RetroDECK`.
4. **GPL-3.0 Licensing Boundary:** Pegasus is fully GPL-3.0 across desktop and Android—great for end-user freedom, but incompatible with static embedding inside permissive MIT/Apache-2.0 ROC Arcade host binaries.

## 4. Comparative Matrix for ROC Arcade Catalog (`#28437`)

| Frontend / Shell | Stack & License | Catalog Schema | Android & Dual-Screen (2026) | Best Role / Lesson for ROC Arcade |
| --- | --- | --- | --- | --- |
| **Pegasus Frontend (`Alpha 16 r113`)** | C++ / Qt 5.15 + QML (GPL-3.0 everywhere; `PoniaEmu` Qt 6 fork) | `metadata.pegasus.txt` (`key: value`, multi-file merge) | Free/OSS Android, `{file.uri}` vs `{file.path}` friction, no built-in dual-screen (`#1185`) | **Schema reference:** clean plain-text multi-file catalog & launch templates; avoid Qt 5 dependency |
| **`ES-DE 3.3–3.5.0`** (`[ES-DE 3.3–3.5.0](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)`) | C++ / SDL (MIT desktop; paid/partially closed Android) | `gamelist.xml` + `es_systems.xml` + built-in scraper | Polished Android + official Dual-Screen Companion app | Benchmark for turnkey UX, scraping, and dual-screen handheld ergonomics |
| **`RetroDECK` / `Batocera v44`** (`[RetroDECK 0.9–0.10](./retrodeck-09-to-01010b-2025-2026-layered-flatpak-component-sub-sandboxes-es-de-portmaster-and-appliance-packaging-for-roc-arcade-2026.md)`, `[Batocera v43–v44](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)`) | Flatpak sub-sandboxes / Immutable Linux appliance (ES-DE shell) | Preconfigured unified directories + controller profiles | Linux/Steam Deck/x86/SBC appliance focus (no Android) | Blueprint for zero-config cabinet & handheld appliance packaging |
| **`egui 0.38`** (`[egui 0.35–0.38.1](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)`) | Pure Rust (MIT/Apache-2.0) | Custom app-defined (TOML/JSON/SQLite) | Native Rust + Wasm + Android + AccessKit + `egui-mcp` CI | Primary candidate for ROC Arcade's own cross-platform Rust launcher shell |
| **`RomM` + `Zaparoo v2.25`** (`[RomM 2026](./romm-2026-self-hosted-retro-library-save-sync-oidc-and-zaparoo-integration.md)`, `[Zaparoo Core v2.25](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)`) | Web server + NFC ZapScript daemon | Self-hosted DB + NFC token bindings | Cross-device web sync + physical NFC cartridge launch | Ideal companion layer for `homelab`/`id` library sync and physical cabinet tokens |

## 5. Concrete Takeaways for ROC Arcade (`#28437`)

1. **Adopt Pegasus's multi-file collection-merging pattern in ROC Arcade manifests:** Allow per-directory or per-cartridge plain-text manifests (TOML/YAML/key-value) to merge cleanly into shared collections by collection ID, with scan-result caching between launches.
2. **Never bake a heavy C++ toolkit (Qt 5/6) into the ROC Arcade shell:** Keep our launcher in **pure Rust (`egui` / `Bevy` / `SDL3`)** so one codebase targets desktop, Linux cabinets, Android, and WebAssembly without Qt-version theme lock-in or GPL-3.0 boundaries.
3. **Design Android storage & launching around Content URIs from day one:** Because ROC Arcade cartridges run inside our own host runtime (unlike external emulators with mismatched `{file.path}` vs `{file.uri}` expectations), ingesting cartridges via Android Storage Access Framework (`DocumentFile` / Content URI streams) avoids Pegasus's cross-app permission chasm entirely.
