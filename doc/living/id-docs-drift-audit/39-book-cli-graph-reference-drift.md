# ID Docs Drift Audit -- Slice 39: Book Chapter `reference/cli-graph.md`

- **Snapshot commit**: `c100a58ecdd6b59f3b6eacece4d5a3f94e9a7427` (prior snapshot `b83e5531c52b57d605c78492153867ec1f39ef96`)
- **Generated (UTC)**: `2027-01-01T20:33:00Z` (prior `2027-01-01T10:17:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/book/reference/cli-graph.md:1-221`
- **Audited code**:
  - `pkgs/id/crates/id-cli/src/cli/graph.rs`
  - `pkgs/id/crates/id-cli/src/commands/graph_journal.rs`
- **Claims extracted**: `9`
- **Verdicts**: `9` holds | `0` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID      | Doc `file:line`                               | Claim Summary                                                                                                                | Code Evidence (`file:line`)                                                                                                                          | Verdict   | Disposition |
| ------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ----------- |
| `CG-01` | `pkgs/id/book/reference/cli-graph.md:12,18`   | `id graph` top-level option `--inline <BYTES>` defaults to `4096`.                                                           | `pkgs/id/crates/id-cli/src/cli/graph.rs:8,13` (`pub struct GraphArgs`, `#[arg(long, default_value_t = 4096)]`).                                      | **holds** | None        |
| `CG-02` | `pkgs/id/book/reference/cli-graph.md:20-53`   | `id graph` exposes exactly `30` subcommands (`document-history` through `journal`).                                          | `pkgs/id/crates/id-cli/src/cli/graph.rs:75` (`pub enum GraphCommand` has exactly `30` variants matching all 30 table rows).                          | **holds** | None        |
| `CG-03` | `pkgs/id/book/reference/cli-graph.md:40`      | `id graph path` defaults `--max-hops` to `16`.                                                                               | `pkgs/id/crates/id-cli/src/cli/graph.rs:220` (`#[arg(long, default_value_t = 16)]`).                                                                 | **holds** | None        |
| `CG-04` | `pkgs/id/book/reference/cli-graph.md:42`      | `id graph query-ir` defaults `--policy-epoch` to `0` and `--max-steps` to the query profile initial limit (`1,000,000`).     | `pkgs/id/crates/id-cli/src/cli/graph.rs:507` (`default_value_t = 0`), `525` (`default_value_t = id_core::graph::query::Profile::INITIAL.max_steps`). | **holds** | None        |
| `CG-05` | `pkgs/id/book/reference/cli-graph.md:43`      | `id graph federate` sets `--fanout` range `1..=8` (default `4`) and `--timeout` range `1..=120` s (default `30`).            | `pkgs/id/crates/id-cli/src/cli/graph.rs:449` (`default_value_t=4`, `range(1..=8)`), `452` (`default_value_t=30`, `range(1..=120)`).                  | **holds** | None        |
| `CG-06` | `pkgs/id/book/reference/cli-graph.md:44`      | `id graph query-host` sets `--requests` range `1..=4096` (default `32`) and `--timeout` range `1..=86400` s (default `300`). | `pkgs/id/crates/id-cli/src/cli/graph.rs:472` (`default_value_t=32`, `range(1..=4096)`), `475` (`default_value_t=300`, `range(1..=86400)`).           | **holds** | None        |
| `CG-07` | `pkgs/id/book/reference/cli-graph.md:48`      | `id graph offer` sets `--timeout` range `1..=3600` s (default `120`).                                                        | `pkgs/id/crates/id-cli/src/cli/graph.rs:384` (`default_value_t=120`, `range(1..=3600)`).                                                             | **holds** | None        |
| `CG-08` | `pkgs/id/book/reference/cli-graph.md:49`      | `id graph fetch` defaults `--max-bytes` to `64 MiB` (`67108864`).                                                            | `pkgs/id/crates/id-cli/src/cli/graph.rs:423` (`#[arg(long, default_value_t = 67108864)]`).                                                           | **holds** | None        |
| `CG-09` | `pkgs/id/book/reference/cli-graph.md:190-192` | `id graph journal <ACTION>` implementation lives in `crates/id-cli/src/commands/graph_journal.rs`.                           | `pkgs/id/crates/id-cli/src/commands/graph_journal.rs` exists in the repository.                                                                      | **holds** | None        |

## Re-runnable Verification Method

- `cargo test -p id-cli`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`

## Current-main verification and living-spec pointers

Verified at `c100a58ecdd6b59f3b6eacece4d5a3f94e9a7427` (2027-01-01T20:33:00Z, `compiled_by_producer: false` / `statically_audited_only`; all `CG-01`–`CG-09` anchors confirmed unchanged):

- **Holding CLI graph contract (`9` holds | `0` drifted | `0` unverifiable)**: [`pkgs/id/crates/id-cli/src/cli/graph.rs`](../../../pkgs/id/crates/id-cli/src/cli/graph.rs) continues to define `GraphArgs` (`--inline` default `4096` at lines `8,13`) and exactly **30** `GraphCommand` variants (`Fork` through `Unpack`, starting at line `75`), with matching defaults at lines `220` (`--max-hops = 16`), `423` (`--max-bytes = 67108864`), `507` (`--policy-epoch = 0`), and `525` (`Profile::INITIAL.max_steps`), matching [`pkgs/id/book/reference/cli-graph.md`](../../../pkgs/id/book/reference/cli-graph.md) verbatim.
- **Canonical living specifications**: [`WANTS_PROTOCOL.md`](../../../pkgs/id/crates/id-caps/WANTS_PROTOCOL.md), [`ABI.md`](../../../pkgs/id/examples/roc-world/ABI.md), [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md), and [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml).
