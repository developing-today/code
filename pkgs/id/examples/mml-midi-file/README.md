# Native MML-to-MIDI exporter

The standalone example converts the supported MML subset to a monophonic
Standard MIDI File. Build the native x64musl/arm64musl exporter using ID's Roc
tooling in Fleet, then run the Python wrapper alongside the binary:

```sh
python3 export.py tune.mml tune.mid --bpm 120
```

The source is UTF-8 and at most 512 bytes. Invalid source is rejected
before making a destination, and an existing destination is never
overwritten. The wrapper requires only Python's standard library. It
does not play audio or register anything on Launchpad.

The remote smoke exercise uses `bash build.sh` and
`python3 -B smoke.py ./mml-midi` (prints `ID_MML_MIDI_FILE_OK`,
`ID_MML_SOURCE_TEMPOS_OK`, `ID_MML_TIES_NATIVE_OK`,
`ID_MML_REPEAT_NATIVE_OK`, `ID_MML_VARIABLE_REPEAT_NATIVE_OK`, and
`ID_MML_NATIVE_TRANSPOSE_OK`).

Use `t90 r8 t60 c8` to set the initial tempo to 90 BPM and switch to 60 BPM
after the eighth-note rest. `--bpm` is still the initial fallback. Inline values
must be 20–400 BPM; malformed values fail without creating an output file.

In the extended parser and native export, `c8&t60 c8` sustains one note through
the tempo change. A tie must join adjacent notes of the same sounding pitch,
including enharmonic spellings. Rests, wrong pitch and dangling ties are errors.

Use `--repeat 2 --gap-ticks 4` to export two
copies with four ticks of added silence between them (there are 16 ticks
per quarter note). `--repeat` accepts 1–128 (default 1) and `--gap-ticks`
accepts 0–12288 (default 0); passing a nonzero gap with `--repeat 1` is
refused. The original phrase's rests are preserved. Repetition
is finite and stays inside the original MIDI limits. Inline tempo changes
repeat with the phrase: the final tempo holds through each added gap, and
the original opening tempo returns when the next copy begins.

Add `--transpose 12` to shift up one octave or `--transpose -12` to shift
down. Semitones range from −127 to +127; notes leaving MIDI's 0–127 range
are reported by note number and no output is written. Tempo, note lengths,
gaps, and repetition are otherwise unchanged. Pass `--binary PATH` to
override the default `mml-midi` executable beside `export.py`.

## CLI & stdio Wire Protocol

- [`export.py`](export.py) validates `--bpm` (`20`–`400`, default `120`),
  `--repeat` (`1`–`128`, default `1`), `--gap-ticks` (`0`–`12288`, default `0`),
  and `--transpose` (`-127` to `+127`, default `0`), rejecting nonzero gaps
  when `--repeat` is `1` and sources longer than `512` bytes.
- The wrapper feeds `<bpm>[:<repeat>:<gap>[:<transpose>]]:<score>\n` to
  `mml-midi` (15 s timeout), expects `READY mml-midi` on line 1 and
  `MIDI <hex>` (or `ERROR <reason>`) on line 2, verifies the Standard MIDI
  File header (`MThd`, format 0, 1 track, 16 ticks/quarter note) and `MTrk`
  byte length, and writes the destination with exclusive-create (`xb`).

### Guest framing & error diagnostics ([`main.roc`](main.roc))

- **Startup & framing** ([`main.roc`](main.roc):21-39, 117-137): `init` ignores the host `U64` seed and emits `"READY mml-midi"`. `update` splits each stdin line strictly on `":"` into `2` (`[tempo, source]`), `4` (`[tempo, copies, silence, source]`), or `5` (`[tempo, copies, silence, shift, source]`) fields — so colons inside `<score>` or any other field count return `"ERROR use BPM:MML or BPM:REPEAT:GAP[:SHIFT]:MML"`. Numeric parsers enforce ASCII digit caps: `tempo` requires `2`–`3` digits in `20`–`400`, `copies` `<= 3` digits (`1` with `gap == 0`, or `2`–`128`), `silence` `<= 5` digits (`0`–`12288`), and `shift` an optional leading `"-"` plus `<= 3` digits (`-127` to `127`).
- **Exact `ERROR` diagnostics** ([`main.roc`](main.roc):32-115):
  - Framing/bounds: `ERROR invalid repeat or gap`, `ERROR invalid tempo; use 20-400`, `ERROR invalid pitch shift; use -127 to 127`, `ERROR pitch shift moves note <1-based index> outside MIDI range`, `ERROR invalid phrase for pitch shift`.
  - Repeat/encode limits: `ERROR repeated phrase has too many tempo changes`, `ERROR repeated phrase exceeds the export limits`, `ERROR unable to encode MIDI`.
  - Source/tempo parser: `ERROR source exceeds 512 bytes`, `ERROR too many notes or rests`, `ERROR unexpected byte at <i>`, `ERROR invalid note length at byte <i>`, `ERROR invalid octave at byte <i>`, `ERROR invalid accidental at byte <i>`, `ERROR invalid inline tempo at byte <i>`, `ERROR invalid tie at byte <i>`, `ERROR too many tempo changes at byte <i>`, `ERROR invalid track`.

## Host ABI & Platform Contract

- Targets the native `x64musl` and `arm64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  with strict `ID_DISPLAY` validation (`auto` | `alternate` | `primary` | `text`)
  and escape-free stdout framing (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1: 16 `plaza_*`
  exports + linear `memory`, `plaza_abi_version() -> 1`, plus paired profile
  getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14
  `web_*` exports + linear `memory`, `web_abi_version() -> 1`), and
  omits guest capability `wants` negotiation (`plaza_wants` / `web_wants`; see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).
- Type-check the guest with the pinned Roc compiler (`../roc-toolchain.sh` /
  `../../nix/roc-version`) via `roc check main.roc` before running `bash build.sh`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (with producer patch exchanges governed by [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)) and runs via:

- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, with `5`–`180` minute per-job timeouts).
