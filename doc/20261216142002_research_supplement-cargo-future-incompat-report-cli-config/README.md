# Cargo Future Incompatibilities Report: CLI Inspection, Config Frequency, and CI Governance

- **Batch**: `21513-b254` (`Track I`, cells `I334`-`I336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Purpose: Surfacing Transitive Breakage Early

By default, `rustc` caps lints inside external dependencies (`--cap-lints allow`) so noisy warnings in third-party crates do not clutter developer output. However, **future-incompatibility lints** flag soundness fixes or language changes that will become hard errors in a future Rust compiler release. Cargo collects these compiler-emitted future-incompat diagnostics across dependency crates, stores them as indexed reports in the build directory, and alerts developers when a build includes affected crates.

## 2. CLI Commands and Flags

| Command / Flag                          | Purpose                                                                           | Notes                                                                                           |
| --------------------------------------- | --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `cargo report future-incompatibilities` | Displays the most recent saved future-incompat report                             | Alias `cargo report future-incompat` is accepted; exits `0` on success, `101` on failure.       |
| `--id <ID>`                             | Selects a specific Cargo-generated report identifier                              | Matches the ID printed in the build summary notice; defaults to the latest report when omitted. |
| `-p, --package <SPEC>`                  | Filters the report to a single package (e.g., `my-dep@0.0.1`)                     | Useful in large workspaces with dozens of transitive dependencies.                              |
| `--future-incompat-report`              | Re-runs a build (`cargo check` / `cargo build`) and prints the full report inline | Avoids a separate `cargo report` invocation in ephemeral CI logs.                               |
| `--locked` / `--offline`                | Enforces lockfile parity or offline execution                                     | Supported as standard manifest options on `cargo report future-incompatibilities`.              |

### Common Inspection Examples

```bash
# Inspect the latest stored report
cargo report future-incompatibilities

# Inspect a specific report ID or single dependency version
cargo report future-incompatibilities --id 1
cargo report future-incompat --package my-dep@0.0.1
```

## 3. Configuration Controls (`.cargo/config.toml`)

Cargo exposes the `[future-incompat-report]` table in `.cargo/config.toml` (and via `--config` overrides):

```toml
[future-incompat-report]
frequency = "always" # supported values: "always" | "never"
```

- **`frequency = "always"`**: Instructs Cargo to emit the future-incompat notice on every build that encounters future-incompatible dependency warnings, rather than throttling notifications.
- **`frequency = "never"`**: Suppresses the end-of-build notification banner (useful in tightly controlled environments where a dedicated scheduled CI job runs `--future-incompat-report` separately).

## 4. CI Governance and Remediation Pattern

1. **Dedicated Scheduled Audit Job**: Run `cargo check --workspace --all-targets --future-incompat-report` on a scheduled toolchain job (stable and beta) so upcoming compiler upgrades surface breakage weeks before release.
2. **Pinpoint Owners**: Use `cargo tree -i <pkg>@<ver>` alongside `cargo report future-incompat --package <pkg>@<ver>` to identify which workspace crate introduces the affected transitive dependency.
3. **Actionable Triage**: Distinguish between upgrading to a patched dependency version, switching crates, or filing an upstream tracking issue when no patched release exists yet.

## 5. Primary References

- The Cargo Book -- Future incompat report: https://doc.rust-lang.org/cargo/reference/future-incompat-report.html
- The Cargo Book -- `cargo report future-incompatibilities`: https://doc.rust-lang.org/cargo/commands/cargo-report-future-incompatibilities.html
- The Cargo Book -- Configuration (`future-incompat-report.frequency`): https://doc.rust-lang.org/cargo/reference/config.html
