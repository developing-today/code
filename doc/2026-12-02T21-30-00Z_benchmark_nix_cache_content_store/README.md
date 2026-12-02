# Benchmark gate: a derivation and a flake per item (#9521)

Status: thresholds registered; measurements pending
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

Pending: the measurement runs follow this commit.
