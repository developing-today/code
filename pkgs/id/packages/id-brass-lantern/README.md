# Brass Lantern

Zero-dependency pure Roc interactive-fiction chapters (`package [Episode,
Checkpoint, Harbor, Floodgate, FloodgateCheckpoint] {}`). None of the modules
use a clock, random state, I/O, host registration, or deploy; host wiring and
save persistence are separate work.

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

From `pkgs/id` with the pinned Roc toolchain:

`Harbor` is the second pure chapter (`Harbor.start`, `Harbor.command`).
Recover a fogbound pilot boat across the Pier (`P`), Shed (`S`), and Tower (`T`).
`Harbor.snapshot` and `Harbor.restore` exchange an eight-byte `BL2:` save
(room `P`/`S`/`T` followed by `rope`, `beam`, and `won` binary flags; a fresh
run saves as `BL2:P000`), returning `BadFormat` or `UnreachableState` for
invalid inputs.
`Floodgate` (The Floodgate Watch) is the third pure chapter. Restore the pump,
lower the water, open the gate and escort the keeper. The rules guard each
step, including repeat collection of the valve wheel. Host support for this
episode is separate work.
Pure three-room interactive-fiction chapters exposing `Episode`, `Checkpoint`,
`Harbor`, `Floodgate`, and `FloodgateCheckpoint`. In `Episode` (Chapter 1),
restore a harbor signal bell through exploration and inventory. The pure engine
accepts normalized lowercase command lines, returns new state and text, and
supports `look`, `inventory`, `hint`, and `help` without changing the run.
`Floodgate` (The Floodgate Watch) is the third pure chapter, a
four-room episode (`Quay`, `Store`, `Pump`, `Gate`). Restore the pump,
lower the water, open the gate and escort the keeper. The rules guard
each step, including repeat collection of the valve wheel. Host
integration for this episode remains separate work.
`FloodgateCheckpoint` uses `BL3:`, a ten-byte local save: room
`Q`/`S`/`P`/`G` then five binary flags for carried wheel, fitted pump,
drained race, raised gate and rescued keeper (starting at `BL3:Q00000`).
The validator rejects steps that skip prerequisites or claim a rescue
away from the gate. `BL1` and `BL2` formats are unchanged.
`Harbor` is the second pure chapter, a three-room rescue episode
(`Pier`, `Shed`, `Tower`) to recover a fogbound pilot boat using the
rescue line and steerable tower beacon. `Harbor.snapshot` and
`Harbor.restore` exchange a canonical eight-byte `BL2:` save: room
`P`/`S`/`T` then three binary flags (`rope`, `beam`, `won`), starting
at `BL2:P000`.

```sh
roc test packages/id-brass-lantern/tests/package.roc
```

The [consumer test manifest](tests/package.roc) exposes three test modules: `Consumer`, `FloodgateConsumer`, and `FloodgateCheckpointConsumer`.

The target host and replay format remain separate work; this package exports three pure chapters (`Episode`, `Harbor`, and `Floodgate`) plus their local checkpoints (`Checkpoint` for `BL1`, `Harbor.snapshot`/`Harbor.restore` for `BL2`, and `FloodgateCheckpoint` for `BL3`).

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` packages are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`60` min).
