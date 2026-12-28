# Check a selected inventory before a direct graph transfer

2026-12-28 05:49:29 UTC · #32446, #32473, #32431

A sender can require an inventory pin when sharing or offering an app. A receiver currently selects a sender and accepts the inventory pin inside its ticket. A host that already selected an exact release also needs to pass its own inventory pin to the existing Iroh fetch, before it initiates a connection.

## Scope

Add the optional `--expect-pin` to `id graph fetch`. Keep the existing ticket, sender authentication, direct addressing, byte limits, signed name validation and reference digest check. Compare the caller's value with the validated ticket pin before the endpoint opens. A mismatch refuses the transfer without changing any local descriptor, binding or payload. Existing invocations without an independent pin keep the same behavior.

The expected value names the canonical reference inventory. It can cover a signed owner binding and its targets. An inventory pin, a ticket or transport success alone cannot select a trusted owner or authorize publishing, ranking, execution or external effects. A retained binding can be stale. A new binding changes the selection even when it names identical bytes.

## Verification

Use separate temporary identities and stores over the existing direct transport. Verify a mismatched selection leaves the live offer available for a matching reader, exercise reference-only, cold, warm and repaired reads, then advance a binding and require a fresh selection. Check independent owner resolution after the source has exited. Verify older clients can still receive an explicitly trusted ticket. Exercise the real browser application's bytes through native sharing and the ordinary JS pack reader. Keep all tests on Fleet and publish no tickets or private identities.
