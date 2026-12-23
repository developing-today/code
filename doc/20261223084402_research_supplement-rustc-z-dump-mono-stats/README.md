# Research Supplement: Rust Unstable Book -- `-Z dump-mono-stats`

- **Batch**: `21513-b576` (`offset-producer-seat`)
- **Track / Items**: Track I (`I763-I765`)
- **Primary Sources**:
  - The Rust Unstable Book: `dump_mono_stats` -- https://doc.rust-lang.org/beta/unstable-book/compiler-flags/dump-mono-stats.html
  - The Rust Unstable Book: `dump_mono_stats_format` -- https://public-docs.ferrocene.dev/main/unstable-book/compiler-flags/dump-mono-stats-format.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Purpose and Distinction from `-Z print-mono-items`

The unstable compiler flag `-Z dump-mono-stats` instructs `rustc` to emit aggregated monomorphization statistics for a crate. Unlike `-Z print-mono-items` -- which lists individual monomorphized symbol instances -- `-Z dump-mono-stats` aggregates monomorphized items **by generic definition** and includes a **size estimate** of how large each item is when passed to codegen.

This aggregation makes it straightforward to identify which generic functions, trait methods, or closures are driving binary bloat and LLVM codegen time across a crate without having to post-process thousands of mangled symbol lines.

## 2. Companion Output-Format Control (`-Z dump-mono-stats-format`)

The companion unstable flag `-Z dump-mono-stats-format` selects the output serialization format written by `-Z dump-mono-stats`:

- **`markdown`** (default): Human-readable summary tables suitable for direct inspection during compile-time and binary-size investigations.
- **`json`**: Machine-readable structured output suitable for automated CI regression tracking, diffing across commits, and workspace-wide aggregation.

## 3. Build-Performance and Regression-Spec Takeaways

1. **Definition-Level Bloat Attribution**: Because `-Z dump-mono-stats` groups by source definition and attaches codegen size estimates, performance budgets can pin regressions to specific generic abstractions (e.g., over-monomorphized async combinators or `dyn`-eligible helpers).
2. **Structured CI Telemetry**: Pairing `-Z dump-mono-stats=<dir>` with `-Z dump-mono-stats-format=json` on nightly perf lanes enables deterministic JSON diffing without scraping fragile terminal output.
3. **Nightly-Only Boundary**: Both flags remain unstable (`-Z`), so build specs should isolate them to diagnostic/profiling profiles rather than stable release pipelines.
