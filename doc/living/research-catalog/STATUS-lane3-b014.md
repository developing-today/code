# Research Library Status Tracker — Lane 3 (Languages, Apps & Runtimes), Batch 014

- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Series ID**: `research-library-lane3-b014-v1`
- **Base Commit**: `400f50546f0ffb494a95c09d9d0608f6d258cd7d` (`origin/main`)
- **Updated At**: `2026-12-21T12:48:00Z`
- **Tracking Epic**: `#20785` (Research Library Programme)
- **Scope**: 100% file-disjoint from Lane 3 Batches 001–013 and Lanes 1, 2, 4.

## Completed & Starter-Draft Items (Batch 014)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
|---|---|---|---|---|---|---|---|---|---|
| `perceus-reference-counting-fbip-roc-memory` | `topics-concepts` | `lane-3` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [koka-language-algebraic-effects-perceus](./software-tools/koka-language-algebraic-effects-perceus.md), [roc](./software-tools/roc.md), [latency-ladder](./crosscutting/latency-ladder.md) | `Refs #20785` | Perceus exact RC + borrowing + drop specialization + FP² `fip(n)`/`fbip(n)` reuse tokens enable zero-GC, in-place functional mutation when `RC == 1`; accidental extra references silently degrade to O(N) copies, so Roc hot loops need allocation-count CI checks. | Need empirical Roc host allocation-count harness for ROC Arcade tick loops. |
| `deterministic-simulation-testing-rust-turmoil-madsim` | `topics-concepts` | `lane-3` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [antithesis-turmoil-madsim-dst-tooling](./software-tools/antithesis-turmoil-madsim-dst-tooling.md), [testing-doctrine-pbt-mbt](./crosscutting/testing-doctrine-pbt-mbt.md) | `Refs #20785` | Taming execution, entropy, time, and I/O via `turmoil` (`turmoil-net`, `turmoil-fs`, `turmoil-io-uring`) + `madsim` reproduces distributed/async bugs from a single 64-bit seed; enforce a dual-run `TRACE`-log equality CI meta-test to catch nondeterminism leaks. | Need SQLite/Turso VFS determinism harness design for `id` sync tests. |
| `sframe-orc-frame-pointer-stack-unwinding-profiling` | `topics-concepts` | `lane-3` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [gnu-sframe-compact-stack-trace-format](./protocols-standards/gnu-sframe-compact-stack-trace-format.md), [latency-ladder](./crosscutting/latency-ladder.md) | `Refs #20785` | `-C force-frame-pointers=yes` + `debuginfo=line-tables-only` remains the most reliable continuous Linux/eBPF Rust profiling baseline today (especially after Rust `#122646`), while GNU SFrame v3 + kernel deferred unwinding is converging to reclaim `%rbp` without DWARF overhead. | Need LLVM/rustc `.sframe` emission tracking in Nixpkgs. |
| `koka-language-algebraic-effects-perceus` | `software-tools` | `lane-3` | `starter-draft` | `2026-12-21` | `2027-01-21` | [perceus-reference-counting-fbip-roc-memory](./topics-concepts/perceus-reference-counting-fbip-roc-memory.md), [roc](./software-tools/roc.md) | `Refs #20785` | Reference language for Perceus RC, `fip(n)` static in-place verification, and evidence-passing algebraic effects. | Needs benchmark and effect-model comparison with Roc platforms. |
| `antithesis-turmoil-madsim-dst-tooling` | `software-tools` | `lane-3` | `starter-draft` | `2026-12-21` | `2027-01-21` | [deterministic-simulation-testing-rust-turmoil-madsim](./topics-concepts/deterministic-simulation-testing-rust-turmoil-madsim.md) | `Refs #20785` | Spans `shuttle` (concurrency), `turmoil`/`madsim` (async network/disk), and Antithesis (deterministic hypervisor). | Needs `turmoil` vs. `madsim` QUIC/UDP comparison and nightly Nix CI seed budget. |
| `gnu-sframe-compact-stack-trace-format` | `protocols-standards` | `lane-3` | `starter-draft` | `2026-12-21` | `2027-01-21` | [sframe-orc-frame-pointer-stack-unwinding-profiling](./topics-concepts/sframe-orc-frame-pointer-stack-unwinding-profiling.md) | `Refs #20785` | Compact `.sframe` ELF unwind tables enable deferred kernel user-space stack traces without frame pointers. | Needs `.sframe` size/latency benchmarks once LLVM emission lands. |

## Recursively Queued Next Items (Lane 3 Backlog)

1. `koka-language-algebraic-effects-perceus` — Promote starter draft to full deep research (algebraic effects vs. Roc platform tasks).
2. `antithesis-turmoil-madsim-dst-tooling` — Promote starter draft to full deep research (DST for QUIC/Iroh and SQLite VFS).
3. `gnu-sframe-compact-stack-trace-format` — Promote starter draft to full deep research (SFrame v3 + LLVM/Nixpkgs rollout).
4. `rust-cranelift-dev-backend-fast-iteration` — New queue item: `rustc_codegen_cranelift` for fast local/Nix Rust dev iteration vs. LLVM release builds.
