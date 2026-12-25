# `rustc` Command-Line Arguments: `--error-format` and `--json` Diagnostic Output

- **Batch**: `21513-b322` (`code-producer-seat`)
- **Track / Cells**: Track I (`I424`-`I426`)
- **Primary Source**: https://doc.rust-lang.org/rustc/command-line-arguments.html
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. `--error-format=<human|json|short>`

`rustc` controls how compiler diagnostics are rendered to stderr via `--error-format`:

- **`human`** (default): Multi-line human-readable diagnostics with source snippets, carets, and help notes.
- **`short`**: Concise single-line-per-diagnostic summaries suitable for quick scanning or legacy editor parsers.
- **`json`**: Emits every compiler diagnostic as a newline-delimited JSON object (JSON blobs) designed for machine consumption by build systems (`cargo`), IDEs (`rust-analyzer`), and CI pipelines.

## 2. `--json=<options>` Modifiers

When `--error-format=json` is active, the `--json` flag accepts a comma-separated list of options that refine the emitted JSON stream. Cargo routinely invokes `rustc` with `--error-format=json --json=diagnostic-rendered-ansi,artifacts,future-incompat`:

| `--json` Option            | Effect                                                                                                                                      |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `diagnostic-rendered-ansi` | Includes ANSI color escape sequences inside the `rendered` field of diagnostic JSON objects (by default, `rendered` omits ANSI color codes) |
| `diagnostic-short`         | Uses the `short` diagnostic style for the `rendered` text field inside JSON diagnostics                                                     |
| `artifacts`                | Instructs `rustc` to emit JSON artifact notification objects as output files (`dep-info`, `metadata`, `link`, etc.) are written             |
| `future-incompat`          | Emits structured JSON reports for future-incompatibility lint warnings so build tools can aggregate and surface upcoming breaking changes   |

## 3. Tooling Integration Patterns

- **Build-system pipelining**: Enabling `artifacts` lets Cargo detect when `.rmeta` metadata emission completes so downstream dependent crates can start compiling before full codegen and linking finish.
- **Terminal fidelity**: Enabling `diagnostic-rendered-ansi` lets build wrappers replay exact colored `rustc` diagnostics to interactive terminals while still parsing structured spans and error codes from the same JSON stream.

## 4. Verification Checklist (Static Audit)

- Confirm `--error-format` documents `human`, `short`, and `json`.
- Confirm `--json` requires `--error-format=json` and documents `diagnostic-rendered-ansi`, `diagnostic-short`, `artifacts`, and `future-incompat`.
- Confirm Cargo's canonical invocation pattern (`--error-format=json --json=diagnostic-rendered-ansi,artifacts,future-incompat`).
