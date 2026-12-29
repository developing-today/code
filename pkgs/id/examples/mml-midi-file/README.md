# Native MML-to-MIDI exporter

The standalone example converts the supported MML subset to a monophonic
Standard MIDI File. Build the native x64musl exporter using ID's Roc
tooling in Fleet, then run the Python wrapper alongside the binary:

```sh
python3 export.py tune.mml tune.mid --bpm 120
```

The source is UTF-8 and at most 512 bytes. Invalid source is rejected
before making a destination, and an existing destination is never
overwritten. The wrapper requires only Python's standard library. It
does not play audio or register anything on Launchpad.

The remote smoke exercise uses `bash build.sh` and
`python3 -B smoke.py ./mml-midi`.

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

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)).
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1), and
  omits guest capability `wants` negotiation (`plaza_wants` / `web_wants`; see
  [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
