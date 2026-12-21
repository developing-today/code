# Viewer identity foundation (#21985)

This slice adds the pure Roc `Viewer` identity vocabulary requested by
[Proposal R2](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md#proposal-r2--per-viewer-projection-types-viewer--secreta-in-plaza-abi-v2-for-hidden-information-worlds).
The nominal union distinguishes seat IDs, participant-and-role pairs,
spectators, and public archives. Equality compares the full identity, never
just the participant ID or role name. Role names are case-sensitive and are
not normalized or interpreted as permissions.

Verified when: `roc test examples/roc-world/Viewer.roc` (from `pkgs/id`, with
the compiler pinned by `nix/roc-version`) passes the explicit identity matrix
and boundary cases. The oracle is the R2 tagged-identity model: identities
are equal iff their tags and every payload component match. The ordinary
Roc library runner includes this module, covered by registry `id.roc.library`.

This is a library contract, not an authenticated identity or capability.
Applications can construct arbitrary values. A future host must derive the
viewer from authenticated session state, not trust client-supplied tags.
No serialization, wire encoding, ABI negotiation, projection exports, host
routing, record isolation, or spectator caching changes in this slice.
`Spectator` and `PublicArchive` deliberately remain distinct; no fallback
between them is defined. All existing platform requirements remain ABI v1.

`Secret(a)` is deferred: a nominal wrapper alone must not be advertised as
leak-proof without testing generic inspection/encoding and external access.
The remaining issue also needs negotiated optional `view_for`, `layout_for`,
`records_for`, authoritative viewer routing, and once-per-tick spectator
projection before hidden-information applications are safe to deploy.

## Acceptance inventory at pickup

- Viewer vocabulary: absent on base; added by this slice in
  `pkgs/id/examples/roc-world/Viewer.roc` and exported from `package.roc`.
- Negotiated optional v2 projections: unchecked. The existing closed contract
  in `pkgs/id/examples/roc-world/platform.roc:3-14` is viewer-blind.
- Opaque Secret wrapper: unchecked; no wrapper is added here.
- Private-state non-disclosure: unmeasured; the equality and illustrative
  seat-policy tests are not a transport, snapshot, journal, or security oracle.
- Once-per-tick spectator rendering: unchecked; no hub execution changes.

Next slice: after a negotiated host/guest contract PR, an executable v1/v2
fixture matrix must show v1 compatibility and explicit refusal of unsupported
viewer-scoped projection requests, before any private game uses the feature.
