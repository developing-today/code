# Asset slot declarations — first slice of #21983

## Intent and boundary

Accept optional `[assets]` / `[[assets.slots]]` on the actual app-manifest parser path. Existing manifests remain valid. This is declaration validation only, not media admission, asset resolution, network visibility enforcement, opaque handles or Roc integration.

Source: [Track F research, lines 325–392](../../../../doc/2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md#1-app-declared-asset-slots-apptoml--pure-roc-manifest).

## Decisions

Keep types in `id-cli::app_manifest` until another consumer justifies moving the contract to id-core. Slots have unique unpadded identifiers (ASCII letters/digits/underscore/hyphen), closed kind and visibility vocabularies, and missing visibility defaults to `local-only`. A declared assets section requires a default pack with a full 64-hex BLAKE3 digest using `id://blob/blake3:<digest>` and an optional nonempty unpadded fragment label. This validates reference syntax, not existence or digest/bytes correspondence.

This bounded schema supports a nonempty distinct MIME allow-list and positive encoded/decoded byte ceilings, optional positive exact or inclusive min/max frame/tile dimensions, and optional paired positive grid rows/columns. It deliberately rejects fields outside this implemented subset (including alpha, contrast, required frames, fallback and disguise checks) rather than silently claiming to enforce them. Limits are declarations, not runtime allocation authorization; this parser never fetches or decodes bytes.

## Acceptance status and verification

- Previously implemented: deployment-local presentation references (`id-core/src/presentation_asset.rs`), not content-addressed slot contracts.
- This slice: TOML declaration parsing and static checks (`id-cli/src/app_manifest.rs`).
- Remaining: decoded media validation (including alpha/contrast), opaque handles and Roc references, binding resolution, visibility/trust/mute enforcement and deterministic fallback/purity evidence.

Verified when `cargo test -p id-cli --no-default-features --lib app_manifest::tests` passes on a remote runner. The initial regression only calls the existing parser, so its pre-implementation failure is unknown-field rejection, not missing Rust symbols. Property oracles cover digest syntax, inclusive dimension bounds and duplicate slot rejection. No new test file or dependencies.
