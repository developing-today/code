# Arcade Scoring Loops, Dynamic Difficulty (Rank), Combo Timers & Attract-Mode Architecture

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`, `#27664`
- **Related Entries:** [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md), [`id-run-v1.md`](../protocols-standards/id-run-v1.md), [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`uxn-varvara-16bit-fantasy-computer.md`](../software-tools/uxn-varvara-16bit-fantasy-computer.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Great arcade games — from Golden Age cabinets (_Pac-Man_, _Galaga_, _Donkey Kong_) to 1990s–2000s shooting games (_Battle Garegga_, _DoDonPachi_, _Ikaruga_) — sustain decades of replayability through tight **risk-reward scoring loops**, **1-Credit Clear (1CC)** pacing, **dynamic difficulty adjustment ("rank")**, and self-explaining **attract modes**. For the **ROC Arcade Catalog (`#28437`)**, codifying these mechanics prevents shallow "survive until bored" loops and ensures every catalog game produces meaningful, verifiable `id-leaderboard-v1` competition.

## 2. Core Arcade Design Mechanics

### 2.1 Risk-Reward Scoring & Combo/Chain Timers

- **Chaining with restraint**: In chain-based shmups (_DoDonPachi_, _Ikaruga_) and puzzle-action games, destroying enemies indiscriminately drops the chain between waves; optimal play requires **deliberately pacing kills** to bridge wave transitions ([Shmups Chaining Discussion](https://www.reddit.com/r/shmups/comments/mu8zds/do_you_know_any_shmups_that_actually_justify/)).
- **Escalating pickup chains (Medals)**: In Raizing's _Battle Garegga_, collecting consecutive medals escalates their value (`100` → `200` → ... → `10,000`), while letting a single medal fall off-screen resets the chain — forcing aggressive screen-positioning risk ([Battle Garegga Strategy — Shmups Wiki](https://shmups.wiki/library/Battle_Garegga/Strategy)).
- **Score-to-extend feedback loop**: Awarding extra lives ("extends") strictly at score thresholds (rather than fixed stage completions) fuses survival and scoring into one unified goal: players must take scoring risks to earn enough extends to survive late-stage difficulty spikes.

### 2.2 Dynamic Difficulty ("Rank") Systems

- **Purpose**: Arcade operators needed 3–5 minute average credit times while still letting skilled players chase a 20–40 minute 1CC. Hidden **rank** counters scale enemy bullet speed, firing cadence, and aggression in response to survival time, weapon power-ups, shot rate, and stocked lives.
- **The _Battle Garegga_ extreme**: In _Battle Garegga_, rank rises from firing shots, collecting power-ups/options (each option adds ~0.5% rank), and surviving without dying, and drops on player death (clamped at 0%) ([Battle Garegga Strategy — Shmups Wiki](https://shmups.wiki/library/Battle_Garegga/Strategy), [Battle Garegga ST](https://shmups.system11.org/viewtopic.php?t=351)). High-level players intentionally limit shot power or perform **planned suicides** to suppress rank before impossible late bosses.
- **Design lesson for ROC Arcade**: Hidden, punishing rank (like _Garegga_'s shot-rate penalty) confuses casual players unless **rank is made transparent** (e.g., an explicit HUD gauge or visible multiplier tied to danger level) or bounded so optimal play never requires intentional self-destruction.

### 2.3 Attract Mode as Zero-Text Onboarding

- **Deterministic replay attract**: Classic cabinets cycle `Title → High-Score Table → 15–30s Demo Gameplay → Controls/Scoring Diagram` using **recorded input streams** fed into the exact same deterministic game loop (zero video files needed).
- **Functional payoff**: In browser/Wasm arcades, deterministic input-driven attract modes cost `< 2 KiB` per demo, prove replay determinism automatically on every boot, and teach scoring mechanics visually before the player presses Start.

## 3. Failure Modes & Anti-Patterns

1. **Infinite-milking / leeching exploits**: If a boss spawns infinite popcorn enemies with no phase timer, leaderboard runs devolve into hours-long safe-spot milking. **Fix**: Enforce hard boss-phase timers (auto-self-destruct with zero bonus on timeout) and cap per-wave score.
2. **Score-overflow & kill screens**: Unbounded 16-bit/32-bit score or level counters wrap or crash (classic 8-bit arcade kill screens). **Fix**: Use `u64` score accumulators, explicit loop/stage caps, and deterministic termination conditions for `id-run-v1`.
3. **Opaque RNG variance**: Unseeded or wall-clock-seeded enemy drops make leaderboard comparison unfair. **Fix**: Derive all drops/waves from a deterministic per-run seed committed in the `id-run-v1` header (plus optional daily fixed-seed challenge boards).

## 4. Cross-Platform, Wasm & Android Implications

- **Short-session mobile ergonomics**: Android/touch sessions favor 2–5 minute "Caravan Mode" or single-stage score-attack loops alongside full 1CC modes, with instant `< 200 ms` one-button restart (`R` / quick-retry) to eliminate menu friction.
- **Leaderboard integrity**: Pairing deterministic fixed-timestep simulation (`id-run-v1`) with signed replay verification (`id-leaderboard-v1`) lets server/edge verifiers replay top runs headlessly in Wasm to reject tampered scores.

## 5. Evidence Quality & Source Separation

- **Verified facts**: _Battle Garegga_'s medal chain reset, option/power-up rank increments (~0.5% per option), rank floor at 0%, and suicide rank-control mechanics, as well as shmup chain-pacing constraints, are verified from Shmups Wiki and Shmups System11 strategy guides.
- **Design doctrine**: Recommendations on transparent rank gauges, hard boss timers, `u64` scores, and deterministic attract-mode demos are architectural guidance for ROC Arcade (`#28437`).

## 6. Related Entities for Recursive Discovery

- [`id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md) — Verified score submission and replay validation protocol.
- [`id-run-v1.md`](../protocols-standards/id-run-v1.md) — Deterministic run envelope and input recording format.
- **Caravan Mode (Hudson Soft _Star Soldier_ series)** — 2-minute and 5-minute fixed-time score-attack arcade format ideal for mobile & web leaderboards.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade Catalog (`#28437`) quality bar**: Every ROC Arcade game should ship with (1) a deterministic recorded attract-mode demo (`< 2 KiB`), (2) an explicit risk-reward scoring loop with score-based extends or multipliers, (3) hard phase timers preventing infinite milking, and (4) an optional 2-minute Caravan/daily-seed mode wired to `id-leaderboard-v1`.

## 7. Primary Citations & Links

- [Battle Garegga/Strategy — Shmups Wiki](https://shmups.wiki/library/Battle_Garegga/Strategy)
- [ST: Battle Garegga — Shmups System11](https://shmups.system11.org/viewtopic.php?t=351)
- [Shmup Chaining & Fire-Control Mechanics Discussion](https://www.reddit.com/r/shmups/comments/mu8zds/do_you_know_any_shmups_that_actually_justify/)
