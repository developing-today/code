# Roc world ABI negotiation — oc-code-06

Refs: [#21990](https://github.com/developing-today/code/issues/21990).

## Intent and slice

Activate the existing optional `plaza_abi_version` export before `plaza_init`, without coupling compatibility enforcement to a compiler replacement or binary codec implementation.

- Missing export means legacy JSON ABI v1.
- An export that is present must be a function of type `() -> i32`, terminate within startup fuel, and return the host's supported version (currently 1).
- Wrong export kinds/signatures, unsupported versions, traps, and exhausted fuel reject instantiation before initialization.
- Negotiation and initialization share the existing startup budget; the getter gets no additional fuel allocation.

This is a reversible compatibility policy, not a binary ABI implementation. Explicit v2 must fail until the host implements its wire format. Existing guests that omit the getter remain supported.

## Verified when

Inline WAT tests in `crates/id-worlds/src/sandbox.rs` demonstrate legacy and explicit-v1 acceptance and rejection of unsupported versions, malformed getters, traps, and loops before init. The oracle is the compatibility policy above and the maintained [ABI contract](../../pkgs/id/examples/roc-world/ABI.md). Run `cargo test -p id-worlds --features sandbox-exec abi_negotiation` from `pkgs/id`; test-only and implementation commits preserve the before/after boundary. Runtime results must be reported separately from source review.

## Remaining issue criteria

At slice selection, `nix/roc-version` still pins `nightly-2026-10-04-130536d`; `world_compile.rs::locate_roc` also hardcodes that nightly. Roc 0.1.0 asset naming/hashes/layout and regenerated guests require independent rehearsal. Optional binary Postcard/CBOR ABI v2 remains unimplemented. Keep #21990 open.

## History search

Atlas query `01a265b6-dcd7-7bc8-9004-93d843421d25` used public-surface context (shareable ceiling; caller ceiling personal). It returned no shareable hits; live source informed this slice.
