# Arcade ROM Encryption, Suicide Batteries & Hardware Preservation

- **Slug**: `arcade-rom-encryption-suicide-batteries-preservation`
- **Category**: `topics-concepts`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [CPS-1 / CPS-2 & Neo Geo MVS Arcade Hardware Architecture](./retro-arcade-hardware-cps1-cps2-neogeo-mvs-architecture.md)
  - [Signed Validators & Offline `*` Audit Flags](./signed-validators-offline-audit.md)
  - [Deterministic Replay Overlays](./deterministic-replay-overlays.md)

## 1. Executive Summary

From the late 1980s through the late 1990s, arcade manufacturers tried to defeat bootleg PCBs by encrypting program ROMs on-bus and storing decryption keys inside **battery-backed volatile SRAM** embedded in custom security ASICs or potted CPU modules—most famously **Sega's System 16 / System 18 / System 24 (`FD1089` / `FD1094`)**, **Capcom's CPS-2 (`DL-1525` / `DL-1827`)**, and **Capcom's CPS-3 (`DL-3229` SH-2 security cartridge)**. When the lithium coin cell inevitably depleted after 5–15 years—and official manufacturer battery-replacement programs ended (Capcom ended all CPS-3 support and battery replacements on February 28, 2019)—the SRAM key vanished ("suicide"), turning original hardware permanently unbootable without reverse-engineering intervention. Three decades of preservation work (Andreas Naive's 2007 CPS-3 decryption, MAME's `FD1089`/`FD1094` key reconstruction, Eduardo Cruz / Artemio Urbina / Ian Court's 2016–2018 CPS-2 `CN9`→`DL-1827`→`DL-1525` silicon analysis, and December 2026 netlist/behavioral FPGA CPS-3 cores) prove a foundational design rule for **`ROC Arcade` (`#28437`)** and **`Launchpad`**: **hardware-bound ephemeral keys destroy cultural artifacts; long-term 30+ year offline playability requires open, content-addressed bundles verified by public-key signatures rather than volatile DRM.**

## 2. Architecture, History & Comparative Hardware Security Models

| Platform & Era                             | Security Hardware                                                                                              | Volatile Key Storage & Cipher Structure                                                                                                                                                                     | Suicide Failure Mode                                                                                                                                                                                | Preservation / Revival Milestone                                                                                                                                                                                                             |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Sega System 16 / 18 / 24 (`1985–1990`)** | Hitachi **`FD1089A/B`** & **`FD1094`** (potted 68000 + battery + SRAM)                                         | 8 KB battery-backed SRAM key table inside sealed CPU module; address- and opcode-dependent substitution/XOR decryption                                                                                      | No backup capacitor on `FD1094`; brief power loss during battery swap or cell depletion erases SRAM permanently                                                                                     | MAME team (Chris Hardy, Andreas Naive, Charles MacDonald) dumped/reconstructed per-game `317-xxxx` keys (`fd1089.c`/`fd1094.c`) and enabled unencrypted 68000 conversion kits                                                                |
| **Capcom CPS-2 (`1993–2003`)**             | Custom **`DL-1525`** (68000 decryptor) hidden behind **`DL-1827`** on B-board                                  | **158-bit** volatile security register chain inside `DL-1525` (4 differentiated blocks) fed via `CN9` pins 2–4 → `DL-1827` pins 131/132/69 → `DL-1525` pin 9; 68000 opcode/bus Feistel-style XOR decryption | Battery depletion clears the 158-bit register (and alters GFX port offsets); board boots to solid screen. A small capacitor briefly bridges live battery swaps                                      | April 2016 – May 2018: Eduardo Cruz (_Arcade Hacker_), Artemio Urbina & Ian Court reverse-engineered `CN9`→`DL-1827`→`DL-1525`, enabling factory key reprogramming (`InfiniKey` / battery-free revival) without destructive Phoenix ROM mods |
| **Capcom CPS-3 (`1996–1999`)**             | **`DL-3229`** security cartridge paired with 25 MHz Hitachi `HD6417099` (**SH-2**) + SCSI CD-ROM → Flash SIMMs | Cartridge battery keeps decryption key alive inside `DL-3229`, decrypting SH-2 program fetches on the fly from Flash SIMMs                                                                                  | Depleted cartridge battery bricks the security cart (sole factory exception: _Street Fighter III: 2nd Impact_ writes default keys to dead carts on boot). Capcom ended battery service Feb 28, 2019 | June 2007: Andreas Naive reverse-engineered CPS-3 encryption for emulation; Darksoft SuperBIOS converts carts to standard SH-2; Dec 2026: behavioral/netlist FPGA CPS-3 cores validated against PCB test ROMs                                |

### Deep-Dive Mechanics

1. **Capcom CPS-2 (`CN9` → `DL-1827` → `DL-1525`)**: As documented in Eduardo Cruz's _Arcade Hacker_ silicon die analysis (Part 3, May 2018), Capcom intentionally routed the B-board's `CN9` programming header (pins 2, 3, 4; while pins 1, 5, 6 carry `VCC`, `GND`, and `/Reset`) through the adjacent custom chip **`DL-1827`** (pins 131, 132, 69) purely to obfuscate that **`DL-1525`** (pin 9) was the actual security target holding the 158-bit chained register configuration. Once that serial protocol was recovered, collectors could inject original keys back into dead B-boards without replacing masked ROMs.
2. **Sega `FD1089` / `FD1094`**: Unlike CPS-2 (which decrypts via a compact key schedule), `FD1094` stores an 8 KB state/key table inside a potted epoxy/metal module directly on the 68000 die carrier—and lacks a hold-up capacitor, making live battery swaps perilous without a soldered helper cell. MAME's `0.154` notes highlight how Andreas Naive refactored `fd1094` decryption for invertibility so missing keys (`317-0065`, `317-0059`, `317-0058-05d`) could be reconstructed cleanly alongside original encrypted ROM dumps.
3. **Capcom CPS-3 (`DL-3229` + SH-2 + SCSI CD-ROM)**: CPS-3 added a second failure vector on top of suicide batteries—mechanical SCSI CD-ROM drives loading encrypted game data into 8x16 MiB Flash SIMMs. Modern preservation replaces the failing CD-ROM with `SCSI2SD` and measures exact SH-2 bus/DMA timing via hardware test ROMs, which exposed timing gaps between software emulators (MAME/FBNeo) and Dec 2026 FPGA netlist cores (`Coin-Op Collection` MiSTer/Analogue Pocket).

## 3. Preservation Verification: MAME ROM-Set Integrity (`-verifyroms` & `romcmp`)

MAME's preservation philosophy strictly distinguishes **authentic physical dumps** from **convenience hacks**:

- **Encrypted Primary Sets + Key Files**: Rather than discarding original encrypted ROMs in favor of decrypted "Phoenix" bootlegs, MAME archives exact bit-for-bit dumps of the masked EPROMs/CD-ROMs identified by **CRC32 + SHA-1** digests (verified via `mame -verifyroms <set>` and compared across revisions using `romcmp`), storing the reconstructed key (`*.key`) separately and emulating the hardware decryptor (`DL-1525`, `FD1094`, `DL-3229`) faithfully.
- **Bad-Dump Detection**: As seen in MAME `0.154`'s _Ace Attacker_ audit, comparing SHA-1/CRC32 across board revisions exposes stuck address/data pins (`BAD_DUMP`) that informal decrypted ROM packs silently propagate.

## 4. Failure Modes & Lessons for 30+ Year Offline Software Preservation

1. **Volatile / Server-Tethered Keys Are Time Bombs**: Whether a 3.6 V lithium coin cell (5–15 years) or an online DRM license server (3–10 years), any runtime dependency on a perishable secret guarantees eventual bit-rot and unbootable software.
2. **Opaque Hardware Timing & Undocumented Quirk Loss**: When a chip suicides before die-level or bus-level capture, subtle behaviors (such as CPS-2's GFX port offset changes or CPS-3's `DL-3229` SH-2 bus timing) can be lost permanently.
3. **30-Year Offline Playability Checklist (for `Launchpad` & `ROC Arcade`)**:
   - **Never encrypt public/purchased game payloads with ephemeral hardware-bound keys**; authenticate integrity and provenance with **offline-verifiable public-key signatures** and **content-addressed hashes** (SHA-256 / BLAKE3).
   - **Pin the Runtime / Validator Alongside the Cartridge**: Archive deterministic `Roc`/Wasm cartridge bundles with explicit ABI/WIT version manifests so a 2056 host can execute or emulate the exact 2026 contract without contacting a central server.
   - **Preserve Raw Inputs & Test Vectors**: Just as CPS-3 FPGA cores validate against hardware Test ROMs, ship golden deterministic replay transcripts with every `ROC Arcade` title.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`ROC Arcade` Web Portal)**: Content-addressed, unencrypted Wasm cartridges signed with Ed25519 keys verify in sub-millisecond time in browser WebCrypto/Wasm and remain playable offline via Service Worker / IndexedDB caches indefinitely.
- **Android & Dedicated Cabinets**: Offline-first signed bundles avoid Play Licensing / online-check bricking on air-gapped arcade cabinets or older Android handhelds years after store deprecation.

## 6. Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - Capcom CPS-2 routes `CN9` pins 2–4 through `DL-1827` (pins 131, 132, 69) to `DL-1525` (pin 9), storing **158 security bits** in 4 differentiated blocks ([Arcade Hacker — CPS-2 Silicon Part 3, May 30, 2018](http://arcadehacker.blogspot.com/2018/05/a-journey-into-capcoms-cps2-silicon-part3.html)).
  - MAME `0.154` documents Chris Hardy, Andreas Naive, and Charles MacDonald's `FD1094` / `FD1089` key reconstructions (`317-0065`, `317-0059`, `317-0058-05d`, `317-0027`) and `fd1094` decryption refactoring ([MAME 0.154 Wiki](https://wiki.mamedev.org/index.php/MAME_0.154)).
  - Capcom's CPS-3 used a 25 MHz Hitachi `HD6417099` (SH-2), SCSI CD-ROM, Flash SIMMs, and `DL-3229` battery-backed security cartridge; Capcom ended official CPS-3 technical support on March 31, 2015 and battery replacements on February 28, 2019; Andreas Naive reverse-engineered CPS-3 encryption in June 2007; _Street Fighter III: 2nd Impact_ was the sole title writing default keys to dead cartridges on boot ([Wikipedia: CP System III](https://en.wikipedia.org/wiki/CP_System_III), [CP System III Spec](https://ultimatepopculture.fandom.com/wiki/CP_System_III), [Coin-Op Collection CPS-3 FPGA Release, Dec 13, 2026](https://www.patreon.com/atrac17/posts/coin-op-present-178070412)).
  - MAME includes `romcmp` and `-verifyroms` CLI verification tools for ROM-set integrity ([MAME Command-line Docs](https://docs.mamedev.org/commandline/commandline-all.html)).
- **Community Reports**:
  - `FD1094` modules lack a hold-up capacitor during live battery swaps, unlike CPS-2's brief capacitor bridge ([Neo-Geo Forums Hardware Care](https://www.neo-geo.com/forums/index.php?threads/sega-system-18-care-suicide-battery-question.185955/)).
  - Dec 2026 FPGA CPS-3 cores (`Coin-Op Collection`) report closer SH-2 bus and DMA timing parity to original `95682A-2` PCBs than MAME/FBNeo ([Coin-Op Collection CPS-3 Release](https://www.patreon.com/atrac17/posts/coin-op-present-178070412)).
- **Speculation / Design Guidance**:
  - Applying MAME's "archive authentic raw bytes + separate verifiable metadata/keys" principle to 30-year `Launchpad` / `ROC Arcade` archival bundles is an architectural recommendation for `developing-today/code`, not an external empirical benchmark.

## 7. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`ROC Arcade` (`#28437`) & `Launchpad`**: Every `ROC Arcade` cartridge and `Launchpad` package must be **content-addressed, unencrypted at rest for public distribution, and signed with offline-verifiable keys** (see [`signed-validators-offline-audit.md`](./signed-validators-offline-audit.md)). Never gate local playability on a live server heartbeat or volatile device-bound key.
- **`id`**: `id`'s content-addressed blob store (`Iroh` / BLAKE3) naturally mirrors MAME's immutable digest verification—allowing any peer 30 years from now to verify a cartridge and its golden replay transcript bit-for-bit.
- **`Roc`**: Pure, deterministic `Roc` game cores paired with pinned host ABI specs eliminate the undocumented hardware-quirk drift that made CPS-2/CPS-3 preservation take decades.
- **`Super` & `Fleet`**: Homelab `Fleet` mirrors can pin and seed signed `ROC Arcade` archives indefinitely via `Super`-managed content-addressed storage without license-server decay.

## 8. Primary Citations

1. [Arcade Hacker (Eduardo Cruz) — A Journey Into Capcom's CPS2 Silicon, Part 3 (`CN9` → `DL-1827` → `DL-1525` 158-Bit Security Registers, May 30, 2018)](http://arcadehacker.blogspot.com/2018/05/a-journey-into-capcoms-cps2-silicon-part3.html)
2. [MAMEDEV Wiki — `MAME 0.154` (`FD1094` / `FD1089` Key Reconstructions & `BAD_DUMP` Audits)](https://wiki.mamedev.org/index.php/MAME_0.154)
3. [Wikipedia — CP System III (Official Support & Battery Replacement End Date: Feb 28, 2019)](https://en.wikipedia.org/wiki/CP_System_III)
4. [Coin-Op Collection — Capcom Play System III Behavioral/Netlist FPGA Core (`DL-3229` SH-2 Encryption & PCB Timing Benchmarks, Dec 13, 2026)](https://www.patreon.com/atrac17/posts/coin-op-present-178070412)
5. [MAME Documentation — Universal Command-Line Options (`-verifyroms` & `romcmp`)](https://docs.mamedev.org/commandline/commandline-all.html)
