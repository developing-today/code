# Declarative Event-Sheet Cartridge Authoring for `ROC Arcade`

- **Slug**: `declarative-event-sheet-cartridge-authoring-for-roc-arcade`
- **Category**: Visual / No-Code & Hybrid Arcade Engines
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Architecture & IR Specification)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Parent / Related Articles**:
  - [GDevelop & Construct 3 Visual Event-Sheet Authoring (2026)](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md)
  - [`exA-Arcadia` 4-Slot Cartridge & `JVS` Cabinet Lessons for `ROC Arcade`](./exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md)
  - [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
  - [ROC Arcade Requirements Ledger](../../../roc-arcade-program/REQUIREMENTS.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Visual event-sheet engines (**GDevelop** and **Construct 3**) demonstrate that separating game logic into declarative **Condition → Action** rows unlocks rapid arcade prototyping and zero-syntax-error onboarding, especially when paired with an offline-capable browser PWA editor and a typed code escape hatch ([GDevelop & Construct 3 Deep Dive](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md), [Udonis 2026 Engine Comparison](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)).

However, existing event-sheet engines couple authoring directly to mutable JavaScript/PixiJS object graphs, sacrificing deterministic replay and pure-functional auditability. For **`ROC Arcade` (`#28437`)**, this specification defines a **minimal, pure-functional JSON/YAML Event-Sheet IR (`roc-sheet/v1`)** that compiles deterministically into standard **Roc** cartridge modules (`step : State, Input -> (State, List Cmd)`), answering the core `r1` design question: **which 18 core conditions and actions cover ~80% of classic arcade prototypes without bloating the IR?**

## 2. Architecture & State Model: Pure Event-Sheet IR → Pure Roc

Unlike Construct 3 or GDevelop—where an action mutates sprite coordinates in place during mid-frame iteration—`roc-sheet/v1` evaluates every rule against an **immutable fixed-timestep frame snapshot (`60 Hz`)** and folds pure state transitions in deterministic row order:

1. **Authoring Layer (Offline Browser PWA)**: A lightweight PWA inside `pkgs/id-explorer/super/` (or `launchpad`) edits `sheet.yaml` / `sheet.json`, previews immediately via compiled Wasm or a JS reference interpreter, and exports clean Git-diffable files alongside `app.toml`.
2. **IR Validation & Lowering (`roc-sheet-compile`)**: Validates entity schema types, bounds-checks timer/tag references, and emits idiomatic, zero-dependency Roc source code targeting the shared `id-roguelike`, `id-economy`, or `id-replay-overlay` packages (`doc/roc-arcade-program/REQUIREMENTS.md` R3, R8, R9).
3. **Pure Escape Hatch (Construct 3 JS-Block Equivalent)**: Any rule row may invoke a named pure Roc expression (`expr: "clamp (player.vx + accel) -maxSpeed maxSpeed"`), preventing the "no-code wall" for complex boss AI or physics while preserving 100% purity and rollback determinism.

## 3. The 18 Core Arcade Primitives (80/20 Coverage Set)

To keep the IR small, auditable, and easy to lower into Roc pattern matching, `roc-sheet/v1` standardizes **9 Conditions** and **9 Actions** (18 total) covering classic shmups, platformers, brick-breakers, maze/chase, twin-stick, and top-down roguelikes:

### 3.1 Core Conditions (9)

| #   | Condition Primitive | Parameters                                           | Deterministic Roc Semantics                                                                    |
| :-- | :------------------ | :--------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| 1   | `on_tick`           | `every_n_frames` (default `1`)                       | True when `state.frame % n == 0`                                                               |
| 2   | `input_edge`        | `button`, `edge` (`pressed` / `released`)            | True when button state flipped between `prev_input` and `input`                                |
| 3   | `input_held`        | `button`                                             | True while `button` is active in `input`                                                       |
| 4   | `aabb_overlap`      | `tag_a`, `tag_b`                                     | Binds all deterministic `(id_a, id_b)` pairs sorted by `(id_a, id_b)` whose hitboxes intersect |
| 5   | `tile_collision`    | `tag`, `tile_kind`, `side`                           | Checks grid-aligned tilemap cell overlap on `top`/`bottom`/`left`/`right`/`any`                |
| 6   | `bounds_exit`       | `tag`, `edge` (`left`/`right`/`top`/`bottom`/`any`)  | True when entity AABB exits playfield bounds                                                   |
| 7   | `timer_elapsed`     | `timer_id`                                           | True on the exact tick a named countdown hits `0`                                              |
| 8   | `var_compare`       | `target` (`global` / `entity`), `key`, `op`, `value` | Pure numeric/enum comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`)                                |
| 9   | `entity_count`      | `tag`, `op`, `count`                                 | Evaluates count of active entities with `tag` (wave clear, bullet cap)                         |

### 3.2 Core Actions (9)

| #   | Action Primitive   | Parameters                                             | Deterministic Roc Semantics                                                                 |
| :-- | :----------------- | :----------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| 1   | `set_velocity`     | `target`, `vx`, `vy`, `mode` (`set` / `add`)           | Updates velocity vector (fixed-point or deterministic `F32`/`I32`)                          |
| 2   | `move_clamp`       | `target`, `min_x`, `max_x`, `min_y`, `max_y`           | Applies position step and clamps within playfield                                           |
| 3   | `spawn_entity`     | `prefab`, `at` (`pos` / `rel_to_target`), `vx`, `vy`   | Allocates next monotonic `EntityId` (zero randomness without seeded PRNG)                   |
| 4   | `despawn_entity`   | `target`                                               | Marks entity for deterministic end-of-rule removal                                          |
| 5   | `var_mutate`       | `target`, `key`, `op` (`set` / `add` / `sub`), `value` | Updates score, HP, lives, ammo, or wave counter                                             |
| 6   | `set_timer`        | `timer_id`, `frames`, `repeat`                         | Starts/resets an integer frame countdown                                                    |
| 7   | `play_sfx`         | `cue_id`, `gain`                                       | Appends pure `Cmd.PlaySfx` to frame output list                                             |
| 8   | `set_sprite_anim`  | `target`, `anim_id`, `restart`                         | Updates sprite animation state cleanly without side effects                                 |
| 9   | `transition_scene` | `scene_id` (`title` / `play` / `gameover` / `win`)     | Switches top-level finite state machine and emits attempt-ledger record on `gameover`/`win` |

### 3.3 Minimal YAML IR Example

```yaml
schema: roc-sheet/v1
tick_hz: 60
rules:
  - id: player-fire
    when:
      - { cond: input_edge, button: fire, edge: pressed }
      - { cond: entity_count, tag: player_bullet, op: "<", count: 4 }
    do:
      - { act: spawn_entity, prefab: laser, at: rel_to_target, vx: 0, vy: -8 }
      - { act: play_sfx, cue_id: laser_pew, gain: 0.8 }
  - id: bullet-hits-enemy
    when:
      - { cond: aabb_overlap, tag_a: player_bullet, tag_b: enemy }
    do:
      - { act: despawn_entity, target: $a }
      - { act: despawn_entity, target: $b }
      - { act: var_mutate, target: global, key: score, op: add, value: 100 }
      - { act: play_sfx, cue_id: enemy_pop, gain: 1.0 }
```

## 4. Trade-Offs & Failure Modes

1. **Rule-Order & Mid-Frame Aliasing Hazards**: In visual event sheets, if Rule 1 despawns an entity and Rule 2 queries `aabb_overlap` on the same tick, ordering matters. `roc-sheet/v1` resolves this by applying each rule's state delta sequentially in declared array order and sorting entity pair matches by monotonic `EntityId`—eliminating hash-map iteration nondeterminism.
2. **The "200-Rule Scaling Ceiling"**: As observed in GDevelop and Construct 3, visual tables degrade in readability past ~150–200 rules ([GDevelop & Construct 3 Deep Dive](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md)). `roc-sheet/v1` mitigates this by allowing **ejection to pure Roc** at any time (generated `.roc` files are clean, human-readable, and self-contained).
3. **Floating-Point Replay Drift**: Using raw host floats across JS preview vs. native Roc can drift over long replays. Using integer sub-pixels (`I32` fixed-point, e.g., `1/256 px`) in the IR guarantees bit-identical replays across browser PWA preview, Wasm, Android, and desktop (`id-replay-overlay`, R9).

## 5. Benchmarks & Performance Envelope

- **Compilation & Runtime Overhead**: Lowering a 50–150 rule `roc-sheet/v1` file into a single Roc `step` function produces zero interpreter dispatch overhead at runtime—every rule compiles down to native/Wasm `List.walk` + integer AABB checks, easily staying well within the `<= 4.0 ms` `sim_step_ms` budget at `60 Hz`.
- **Authoring Ergonomics**: Compared to Construct 3's 50-event/2-layer free-tier cap ($129.99/yr Personal) and GDevelop's metered free cloud builds ($7.99/mo Silver) ([GDevelop & Construct 3 Deep Dive](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md)), a browser-hosted `roc-sheet/v1` PWA has zero event caps, zero royalties, and 100% offline local compilation.

## 6. Cross-Platform, Wasm & Android Implications

- **Offline Browser PWA**: Runs directly inside `pkgs/id-explorer/super/` or `launchpad` with local IndexedDB persistence and instant hot-preview—zero SDK install friction on Chromebooks, tablets, and mobile browsers.
- **Native / Android / Cabinet Export**: Because the compiler outputs standard pure Roc cartridges paired with `app.toml` (including `[display]` `tate`/`yoko` flags), every event-sheet game automatically inherits `web/`, `stdio/`, `program/`, and Android targets (Requirement R4) plus multi-replay overlay support (R9).

## 7. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - GDevelop (open-source core, active releases through Dec 21, 2026) and Construct 3 (offline PWA, WebGL/WebGPU 2D renderer, 50-event/2-layer free tier, $129.99/yr Personal, hybrid JS/TS blocks) establish the proven condition → action + code-escape-hatch authoring pattern ([4ian/GDevelop Releases](https://github.com/4ian/GDevelop/releases), [Udonis 2026](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)).
  - `ROC Arcade` enforces zero-dependency Roc packages, multi-target `web/`/`stdio/`/`program/` adapters, and simultaneous multi-replay overlay (`id-replay-overlay`) ([ROC Arcade Requirements Ledger](../../../roc-arcade-program/REQUIREMENTS.md)).
- **Vendor Claims**:
  - Commercial engine marketing claims around "no-code full game shipping" omit the ~150–200 rule maintainability wall that necessitates hybrid code blocks.
- **Speculation / Open Questions**:
  - Whether the 18-primitive set should include a 19th primitive for **seeded PRNG (`rand_range`)** or keep randomness strictly inside `spawn_entity` / `var_mutate` expressions; an explicit seeded `rand_range` value expression is cleaner than adding a separate action type.

## 8. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Roc & `ROC Arcade` (`#28437`)**: Enables rapid expansion and community remixing of the 298-game catalog while preserving 100% pure Roc execution, `roc test` determinism, and `id-replay-overlay` compatibility.
- **Super (`pkgs/id-explorer/super/`)**: A built-in "Remix Cabinet" button can open any `roc-sheet/v1` cartridge in the browser PWA, edit rules live, and test-play immediately inside the Arcade Room.
- **Launchpad, `id` & `Fleet`**: Event-sheet JSON/YAML files store cleanly as versioned `id` graph nodes (`graph`/`graph.read`, R6), allowing offline remixing on desktop/Android and optional publishing of community cartridges through `Fleet` / `Launchpad`.

## 9. Primary Citations

- [GDevelop & Construct 3 Visual Event-Sheet Authoring (2026) — Companion Deep Dive](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md)
- [`4ian/GDevelop` GitHub Releases (Dec 2026)](https://github.com/4ian/GDevelop/releases)
- [Udonis — Unity Alternatives & 2026 2D Engine Comparison](https://www.blog.udonis.co/mobile-marketing/mobile-games/unity-alternatives)
- [Nilo — Best Beginner Game Engines 2026](https://nilo.io/articles/best-beginner-game-engines-2026)
- [ROC Arcade Requirements Ledger (`doc/roc-arcade-program/REQUIREMENTS.md`)](../../../roc-arcade-program/REQUIREMENTS.md)
