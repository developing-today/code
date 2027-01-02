# Verify proposal sources before pickup

The [December 12 census](ordered-pickup.md#reconcile-source-before-pickup) flagged 64 issues for [#24373](https://github.com/developing-today/code/issues/24373). A second review compared the 64 open issues and 39 additional linked issues with the original 36 source documents, including the six that had been inaccessible. All 36 showed revision 1. Each candidate title matched its proposed source item. All 103 filed proposals matched their recorded source after NFC normalization, ignoring whitespace, list bullets and the added 20788-b10 ordinal. This comparison preserves case and other punctuation. The two sources often differ.

## Which record to read

The [64-row review](evidence/proposal-review-2026-12-12.csv) gives both source keys as batch/item. There are 61 distinct title items and 49 distinct filed items. The last column records explicit references in the title item. A blank means no explicit IDEA tag was identified. The [inventory](idea-inventory.toml) contains all 55 distinct referenced IDs.

| Comparison | Issues | What to do                                                                                                                                                                                                                |
| ---------- | -----: | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| copy       |     52 | The pasted proposal also occurs under the issue in the body-heading column. Read the title source and compare work already delivered before changing scope.                                                               |
| chain      |      8 | The other issue also has different text. Return to the original title item for #22922, #22931, #22946, #22965, #22966, #22973, #23120 and #23136. Following a succession of issue links can lead to an unrelated feature. |
| same       |      4 | These have the expected body but share a title with another filing. Check both histories before selecting one.                                                                                                            |

Use the review to decide scope. The initial December 12 review left 60 mismatched issues and three title pairs for individual disposition; it changed no live issue, claim, queue entry or existing comment. On December 13, the seed reconciliation corrected one body, closed four duplicate filings, resolved all three title pairs, and left 56 mismatched filings for follow-up. See the [row-by-row reconciliation](evidence/proposal-reconciliation-2026-12-13.csv); the December 12 census remains unchanged as a historical snapshot.

- #22839 is canonical for the 64/128/256-member fan-out trial; #22840 is closed as its duplicate. Keep this single-world measurement separate from #24399's concurrent duels.
- #22844 and #22845 retain their distinct intended sources. #22849 and #22851 are closed as duplicates of the shallow snapshot proposal on #22848. Preserve the prior model work in #22873 when reviewing #22844.
- #23042's body now matches 20788-b7/5; #22354 remains the separate IDEA-0298 policy issue, and #23041 retains the storage proposal. #22899 is closed as a duplicate of #21853 after checking its merged workload-class work; its pasted HLC proposal remains on #22897.
- Separate completed portions of #22911 (#22056), #22959 (#22364) and #22981 (#22380 and #22379). Retain the remaining work. Check #22148 and #22149 for #22922 and #22041 for #22929.

## Check the next batch before enqueueing

Use `pkgs/id/scripts/proposal_readback.py` with Python 3.11 or later. The operator first reviews each source item as a unit. Retain the original array and its revision alongside the generated output. This example is synthetic.

```json
[
  { "batch": "20788-b7", "item": 5, "title": "Measure a simulation", "proposal": "Compare two fixed seeds." },
  { "batch": "21513-b7", "item": 5, "title": "Restore a draft", "proposal": "Reopen a saved date." }
]
```

```sh
python3 -I pkgs/id/scripts/proposal_readback.py prepare approved.json
python3 -I pkgs/id/scripts/proposal_readback.py verify approved.json github-readback.json
```

The first command binds repository, batch, item, title and text with SHA-256. Each result contains a complete title and body. Keep them together. Identical input retries collapse. A conflicting explicit title line such as `* title: Storage` inside a simulation proposal is held even before filing. Free text still needs a source review. Never file a batch whose check reports a conflict.

After filing through the normal issue writer, collect a JSON array of fresh GitHub REST issue objects, including number, html_url, title, body and state. Run the second command against the original input. A verified batch needs one open issue per source and no extra issues. Order can change. Repeated reads of one issue are allowed. A structured PM footer can follow the exact proposal.

Exit 1 routes the batch to review. Exit 2 means invalid input. Only a successful **verify** result can establish the match. Check holds and queue ownership independently. The tool has no network client or queue writer. It cannot certify the initial editorial choice, repair older filings without markers or force external producers to run the check.

## Seed conflict dispositions — 2026-12-13

The six original Drive Docs were fetched through the connected Drive reader and matched by exact batch and item, not by title similarity. For #23042, 20788-b7 item 5 is the deterministic Roc simulation SDK proposal; the old body was 20788-b5 item 15, retained on #23041. #22354 remains the separate IDEA-0298 floating-point policy issue. For #22899, the title maps to 20788-b10 item 6 / IDEA-0528, already tracked by #21853; the old HLC body maps to 21513-b23 item 1 / #22897. #21853 already carries the signed workload-class work, including merged #24196 and #24519, so #22899 was closed as its duplicate.

For the repeated-title groups, #22839 is the single IDEA-0517 measurement; #22840 is closed as its duplicate, with merged PRs #24487 and #24506 kept as evidence. #22844 (IDEA-0519) and #22845 (filtered-sync proposal) are distinct, correctly sourced issues. #22851 and #22849 both carry 21513-b20 item 1, already represented by #22848, and are closed as duplicates of #22848. The model work on #22844 remains linked to merged PR #22873. No assignees, hold labels or live queue claims were present on the affected rows; no unrelated issue was changed.

The reconciliation file records source item, filed body, disposition and canonical issue for each reviewed row. Final verification on 2026-12-16 found a row for every issue in the fixed 64-row census: all 60 body/title conflicts have source-backed dispositions and all three repeated-title pairs have canonical outcomes. Residual mismatched rows: 0. The pickup census remains an unchanged historical snapshot; the current row-by-row dispositions are in `evidence/proposal-reconciliation-2026-12-13.csv`. Future filings use the source-bound readback procedure above before implementation enqueueing.

## Living Roc Host ABI Cross-Reference

Proposals touching Roc simulation SDKs, sandboxed workloads, or Wasm host surfaces under `pkgs/id/` must stay aligned with the living Roc host ABI contracts audited at `5ae638acf5e4`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (native `x64musl` and `arm64musl` 3-callback stdio platform: `roc_init`, `roc_update`, `roc_view`).
- **Wasm32 linker stack globals (`roc-world` & `roc-web-wasm`):** Built Wasm32 guest modules export linker-managed stack globals (`__stack_pointer`, `__stack_low`, `__stack_high`) alongside linear `memory`, matching the `wasm32-freestanding` host build contract in [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Capability protocol:** [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` min per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
