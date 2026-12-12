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
