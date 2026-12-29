# Design: one lease contract for id (#21470)

## Request

Issue #21470 (IDEA-0542, from the track-A prior-art research in
`doc/2026-12-02T19-30-00Z_research_track-a-history-prior-art/README.md`
§4.6) asks for a signed, clock-skew-immune distributed lease primitive that
governs passed-in runtime capabilities, agent delegations, economic grant
holds, session and spill write epochs, and global namespace registrations,
while local user ownership and local petnames never expire.

## What exists today

Several leases already exist, each with its own rules:

- `id_core::migration_control::Lease`: operator lease with a fencing token
  and an absolute `expires_at_ms`.
- `id_worlds::world::WriteLease` and `WriteLeaseTransition`: a world's
  single-writer lease.
- `id_worlds::world::admission_lease::{AdmissionLease, SignedAdmissionLease}`.
- `id_worlds::world_hub::WorldLease`.
- `id_store::namespace_registry::LeaseRecord`.

They agree on the idea (time-bounded authority, a fencing number) but not on
the wire form, renewal, cancellation or how time is carried.

## Contract

1. **Single-round negotiation.** The holder asks for a duration; the grantor
   answers with `min(desired, policy ceiling)` in the same reply.
2. **Relative time on the wire** (Jini `Lease.DURATION`). A lease crossing
   machines carries only its remaining duration. Each side anchors it on its
   own monotonic clock; the holder subtracts an in-flight margin so it never
   believes the lease outlives the grantor's view.
3. **Batched renewal** (Jini `LeaseMap`). Many leases for one holder renew
   in one call, each answered on its own.
4. **Idempotent cancellation.** Cancelling a lease that is already gone is a
   success that changes nothing.
5. **Epoch fencing** (NFSv4). Each grant on a scope takes the scope's next
   epoch; epochs never go back, even after the lease is reaped. A write with
   an older epoch, or whose lease lapsed, is refused. A renewal keeps the
   epoch.
6. **Per-domain policy.** Each domain (capability, grant hold, world session,
   write epoch, namespace registration) sets its own ceilings, whether it is
   renewable, and whether a scope has at most one live lease.
7. **What never expires is not a lease.** Local ownership, local keys and
   local petnames stay outside this contract.

## Slices

1. **This slice:** a pure `id_core::lease` module with the types and the
   grantor-side `LeaseTable`. No I/O, no signing, caller-supplied local clock.
2. Signed wire form: grantor signature over the `WireLease` fields, verified
   by the holder, reusing `signed_envelope`.
3. Delegated renewal (`LeaseRenewalService`): a narrow renew-only capability
   held by a member relay, itself under a lease.
4. Moving the existing leases listed above onto the contract, one per PR,
   starting with the migration operator lease (closest shape).

## Verified when

- Unit tests in `crates/id-core/src/lease.rs` show: grants are capped by
  policy; the serialised wire form holds no absolute time and anchors on the
  holder's clock with the margin applied; renewal extends from now, keeps
  the epoch and respects its ceiling; batched renewal answers each lease on
  its own; cancel is immediate and idempotent; an exclusive scope has one
  live writer and refuses older epochs; reaping never resets an epoch.
- Those tests and clippy on `id-core` pass in a remote GitHub Actions run.

## 2026-12-09T20:55:00Z Progress: slice 2, signed wire form

`crates/id-core/src/lease_signed.rs` adds `SignedLease`: a `WireLease`
carried as the payload of a `signed_envelope::Envelope`.

- Signing domain `id/lease/v1`; the envelope context is the lease's
  domain label (`capability`, `write_epoch`, ...), so a signature over
  one kind of lease cannot be replayed as another kind or as any other
  signed record.
- The payload is the lease as canonical CBOR, with relative time only.
  Decoding is strict: every field required, unknown fields and other
  payload versions refused.
- `SignedLease::verify(grantor_key, dispatch)` checks the signing domain,
  the expected grantor key, the envelope signature and payload digest,
  and the context, then returns the lease for `WireLease::anchor`.

Next: slice 3, delegated renewal.

## 2026-12-09T21:05:00Z Progress: slice 3, delegated renewal

`crates/id-core/src/lease_delegation.rs` adds `RenewalDelegation`, the
grantor's record of a renew-only capability:

- `RenewalDelegation::grant` lets a relay renew a named set of the
  holder's leases. Every named lease must be the holder's live lease, and
  the delegation is itself a `Capability` lease held by the relay, under
  that domain's policy ceiling.
- `renew` / `renew_all` refuse any presenter but the relay, any lease the
  delegation does not name, and everything once the capability lapses or
  is cancelled. A delegated renewal is an ordinary renewal for the holder:
  same policy cap, same epoch. The relay cannot cancel or widen anything.
- `LeaseTable::live_lease` exposes a live lease's terms so the
  delegation can check holder and domain.

Next: slice 4, moving the existing leases onto the contract.
