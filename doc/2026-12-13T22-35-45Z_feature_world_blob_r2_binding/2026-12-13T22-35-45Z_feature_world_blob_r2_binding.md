# World-blob R2 binding resolver — first slice of #9935

## Intent

Issue [#9935](https://github.com/developing-today/code/issues/9935), under [#5528](https://github.com/developing-today/code/issues/5528) and design [#3397](https://github.com/developing-today/code/doc/2026-11-01_design_id3397.md), requires world-owned blobs to use the jurisdiction of their immutable world record. The hosted Worker already selects jurisdiction-specific R2 bindings for user blobs, but no world-blob R2 plane exists. This first slice establishes a fail-closed binding resolver for a trusted world identity; it does not treat the local Iroh store as hosted R2.

## Contract

- Resolve the bucket from the world record's jurisdiction, never from the requester's account, a request hint, or a display name.
- Use a separate `WORLD_BLOBS_<JURISDICTION>` binding family so world bytes do not silently share the user-blob namespace.
- A missing/unsupported jurisdiction or missing bucket binding fails closed before any bucket method is called. There is no user-bucket or default-bucket fallback.
- This slice exposes the resolver and tests it; it does not wire a live world route, configure/deploy buckets, define world-scoped object keys or capabilities, or implement reference authorization, deduplication or GC. Those remain explicit follow-on work in #9935.

## Decisions and rationale

- Reuse the hosted Worker's existing `Jurisdiction` type and `FailClosed` error rather than introducing a second jurisdiction vocabulary.
- Keep the resolver in a separate `world-blob-plane` module instead of adding another consumer to the user-blob `routing.ts` flow. The bucket family and future key namespace stay visibly distinct.
- Do not connect the resolver to `/ws/world` or `/id/session` until the world-scoped key/capability boundary is implemented; resolving a bucket alone must not be represented as completed world-blob authorization.

## Verified when

The focused hosted-worker test proves that a world record in each supported jurisdiction selects only its matching world bucket, and that an unsupported jurisdiction or absent matching binding throws `FailClosed` without calling any bucket method. Run with:

```sh
cd pkgs/id/hosted-worker && node --experimental-transform-types --test test/routing.test.ts
```

The test is in the existing registered hosted-worker test suite. This slice is complete only as the binding-selection seam; #9935 remains open for world-scoped object keys/capabilities, route wiring, complete world-reference authorization, and partition-local deduplication/GC.

## Change log

- 2026-12-13: Initial scope and oracle, before implementation; work is limited to the fail-closed world-blob binding selector.
