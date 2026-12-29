# Server-to-server file sending — design slice (IDEA-0335)

Created: 2026-12-12 · Lane 0007-E (charlie ADVANCE 2026-12-12) · Issue: developing-today/code#22391 · Inventory: IDEA-0335
Source: `pkgs/id/TODO.md` (idle-planning source); tracked as #1794.
Depends on: envelope transport; server identity. Unblocks: server-side
sharing without a client intermediary.

## Statement

Servers should be able to send files directly to other servers. Today
sharing between two servers routes through a client intermediary: a
client downloads from one server and re-uploads to the other, which
makes the client a bandwidth bottleneck, a failure point, and an
unnecessary holder of the bytes. This slice fixes the contract for the
direct server-to-server path so the implementation is a mechanical
change against a decided design.

## The contract this slice fixes

1. **Content-addressed, never path-addressed.** A send names the file
   by its content ID, not by a sender-local path. The receiving server
   verifies the received bytes against the announced content ID before
   the file becomes visible; a mismatch rejects the transfer whole and
   leaves no partial file behind.
2. **Identity is the server identity, on both ends.** The sending
   server authenticates with its server identity; the receiving server
   authorises the send against that identity and its own ingest
   policy. No client credential is presented, forwarded, or required
   at any point in the transfer.
3. **The envelope carries the offer, not the bytes.** The transfer
   starts as an envelope-transport offer naming the content ID, size,
   and sender identity. The receiver accepts or refuses the offer
   before any bulk transfer begins; refusal is explicit, with a reason
   (unknown sender, policy, no space, already held), never a silent
   drop.
4. **Already-held is a success, not a re-transfer.** If the receiver
   already holds the announced content ID, it answers already-held and
   no bytes move. The sender records the send as complete on that
   answer.
5. **Interruption resumes or restarts cleanly, never corrupts.** An
   interrupted transfer leaves the receiver with either the complete
   verified file or nothing addressable under that content ID. Resume
   is an optimisation over the same contract, not a second semantics.
6. **The send is recorded on both sides.** The sender records
   (content ID, receiver, outcome); the receiver records (content ID,
   sender, outcome). A later audit can reconcile the two records
   without trusting either side alone.

## Implementation steps

1. Add the file-offer envelope kind (content ID, size, sender
   identity) to the envelope transport surface.
2. Implement the receiver ingest path: offer check, policy check,
   already-held short-circuit, verified ingest.
3. Implement the sender path: offer, transfer on accept, outcome
   record.
4. Remove nothing from the client-mediated path — it remains the
   fallback for peers that do not offer the direct path.

## Tests at the named layer

- Round trip: server A sends to server B; B holds the file under the
  announced content ID, byte-identical.
- Integrity: bytes tampered in transit fail verification; B holds
  nothing under that content ID.
- Authorisation: an offer from an identity B's policy refuses is
  refused with the reason named, before bulk transfer.
- Already-held: B already holds the content ID; no bytes move and the
  send completes.
- Interruption: a transfer cut mid-way leaves B with nothing
  addressable under the content ID.

## Verification

This document plus the IDEA-0335 inventory update land in one PR
referencing #22391. The inventory entry is updated in the same pass,
per the issue's acceptance sketch. The transport implementation
itself remains open on #22391 / #1794 after this slice lands.
