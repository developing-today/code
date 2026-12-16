# Typed-ID equipment lending: first slice

Issue: [#22588](https://github.com/developing-today/code/issues/22588)  
Queue task: #28163, slice 1  
Status: initial design, before implementation

## Request and boundary

The feature request is an equipment lending desk with a shared state machine, availability, borrower and due-date views, retry-safe lending and return, offline conflict handling, privacy-safe exports, and optional QR/NFC identification. This slice establishes only the first local path: a small synthetic catalog, typed equipment and borrower codes, and checkout/return from both the web and terminal presenters.

This app uses synthetic records only. Typed codes identify items and sample borrowers; they do not prove identity or grant authority. This slice has no tag reader, network service, durable storage, concurrent lending, CSV export, or public glance card. Those remain for later slices.

## Initial design

- Keep the lending catalog and active loans in one pure shared Roc core under `pkgs/id/apps/lending/core/`.
- Make the core the sole owner of checkout and return transitions. A piece of equipment may have at most one active loan; a repeated checkout leaves the existing loan unchanged; return requires the active equipment and borrower codes.
- Connect the same core operations to a web form and line-oriented terminal commands. Use a synthetic catalog so no user data or hardware is involved.
- Keep app permissions empty and make the display and records projections expose only the sample codes and availability needed by the presenters.
- Add a user guide for commands, sample records, and the slice's local-only boundary.

## Verification

The model oracle is the single-loan invariant: each equipment code has at most one active borrower, and returning that loan makes the item available. The slice is verified when `roc test core/App.roc` passes, `bash program/build.sh`, `bash web/build.sh`, and `bash stdio/build.sh` succeed on a Fleet runner, and the same checkout/return flow is exercised through both web and terminal entry points. The app must request no permissions and use only synthetic records.

## Remaining issue criteria

Restart persistence and retries across restarts, offline concurrency conflicts, private-field-safe CSV, a public availability-only card, QR/NFC input, physical hardware evidence, and the reusable platform change remain unchecked on #22588.

---

## 2026-12-12T03-36-14Z Update: first typed-ID slice implemented

The app now has a pure in-memory catalog with three synthetic equipment codes and two synthetic borrower codes. A shared core handles checkout and return; the semantic web form and terminal commands call those same transitions. A repeated checkout is rejected without adding a second loan, unknown codes are rejected, and a return from the other presenter restores availability. The UI and records expose availability and sample borrower codes only; codes are identifiers, not credentials. Restart persistence, offline concurrency and real borrower data were not added.

The focused Roc oracle was first run before the transition implementation: Fleet run [48920103787](https://github.com/dezren39/fleet/actions/runs/48920103787) compiled without errors and failed only at the intended single-loan assertion. After implementation and the current-main merge commit `4cdfe97f302d`, Fleet run [48924630019](https://github.com/dezren39/fleet/actions/runs/48924630019) reported all 78 Roc expectations passing and built `lending.wasm`, `lending-web.wasm` and `lending-stdio` with zero errors and zero warnings. The Fleet command step succeeded; the workflow was canceled during its post-command cache cleanup after that step had completed.

The app is registered in the generated manifest roster at 77 entries. The ID book's current app counts and source-app measurement were updated to match.

## Remaining issue criteria

This slice does not complete #22588. Retry behavior across restart, offline concurrency conflicts, private-field-safe CSV, an availability-only public card, QR/NFC input, physical hardware evidence, and the reusable platform change remain unchecked for later slices.

---

## 2026-12-12T03-44-36Z Update: current-main integration and PR handoff

The feature branch now includes the latest `origin/main` through merge commit `243c9949c802`. The generated roster check still reports 77 manifests. Draft PR [#23228](https://github.com/developing-today/code/pull/23228) contains the slice and its verification evidence; the queued shepherd task #28341 owns its remaining review and merge. The larger #22588 feature issue remains open for the unchecked criteria above.
