---
created: 2026-12-20
last-modified: 2026-12-21
revision: 2
---

# zkVM Proofs (RISC Zero, SP1) vs. Deterministic Lockstep Replay Formats (`id.run/v1`)

- **Status:** `Deep Research Complete`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#28669`, `#28659`, `#28438`, `#28444`, `#28437`, `#20785`
- **Related Entries:** [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md), [`procedural-generation-wfc-seeded-prng-deep.md`](procedural-generation-wfc-seeded-prng-deep.md), [`wasi-preview2-component-model.md`](../protocols-standards/wasi-preview2-component-model.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview & Motivation

Proving that a claimed leaderboard score or simulation outcome resulted honestly from canonical game rules can be solved in two fundamentally different ways:

1. **Deterministic Lockstep Replay (`id.run/v1`, `.bk2`/`.fm2`)**: Record `(seed, validator_id, tick_inputs[], mocked_impure_io[])` and re-execute the pure rules natively/in Wasm at `>100x` real time to verify `stateHash`.
2. **Zero-Knowledge Virtual Machine (zkVM) Proof (RISC Zero, Succinct SP1)**: Execute the compiled RISC-V guest program inside a STARK prover (optionally wrapped in a recursive Groth16 / PLONK-KZG SNARK) so verifiers confirm valid execution in milliseconds without re-running the game or seeing private inputs.

## 2. Architecture & Performance Comparison (2025–2026)

| Dimension                            | Deterministic Lockstep Replay (`id.run/v1` / Wasm)                                                                                 | RISC-V zkVMs (RISC Zero, Succinct SP1)                                                                                                                       |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Target ISA**                       | Native / Wasm32 (`score-verifier.mjs`, Roc/Rust pure core)                                                                         | `riscv32im` (neither SP1 nor RISC Zero natively proves Wasm; Rust/C game cores must cross-compile to RISC-V, or use separate zkWASM projects like Delphinus) |
| **Prover / Client Cost**             | Zero extra proving cost — recording input ticks is `O(1)` bytes/frame                                                              | High: seconds to minutes on dedicated GPUs (e.g., RTX 4090 / NVIDIA `cuPQC` integrated into SP1 in Sept 2026) or 64-vCPU cloud instances                     |
| **Verifier Cost**                    | `O(ticks)` fast-forward re-execution (milliseconds for 1–10 minute arcade runs; bounded by `workerd` CPU caps for multi-hour runs) | Constant `O(1)` milliseconds for recursive SNARK verification (`O(100 KB)` STARK / `<1 KB` Groth16 receipt)                                                  |
| **Spectator & Ghost Utility**        | **Full** — input log directly drives `id-replay-overlay` multi-ghost playback, speedrun auditing, and TAS inspection               | **None** — succinct proof hides execution trace unless inputs are published separately                                                                       |
| **Input Privacy (Hidden Solutions)** | None — verifier sees every input                                                                                                   | **Yes** — proves a valid puzzle/Wordle/fog-of-war solution or high score without revealing the secret input sequence                                         |

### Surprising zkVM Compiler Pitfall (arXiv `2508.17518v1`, Aug 2025)

Academic profiling of 64 LLVM passes across RISC Zero and SP1 on an NVIDIA RTX 4090 revealed that standard CPU optimizations can catastrophically hurt zkVM proving:

- **Paging Penalty**: On RISC Zero, a single memory paging operation costs roughly **1,130 proving cycles**.
- **`licm` Regression**: Standard LLVM Loop-Invariant Code Motion (`licm`) increased paging cycles by **+444% on RISC Zero** and **+69% on SP1** on `npb-lu`, slowing proving time by **2.7x on RISC Zero** and **1.7x on SP1**!
- **Takeaway**: Compiling a standard Rust/C game engine with `-O3` for a zkVM without zk-aware compiler flags and tight memory-locality footprints wastes huge proving budgets.

## 3. Design Trade-Offs & Failure Modes

1. **Non-Determinism Breaks Both**: Neither lockstep replay nor a zkVM protects against bugs in the rule spec itself; floating-point divergence or unpinned PRNGs break lockstep verification, while zkVMs prove exact RISC-V execution of whatever deterministic binary was pinned.
2. **Cloudflare `workerd` CPU Limits on Long Replays**: A 3-hour endless-runner replay can exceed edge-worker CPU budgets during lockstep verification. **Mitigation**: Support checkpointed segment hashes (`BLAKE3` keyframes every N ticks) or offload heavy verifications to background container/queue workers before ever paying zkVM GPU proving costs.
3. **Trusted Setup & Recursion Assumptions**: Pure STARK proofs are transparent (no trusted setup) but larger (`O(100 KB)`); wrapping them in Groth16 for sub-KB receipts introduces a ceremony/trusted-setup assumption (or PLONK-KZG universal setup).

## 4. Concrete Relevance to `developing-today/code`

- **Default Doctrine for ROC Arcade (`#28437`, `#28438`, `#28444`)**: Keep **deterministic Wasm/Roc lockstep replay (`id.run/v1` + `score-verifier.mjs`)** as the universal, zero-cost default — it runs in milliseconds for typical arcade sessions and powers transparent multi-ghost overlays (`id-replay-overlay`).
- **Targeted zkVM Escalation**: Reserve RISC Zero / SP1 strictly for two niche use cases: (a) **spoiler-free daily puzzle verification** (proving a valid solution without publishing the winning moves) and (b) **verifying multi-hour runs** where untrusted peer provers have GPU access and verifiers only want millisecond SNARK checks.

## 5. Verification & Evidence Classification

- **Verified Facts**: Neither SP1 nor RISC Zero takes raw Wasm directly (both prove RISC-V guests); SP1 integrated NVIDIA `cuPQC` GPU acceleration in September 2026; arXiv `2508.17518v1` (Aug 2025) measured ~1,130 cycles per RISC Zero paging op and a 2.7x (RISC Zero) / 1.7x (SP1) proving regression from LLVM `licm` on `npb-lu`.
- **Speculation / Open Questions**: Client-side browser/mobile GPU proving (WebGPU zkVM provers) may eventually make sub-second client proofs viable for puzzle games, but remains impractical for 60 Hz action games in late 2026.

## 6. Primary Sources & Citations

- arXiv `2508.17518v1`, _Evaluating Compiler Optimization Impacts on zkVM Performance_ (Aug 24, 2025): https://arxiv.org/html/2508.17518v1
- Succinct Blog, _SP1 Testnet & Recursion Architecture_ (plus Sept 2026 `cuPQC` updates): https://blog.succinct.xyz/sp1-testnet/
- Comparative Analysis of SP1 and RISC Zero zkVMs (Aug 2025): https://medium.com/@gwrx2005/comparative-analysis-of-sp1-and-risc-zero-zero-knowledge-virtual-machines-4abf806daa70

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-21): Upgraded to `Deep Research Complete` in Lane 1 Batch 007 with RISC Zero vs. SP1 architecture, arXiv `2508.17518v1` compiler/paging benchmarks, and `id.run/v1` / `score-verifier.mjs` escalation policy.
