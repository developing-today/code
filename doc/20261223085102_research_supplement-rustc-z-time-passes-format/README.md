# Rust Compiler `-Z time-passes-format` Research Supplement

- Story: `developing-today/code#21513` (Track I, cells `I778-I780`; parent `#18437`, epic `#20785`)
- Primary Source: The Rust Unstable Book, `time-passes-format` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/time-passes-format.html`)
- Supporting Reference: The Rust Unstable Book, `time-passes` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/time-passes.html`)

## 1. Purpose and Activation

`-Z time-passes-format=<text|json>` is a nightly-only `rustc` debugging flag that controls the serialization format of per-pass compiler timing records emitted when `-Z time-passes` is enabled.

- **Default (`text`)**: Human-readable tabular lines printed to `stderr` showing wall time, RSS delta (when supported on the host OS), and pass name (e.g., `time:   0.142; rss:   48MB ->  112MB  expand_crate`).
- **Structured (`json`)**: Newline-delimited JSON (NDJSON) records printed to `stderr`, enabling lossless machine parsing in CI pipelines, build-time dashboards, and regression bisect scripts without fragile regexes over localized or column-aligned text.

Note: `-Z time-passes-format` has no observable effect unless `-Z time-passes` is also passed.

## 2. Invocation Patterns

Direct `rustc` invocation (nightly toolchain):

```bash
rustc +nightly -Z time-passes -Z time-passes-format=json src/lib.rs
```

Via `cargo` for a single workspace crate without polluting build-script timings:

```bash
cargo +nightly rustc -p my-crate -- -Z time-passes -Z time-passes-format=json 2> pass-timings.ndjson
```

For workspace-wide profiling across crates via `RUSTFLAGS` (note that `RUSTFLAGS` invalidates the Cargo fingerprint cache and also passes flags to host proc-macros unless `--target` is set):

```bash
RUSTFLAGS="-Z time-passes -Z time-passes-format=json" cargo +nightly check --workspace
```

## 3. Structured JSON Record Semantics

Each emitted JSON line describes a completed compiler timing span with fields produced by `rustc_data_structures::profiling`:

- `pass`: canonical internal compiler pass identifier (e.g., `type_check_crate`, `mir_borrowck`, `monomorphization_collector_root_collections`, `LLVM_module_optimize_module_passes`, `link_crate`).
- `time`: elapsed wall-clock duration in seconds (floating-point).
- `rss_start` / `rss_end` / `rss_change`: resident set size measurements in bytes when OS memory sampling is available (may be omitted or zero on unsupported targets).
- `percent`: percentage of total compilation time when combined with `-Z time-passes-percent` (if supported by the active nightly).

Because `stderr` may also contain compiler diagnostics or warnings, robust CI parsers filter lines where `json.loads(line)` succeeds and contains the `"pass"` key, or pair `-Z time-passes-format=json` with `--error-format=json` and route by top-level key (`"pass"` vs. `"$message_type"`).

## 4. Comparison with `-Z self-profile`

| Dimension        | `-Z time-passes -Z time-passes-format=json`     | `-Z self-profile` (`measureme`)                      |
| ---------------- | ----------------------------------------------- | ---------------------------------------------------- |
| Granularity      | Coarse top-level compiler phases (~30-80 spans) | Fine-grained query-level trace (thousands of events) |
| Overhead         | Negligible (<1%)                                | Noticeable CPU and disk I/O                          |
| External Tooling | None (`jq` / Python `json`)                     | Requires `summarize` / `crox` / `flamegraph`         |
| Best Use Case    | Always-on nightly CI phase regression alerts    | Deep single-crate query bottleneck investigation     |

## 5. Relevance to `developing-today/code`

In Rust workspace CI for `developing-today/code`, `-Z time-passes -Z time-passes-format=json` provides a zero-dependency telemetry stream to separate front-end regressions (`macro_expand`, `type_check_crate`, `mir_borrowck`) from back-end/codegen regressions (`codegen_crate`, `LLVM_*`, `link_crate`) on nightly builds.
