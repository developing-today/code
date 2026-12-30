# `exA-Arcadia` (`v1.6.1`) & `JVS`/`JAMMA` Arcade Hardware Standards (2025–2026): 1-Frame I/O, 4-Slot Cartridges, and `60 Hz` Cabinet Contracts

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md](./exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md)
  - [mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [arcade-input-to-photon-latency-budget-for-roc-arcade.md](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
  - [../games-engines/gp2040-ce-rp2040-low-latency-arcade-controller-stack.md](../games-engines/gp2040-ce-rp2040-low-latency-arcade-controller-stack.md)

## 1. Architecture: From Classic `JAMMA` to `JVS`/`JVS'` and `exA-Arcadia`

Commercial arcade cabinets evolved across three generations of hardware contracts:

1. **Classic `JAMMA` (1985)**: Single 56-pin edge connector carrying analog 15 kHz RGB video, mono audio, coin/switch dry contacts, and DC power directly into dedicated PCBs—zero OS latency, zero framing protocol, but brittle wiring and fixed resolution.
2. **`JVS` (JAMMA Video Standard, 1997) & `JVS'`**: Separated the game board from cabinet controls via a daisy-chained RS-485 serial bus (using physical USB Type-A/B connectors carrying RS-485 signaling—not USB HID!) talking to dedicated I/O boards. Standard `JVS` supports up to **`5 m`** daisy-chained cable runs; newer **`JVS'`** extends cable runs up to **`30 m`** ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/)). On Linux/DIY hardware, open-source bridges like **`ModernJVS`** (an `OpenJVS` fork updated for `libgpiod`) emulate JVS I/O boards ([Arcade Emulators Wiki](https://emulation.gametechwiki.com/index.php/Arcade_emulators)).
3. **`exA-Arcadia` (2019–2026, System `v1.6.1`)**: A modern PC-architecture commercial arcade motherboard modeled conceptually on SNK's **Neo Geo MVS**, designed to eliminate the always-online revenue-share DRM of modern Taito NESiCAxLive / Sega ALL.Net systems ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/); [exA-Arcadia Overview](https://grokipedia.com/page/exa_arcadia)).

## 2. Verified Hardware & Operational Specifications (`System v1.6.1`)

- **4-Slot Cartridge Architecture**: Up to **4 physical ROM game cartridges** lock into the system board simultaneously, allowing operators to swap titles offline without software reconfiguration; an `Auto Quit` / single-game boot setting supports 1-game cabinets ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/)).
- **1-Frame I/O Latency Contract**: Official support documentation specifies **`Input Lag: 1 Frame`**, with the explicit engineering caveat: _"This only represents the I/O Test not game performance"_—drawing a disciplined boundary between hardware/bus polling latency and per-title game-engine render latency ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/)).
- **Strict `JVS` / `JVS'` Input Boundary**: The system **does not accept direct USB HID controllers**; all player inputs must traverse a compatible `JVS` or `JVS'` I/O board over a fully wired data-grade USB Type-A-to-B cable (charge-only cables fail handshake) ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/)).
- **Single-Output `60 Hz` Display & Physical DIP Switches**:
  - Outputs via HDMI or DVI-D (one active video output at a time; streaming/VS setups require a powered HD-capable splitter matching both monitors' resolution).
  - Supported modes: **`480p`, `720p`, `768p`, `1080p` (recommended native), and `4K` — all strictly at `60 Hz`** (`1440p` is unsupported; `4K60` requires HDMI 2.0 cables; `480p` CRT cabinets require an external HDMI-to-VGA DAC—the covered onboard VGA port is disabled).
  - Audio routes over HDMI/DVI-D _only_ when nothing is plugged into the 3.5 mm stereo line-out at boot.
  - Physical 4-position DIP switches configure hardware orientation/mode before game boot: `DIP 1` = Vertical (`tate`) vs. Horizontal (`yoko`), `DIP 2` = Force `480p` SD vs. HD, `DIP 3` = `180°` screen rotation ([exA-Arcadia System Support](https://exa.ac/en/support/support-system/)).

## 3. Design Trade-Offs & Failure Modes

- **Strengths**: 100% offline operation (no subscription/cloud kill-switch), multi-slot cartridge instant-switching, standardized `60 Hz` + `tate`/`yoko` cabinet contract across 50+ shmups, fighters, and action games (e.g. _DoDonPachi True Death EXA Label_, _Strania EX_).
- **Failure Modes & Constraints**:
  1. **High Commercial Cost**: Hardware kits retail around `~$2,800` USD with individual cartridges at `~$1,300`–`$2,000` USD, pricing out small venues and home enthusiasts ([exA-Arcadia Overview](https://grokipedia.com/page/exa_arcadia)).
  2. **Cable & Audio-Jack Traps**: Charge-only USB cables break JVS polling; plugging in the 3.5 mm jack silently disables HDMI capture audio; unpowered splitters drop sync.
  3. **No Native 120 Hz / VRR**: Locking all video modes to `60 Hz` guarantees predictable arcade timing but forfeits modern 120 Hz/VRR latency reductions.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `exA-Arcadia System v1.6.1` specs from official support docs (`1 Frame` I/O test latency, 4 cartridge slots, `JVS` 5m vs. `JVS'` 30m cable limits, no direct USB inputs, `480p`/`720p`/`768p`/`1080p`/`4K` at `60 Hz`, DIP 1–3 definitions, HDMI-vs-3.5mm audio behavior) and `ModernJVS` (`libgpiod`) bridge.
- **Secondary / Reported Figures**: `~$2,800` kit / `$1,300`–`$2,000` cartridge pricing and "< 5 ms" marketing latency claims are reported by secondary coverage rather than independent high-speed camera measurements.
- **Speculation / Open Questions**: Whether future commercial arcade boards will adopt `120 Hz` / `BFI` (black-frame insertion) natively or remain locked to `60 Hz` `1080p`/`4K` for CRT/LCD parity.

## 5. Relevance to `ROC Arcade` (`#28437`)

- **Cabinet & Cartridge UX Lessons**: `ROC Arcade` can mirror `exA-Arcadia`'s strongest operator ideas in software:
  1. **Explicit I/O vs. Game-Loop Latency Telemetry**: Report host input-poll latency separately from cartridge frame latency in our debug overlay.
  2. **First-Class `tate`/`yoko` + `180°` Orientation Flags**: Expose cabinet orientation (`DIP 1` / `DIP 3` equivalent) in the ROC Arcade cartridge manifest so vertical shmups and tabletop cocktail modes work cleanly on desktop, handheld, and rotated displays.
  3. **Offline Multi-Slot Cartridge Launcher**: Support an offline-first multi-cartridge "4-slot" attract-mode rotation with zero cloud dependency.
- **Next Step**: Draft the ROC Arcade orientation, attract-mode slot, and latency-reporting contract in [exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md](./exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md).
