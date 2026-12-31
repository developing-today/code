# Brass Lantern

Zero-dependency pure Roc interactive-fiction chapters (`package [Episode,
Checkpoint, Harbor, Floodgate, FloodgateCheckpoint] {}`). None of the modules
use a clock, random state, I/O, host registration, or deploy; the companion
`roc-stdio` terminal host lives in
[`../../examples/brass-lantern-stdio/README.md`](../../examples/brass-lantern-stdio/README.md).

## Chapters and commands

All three chapters expose `Room`, `State`, `Reply := { state : State, text :
Str }`, `start : State`, and `command : State, Str -> Reply`. A refused command
never changes state, and read-only inspection (`look`/`l`, `inventory`/`i`,
`hint`, `help`) remains available without altering progress. Directional
shorthands (`n`, `s`, `e`, `w`) are accepted alongside full words.

- **Chapter 1 — `Episode` (3 rooms: `Entry`, `Workshop`, `BellVault`)**:
  Restore the abandoned harbor signal bell. Expects pre-trimmed, normalized
  lowercase lines. Commands: `look` (`l`), `inventory` (`i`), `hint`, `help`,
  `north`, `south`, `east`, `west`, `take lantern`, `take oil`, `light
lantern`, `ring bell`.
- **Chapter 2 — `Harbor` (3 rooms: `Pier`, `Shed`, `Tower`)**: Recover a
  fogbound pilot boat after the first signal has been heard. Expects
  pre-trimmed, normalized lowercase lines. Commands: `look` (`l`), `inventory`
  (`i`), `hint`, `help`, `east`, `west`, `north`, `south`, `read log`, `take
line`, `aim east`, `aim west`, `throw line`.
- **Chapter 3 — `Floodgate` (4 rooms: `Quay`, `Store`, `Pump`, `Gate`)**: The
  Floodgate Watch — restore the pump, lower the water, open the gate, and
  escort the keeper while guarding each prerequisite (including repeat
  collection of the valve wheel). Unlike `Episode` and `Harbor`,
  `Floodgate.command` trims surrounding whitespace via `Str.trim` before
  matching lowercase commands. Commands: `look` (`l`), `hint`, `inventory`
  (`i`), `help`, `north`, `east`, `south`, `west`, `read note`, `take wheel`,
  `fit wheel`, `drain`, `raise gate`, `escort keeper`.

## Canonical save formats

Each chapter provides `snapshot : State -> Try(Str, Failure)` and `restore :
Str -> Try(State, Failure)` with `Failure := [BadFormat, UnreachableState]`.
Parsers reject unknown versions, wrong lengths or padding, non-binary flags,
unknown room codes (`BadFormat`), and impossible inventory, prerequisite, or
goal states (`UnreachableState`):

- **`Checkpoint` (`BL1:`, 9 bytes)** for `Episode`:
  `BL1:<room><lantern><oil><lit><won>`, where `<room>` is `E` (`Entry`), `W`
  (`Workshop`), or `V` (`BellVault`), e.g. `BL1:E0000`. Lighting consumes oil
  (`!lit or (lantern and !oil)`), `BellVault` requires `lit`, and `won` is
  valid only in `BellVault`.
- **`Harbor` (`BL2:`, 8 bytes)** built into `Harbor.roc`:
  `BL2:<room><rope><beam><won>`, where `<room>` is `P` (`Pier`), `S` (`Shed`),
  or `T` (`Tower`), e.g. `BL2:P000`. `won` is valid only at `Pier` with both
  `rope` and `beam` set.
- **`FloodgateCheckpoint` (`BL3:`, 10 bytes)** for `Floodgate`:
  `BL3:<room><wheel><running><drained><open><won>`, where `<room>` is `Q`
  (`Quay`), `S` (`Store`), `P` (`Pump`), or `G` (`Gate`), e.g. `BL3:Q00000`.
  Fitting the wheel clears `wheel` (`!(wheel and running)`), `drained`
  requires `running`, `open` requires `drained`, and `won` requires `open` at
  `Gate`.

## Testing

Run both the package and consumer test suites from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-brass-lantern/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-brass-lantern/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-brass-lantern/tests/package.roc
```

The [package manifest](package.roc) has 0 inline `expect` checks, and the [consumer test manifest](tests/package.roc) (`brass: "../package.roc"`) exposes three test modules totaling 28 `expect`s: [`tests/Consumer.roc`](tests/Consumer.roc) (15 `expect`s), [`tests/FloodgateConsumer.roc`](tests/FloodgateConsumer.roc) (7 `expect`s), and [`tests/FloodgateCheckpointConsumer.roc`](tests/FloodgateCheckpointConsumer.roc) (6 `expect`s).

This package exports three pure chapters (`Episode`, `Harbor`, and `Floodgate`) plus their local checkpoints (`Checkpoint` for `BL1`, `Harbor.snapshot`/`Harbor.restore` for `BL2`, and `FloodgateCheckpoint` for `BL3`); see [`../../examples/brass-lantern-stdio/README.md`](../../examples/brass-lantern-stdio/README.md) for the companion `roc-stdio` host.

## Host ABI & Platform Contract

`id-brass-lantern` is a pure Roc library package declared in [`package.roc`](./package.roc) with exported modules `[Episode, Checkpoint, Harbor, Floodgate, FloodgateCheckpoint]` and an empty dependency map (`{}`). It imports no host platform, declares no runtime capabilities or `wants` manifest entries, and performs no direct host I/O.

Any guest application that depends on this package remains responsible for its own `app.toml` capability declarations and host ABI wiring as specified in [`ABI.md`](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` packages are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).
