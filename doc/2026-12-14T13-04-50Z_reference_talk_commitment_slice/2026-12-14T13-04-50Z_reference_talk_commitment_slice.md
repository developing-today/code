# Talk body commitment representation and persistence primitive (#25672)

Lane: code-g. Draft implementation slice of the physical-erasure representation contract in [#14278](../2026-11-25T02-00-00Z_design_id14278_physical_erasure/2026-11-25T02-00-00Z_design_id14278_physical_erasure.md).

## Scope and observable check

New `TalkPost` and `SignedEntry` records use version 2, separate signing domains, and a BLAKE3 commitment over `id.talk-body-commitment/v1\0 || salt || UTF-8 body`, with a fresh random 32-byte salt per body. `record_bytes()` includes only that commitment. `BodyMaterial` carries salt and text separately and can be encoded for a separate store. Legacy v1 records retain their original bare-hash fields, domains, signatures, and identity; they are not upgraded implicitly.

`EventStore` exposes an additive `talk_body_material` table keyed by content profile and commitment digest. It stores opaque sidecar bytes, refuses conflicting replacements, and supports removal without changing event rows. Both native redb and tenant row adapters use the shared transaction seam.

Verified when the focused `id-store` talk-page tests and `id-events` persistence tests pass on the pushed SHA. The oracles are an independently constructed commitment preimage, independently signed v1 fixtures, record identity after detaching material, and exact sidecar row equality across native/tenant transactions and reopen. Formatting/diff checks alone are not execution evidence.

## Explicit limits: not an erasure-ready producer

This is a partial slice, not completion of #25672. `canonical_bytes()` remains a full record-plus-material storage/transport representation so existing consumers keep their body text. In particular, `LocalEvents::post_talk` still uses that representation as the event payload. Therefore plaintext and salt still enter newly posted immutable event payloads through that producer. The new sidecar table is not yet wired into local admission or federation. Do not claim that this slice enables physical erasure or satisfies the no-plaintext-in-events criterion.

The next slice must atomically admit a commitment-only event and store its material, hydrate reads by commitment, and retain header/chain verification when material is absent. A separate write before admission can leave an orphan body; a write after admission can leave an unhydrated post. Summary snapshots also still use the full canonical representation and need their own storage integration. Existing v1 payloads cannot gain erasure privacy without an explicit migration policy.

Erase changelog events, backup crypto-shredding, restore-time erasure replay, and federation propagation are outside this work.

## Verification record

Test-only commit `83adf9d1b102` adds freshness oracles. Fleet handle `fp_9e5a06a1b934b6dcd0d70d3adad40eb1` was queued with a branch ref; its tested SHA must be checked before treating its result as red-first evidence. No red result has been observed. A child mistakenly launched a local build, terminated during dependency compilation; no local test result exists. Final-head remote verification remains required.
