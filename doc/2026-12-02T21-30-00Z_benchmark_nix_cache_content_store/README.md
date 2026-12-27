# Benchmark gate: a derivation and a flake per item (#9521)

Status: measured; both pairings in this slice are a wash
Source issue: [developing-today/code#9521](https://github.com/developing-today/code/issues/9521)
Design record: [2026-11-24 design record](../2026-11-24T05-12-27Z_design_nix_cache_content_store/2026-11-24T05-12-27Z_design_nix_cache_content_store.md), slice 1
Brief: [2026-11-13 brief](../2026-11-13T11-42-00Z_design_nix_content_store/brief.md), §5

This record is the first measurement slice of the #9521 benchmark gate. It answers the brief's §5 questions for the pairings a GitHub-hosted runner can run today: does a derivation per item, and a flake per item, cost too much space, too much evaluation time, or fail on a complex flake of hundreds of objects?

It changes no store, cache, consumer or configuration. Everything it creates lives in a throwaway runner's local store.

## Harness

[`bench.py`](bench.py) builds four arms for N items of 4 KiB each, with fresh content per arm so no arm reuses another's store paths:

| Arm        | What it is                                                                                                                     |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `raw`      | One `nix eval` that writes every item with `builtins.toFile`: content-addressed store files with no derivation. The floor.      |
| `mono`     | One flake whose packages are N derivations, one per item.                                                                      |
| `mono-ca`  | As `mono`, with `__contentAddressed` derivations. Nix only: Lix does not know the `ca-derivations` feature.                     |
| `per-item` | One flake per item, sharded by the first two hex digits of the content's SHA-256, plus a root flake with one `path:` input each. |

For each arm it records wall time per step (lock, evaluate every `drvPath`, build every item, re-evaluate three times, and for `per-item` a single-item `nix eval` sampled 20 times) and every store path the arm added, split into outputs, `.drv` files and flake sources. Substituters and the eval cache are off.

## Pairings in this slice

- Nix 2.35 as evaluator, resolver and local store.
- Lix 2.95 as evaluator and resolver over the same local store (a mixed pairing: Lix client, store created by Nix).

Not measured in this slice, and why: Tvix/Snix, Trustix and Hydra need a running service or an unreleased CLI, so they are left to a later slice. This slice says nothing about them.

## Thresholds, registered before any measurement

Design record §8.5 makes Drew the decider on thresholds and has this slice register them before it measures. These are the proposed values. Moving one after the numbers are in is recorded as a decision, not an edit.

Ratios are against the `raw` arm at the same N.

| Question (brief §5)                        | Measure                                                              | Wash      | Fail          |
| ------------------------------------------ | -------------------------------------------------------------------- | --------- | ------------- |
| Too much space, kept                       | `per-item` output bytes ÷ `raw` bytes                                | ≤ 1.25×   | > 2×          |
| Too much space, transient                  | all bytes `per-item` added (outputs, `.drv` files, flake sources) ÷ `raw` | ≤ 4× | > 8×        |
| Too much evaluation per item               | `per-item` (lock + evaluate every `drvPath`) ÷ N                       | ≤ 50 ms   | > 250 ms      |
| Too much evaluation against one flake      | the same, ÷ `mono` evaluate-every-`drvPath`                           | ≤ 5×      | > 20×         |
| A `nix eval` per derivation is too much    | `per-item` single-item `nix eval` median                              | ≤ 0.5 s   | > 2 s         |
| A complex flake of hundreds doesn't work   | `per-item` at N = 500 locks, evaluates and builds with no error      | succeeds  | any error     |

Verdict per pairing: **wash** when every row is a wash, **fail** when any row fails, otherwise **inconclusive**, which goes to Drew with the numbers. Under the brief's rule, a wash keeps the design for its option value.

## Results

Measured on 2026-12-02 on GitHub-hosted runners (4 cores), one run per pairing at N = 100, 500 and 1000, 4 KiB per item. Every lock, evaluation and build returned 0. The full receipts are [`receipt-nix.json`](receipt-nix.json) (run 46973425514) and [`receipt-lix.json`](receipt-lix.json) (run 46973430416).

### Nix 2.35.4: wash

| Measure                                   | N = 100 | N = 500 | N = 1000 | Row  |
| ----------------------------------------- | ------- | ------- | -------- | ---- |
| Kept output bytes ÷ `raw`                 | 1.00×   | 1.00×   | 1.00×    | wash |
| All added bytes ÷ `raw`                   | 3.34×   | 3.34×   | 3.34×    | wash |
| (lock + evaluate) ÷ N                     | 1.57 ms | 1.21 ms | 1.02 ms  | wash |
| The same ÷ `mono` evaluate                | 3.34×   | 4.28×   | 3.65×    | wash |
| Single-item `nix eval` median             | 0.028 s | 0.058 s | 0.069 s  | wash |
| N = 500 locks, evaluates and builds       |         | yes     |          | wash |

`mono-ca` costs the same as `mono` (build every item: 0.56 s, 3.3 s and 7.8 s against 0.56 s, 3.1 s and 8.6 s).

### Lix 2.95.4 over a Nix-created store: wash

| Measure                                   | N = 100 | N = 500 | N = 1000 | Row  |
| ----------------------------------------- | ------- | ------- | -------- | ---- |
| Kept output bytes ÷ `raw`                 | 1.00×   | 1.00×   | 1.00×    | wash |
| All added bytes ÷ `raw`                   | 3.34×   | 3.34×   | 3.34×    | wash |
| (lock + evaluate) ÷ N                     | 1.64 ms | 1.30 ms | 1.24 ms  | wash |
| The same ÷ `mono` evaluate                | 2.19×   | 2.55×   | 2.43×    | wash |
| Single-item `nix eval` median             | 0.025 s | 0.023 s | 0.024 s  | wash |
| N = 500 locks, evaluates and builds       |         | yes     |          | wash |

Lix has no `ca-derivations` feature, so `mono-ca` is not run there.

### Outside the registered rows

These did not decide either verdict, and are recorded so a later slice can measure them on purpose.

- **Building many items in one command is superlinear.** The harness builds every item by naming each one as an installable on one `nix build` command line. With Nix that took the `per-item` arm 0.9 s, 15.6 s and 88.6 s at N = 100, 500 and 1000, against 0.6 s, 3.1 s and 8.6 s for `mono`. With Lix both arms were slow: `per-item` 1.9 s, 80.5 s and 491 s, `mono` 1.8 s, 96.5 s and 770 s. The derivations themselves are trivial, so this is the cost of resolving N installables in one command, not of the design. A consumer that builds one aggregate output (a single attribute set or link farm) would not pay it, and a later slice should measure that.
- **Lock files grow linearly**: 45.8 KB, 228.6 KB and 459.1 KB, about 460 bytes per item.
- **About 70% of the transient space is `.drv` files and flake sources**, which garbage collection reclaims once only outputs are rooted.

### What this slice settles and what it doesn't

Both pairings this runner can run today are a wash on every registered threshold, so under the brief's rule the design stays for its option value. The verdict covers Nix 2.35 and Lix 2.95 at up to 1000 items of 4 KiB. Tvix/Snix, Trustix and Hydra are still unmeasured, and Drew is still the decider on the thresholds themselves (design record §8.5).
