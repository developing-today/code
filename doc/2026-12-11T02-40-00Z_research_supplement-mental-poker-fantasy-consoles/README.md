# Hidden-Information Fair Play & Fixed-Capability Fantasy Console Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md` — §2.5 (Solving Hidden Information & Fair Randomness Across Local-First P2P AND Heavy Hubs) and §3 (Emulators & Fantasy Consoles as Fixed-Capability Platform Hosts, `IDEA-0453`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced protocol details and concrete ID design annotations (`F1`–`F3`).

## 1. Cryptographic Fair Play: Mental Poker vs. Commit-Reveal + ECVRF (`RFC 9381`)

Track F §2.5 splits hidden-information games (`poker`, `hearts`, `bridge`, `battleship`, `liars-dice`, `codenames`) into **Tier A** (host-mediated `view_for` projection + post-hand seed reveal) and **Tier B** (trustless cryptographic fair play). Primary specifications clarify why Tier A must remain the default and exactly which primitives belong in Tier B:

### 1.1 Classic Mental Poker Pitfalls

In the original Shamir–Rivest–Adleman (SRA) [Mental Poker](https://en.wikipedia.org/wiki/Mental_poker) commutative-encryption construction:

- **Quadratic-residue leakage**: Naive modular-exponentiation SRA leaks quadratic residuosity bits of card indices unless paired with careful subgroup selection or modern curve-based zero-knowledge shuffle proofs.
- **Liveness fragility under churn**: Every seated player holds decryption keys for every other player's dealt cards; if a single player disconnects mid-hand without publishing their decryption shares, the entire hand stalls or aborts.
- **Latency scaling**: Sequential $O(N)$ shuffle/encryption rounds per deal work for 2–6 players on low-latency links but degrade quickly over high-jitter mobile or relay-only peers.

### 1.2 Verifiable Random Functions (`RFC 9381` ECVRF) & Commit-Reveal

[RFC 9381 — Verifiable Random Functions (VRFs)](https://datatracker.ietf.org/doc/html/rfc9381) standardizes Elliptic Curve VRFs (including `ECVRF-EDWARDS25519-SHA512-ELL2` and `ECVRF-EDWARDS25519-SHA512-TAI`, aligned with ID's Ed25519 key ecosystem):

- A VRF lets a dealer holding secret key `SK` produce both a deterministic pseudorandom output `beta` and a publicly verifiable proof `pi` for an input `alpha` (e.g., `world_id || hand_id || turn_seq`).
- Anyone holding the dealer's public key `PK` can verify `pi` offline without learning `SK`, proving the dealer could not grind or cherry-pick a favorable deck/dice roll for a given `alpha`!
- For **Tier A (trusted/friend-hosted)** worlds, combining a host ECVRF output (revealed at showdown) with `view_for(model, Viewer)` eliminates silent deck-rigging by a host while keeping single-RTT deal latency and surviving mid-hand player disconnects cleanly.
- For **Tier B (untrusted dealer)** dice/placement games (`battleship`, `liars-dice`, `backgammon`), multi-party commit-reveal (`BLAKE3(secret || nonce)`) with `schedule.at` forfeit timeouts avoids $O(N)$ shuffle rounds entirely.

## 2. Fantasy Consoles as Fixed-Capability Platform Hosts (`WASM-4`, `TIC-80`, `PICO-8`)

Track F §3 positions fantasy consoles as the cleanest stress test for Track D's capability-expression machinery (`IDEA-0446` + `IDEA-0447`) and rollback netplay. Primary specifications confirm their exact fixed-hardware contracts:

### 2.1 WASM-4 (`wasm4.org`)

Per the [WASM-4 documentation](https://wasm4.org/docs), [memory map reference](https://wasm4.org/docs/reference/memory), and [imported functions reference](https://wasm4.org/docs/reference/functions):

- **Fixed 64 KiB linear memory**: Addresses `$0000..$ffff` hold palette (`$0004..$0013`), draw colors (`$0014..$0015`), 4 gamepads (`$0016..$0019`), mouse (`$001a..$001e`), system flags & `NETPLAY` state (`$001f..$0020`), and a `6,400`-byte `160×160` 2bpp framebuffer (`$00a0..$199f`), leaving `58,976` bytes for program RAM.
- **Minimal fixed import table**: Carts export `start()` and 60 Hz `update()` and import only `env.memory` plus a tiny fixed drawing/audio/disk surface (`blit`, `blitSub`, `line`, `hline`, `vline`, `oval`, `rect`, `text`, `tone`, `diskr`, `diskw`, `trace`), with persistent storage strictly capped at `1,024` bytes.
- **Rollback-ready state**: Because the entire machine state is 64 KiB of linear memory, full-state snapshots for deterministic rollback netplay or time-travel replay (`IDEA-0456`) are a single fixed-size `memcpy`!

### 2.2 TIC-80 and PICO-8 Comparison Bounds

- **[TIC-80](https://tic80.com/)** (MIT) widens the envelope to `240×136` 16-color video, 96 KiB RAM (`16 KiB` VRAM + `80 KiB` RAM), 4-channel synth, and WebAssembly cart support alongside Lua/Fennel/JS, making it the natural step-up profile when 4-color `160×160` is too tight.
- **[PICO-8](https://www.lexaloffle.com/pico-8.php)** (proprietary Lexaloffle engine) remains an external design benchmark (`128×128`, 16 colors, 32 KiB `.p8.png` carts, 8,192 Lua tokens) rather than an embeddable open runtime, confirming Track F §3.1's decision to target WASM-4 and TIC-80 as Tier-1 open platform hosts.

## 3. Concrete ID Design Annotations (`F1`–`F3`)

- **F1 — Pair Tier A `view_for` with `RFC 9381` ECVRF (`ECVRF-EDWARDS25519-SHA512-TAI`) showdown proofs**: Use the host's Ed25519 identity to commit to per-hand deck/RNG outputs via ECVRF so players get post-hand cryptographic anti-rigging verification without paying Mental Poker's $O(N)$ round-trip latency or disconnect-abort fragility.
- **F2 — Restrict `crypto.verifiable_shuffle` (Tier B) to an explicit host capability**: Never allow guest Roc/Wasm code to hand-roll modular arithmetic Mental Poker over JSON. Expose verifiable shuffles only behind a vetted Track D capability profile with an explicit timeout/forfeit policy when a seated peer drops before revealing decryption shares.
- **F3 — Use WASM-4's 64 KiB fixed-memory profile as the canonical `id-platform-conformance` Tier-1 game harness**: Its 11-import Wasmtime boundary, `1,024`-byte `diskr`/`diskw` cap, and 60 Hz deterministic `update()` loop verify Track D's capability narrowing, Track G's `L3 JournalPure` replay, and Track H's 64 KiB snapshot bounds in a single test target.

## 4. Verified Primary Sources

- IETF RFC 9381 — Verifiable Random Functions (VRFs): <https://datatracker.ietf.org/doc/html/rfc9381>
- Mental Poker (SRA protocol overview & quadratic-residue / dropout properties): <https://en.wikipedia.org/wiki/Mental_poker>
- WASM-4 Documentation: <https://wasm4.org/docs>
- WASM-4 Memory Map Reference: <https://wasm4.org/docs/reference/memory>
- WASM-4 Functions Reference: <https://wasm4.org/docs/reference/functions>
- TIC-80 Fantasy Computer: <https://tic80.com/>
- PICO-8 Fantasy Console (Lexaloffle): <https://www.lexaloffle.com/pico-8.php>
