# Super • Postcards at reception

## Acceptance checklist

- [ ] Compare a guest, an authenticated visitor, and a forged sender. Only a joined authenticated socket at the counter may access a mailbox.
- [ ] Have two visitors choose each other independently. One-sided permissions must not allow sending or signal a pending invitation. Try an absent recipient after mutual consent, a revoked contact, a blocked sender and an unblock.
- [ ] Send a private postcard. Verify the sender cannot read or delete the recipient's copy and a third visitor learns nothing from snapshots or pushes. No payload, draft, address book or operations enter fixtures, room history, broadcasts, the local journal or the offline edit cache.
- [ ] Restart the Durable Object. Retrieve the card before expiry, deny it exactly at day 30, and verify physical cleanup with no visitors. Check malformed inputs, quota, duplicate clicks and disconnect.
- [ ] Review touch, keyboard, sign-in changes, pending requests, explicit deletion and local draft clearing in a real browser. Test the deployed service with separate authorized accounts.

## Design

There is no public directory of mail permissions or notification broadcast. Each account chooses which signed-in guests it will accept mail from. Both sides must independently grant permission. Addresses are the stable hotel-scoped account identifiers established by the server during the WebSocket upgrade. A sender can reach a previously approved contact while that contact is away. Names are chosen by visitors and can change. Compare the displayed account suffix before allowing delivery.

Only a recipient can request their inbox or delete a received card. Sheets of mail stay out of public world state, replay and backup. The server stores message text in private SQLite rows, so these are not end-to-end encrypted. Expiry uses server time. Read filters apply independently of alarm delivery. A block stops delivery in both directions and removes the blocker's grant. Unblocking never restores that grant.

## Implementation and checks

Choose Postcards at the desk and choose Allow next to a visitor. Once the other person independently allows mail, refresh the contact list and select Write. The sender gets a delivery acknowledgement. A recipient can refresh the inbox, reply, block, or confirm deletion. Unblocking or revoking removes the local contact decision from the server. Anyone can change their public display name. The address suffix continues to reference the same authenticated hotel identity.

A dedicated message type bypasses the action journal, fixture stream, room event table, presence, public chat, offline queues and cache. No sender copy is retained. The inbox is a pull operation. The client does not automatically retry a lost acknowledgement, though manual retries carry a `clientNonce` that `openPostcards` deduplicates via the `postcard_receipts` SQLite table (`#27709`, cleaned in 256-row alarm batches alongside expired cards and cooldowns). A connection interruption can still leave the sender uncertain about delivery until they retry or reconnect. The panel discards mail and unsent drafts on close, page hide or loss of the current connection. Logged-in access is bound to the authenticated WebSocket session at upgrade. Sign-out invalidation on other tabs depends on the host's session lifecycle.

A SQL transaction protects the two membership decisions, inbox space check, insert and cooldown. Card rows become unreadable at the 30-day boundary. The existing world alarm removes expired rows in batches of 256, schedules another batch when needed, and retains the next expiry alarm even when all players leave. The alarm can lag the logical deadline. Address choices remain until revoked or unblocked. Active storage deletion does not control provider-managed recovery copies or copies a recipient may have made.

### Limits to track under #27668

| Present limit                                          | Reason                                                            | Next experiment                                                                                                                                                                                                 |
| ------------------------------------------------------ | ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 24 received cards and 64 contact decisions per account | Bounds a private full mailbox response (cursor-paged via `cardCursor`/`cardLimit` `1..24` and `linkCursor`/`linkLimit` `1..64`, `#27709`) | Compare raising live caps toward 240 cards and 640 contacts using the existing cursor pagination (`nextCardCursor`, `nextLinkCursor`). Keep block operations independent of capacity. |
| 320 UTF-16 units per message                           | Bounded plain-text input, no links automatically opened           | Measure 3,200-unit messages with paged summaries before growing the envelope. Separate any attachments behind recipient-scoped object permissions.                                                              |
| One outgoing card every ten seconds per account        | Persisted cooldown limits unsolicited bursts even after reconnect | Compare per-recipient token buckets and abuse reports before increasing throughput. Keep consent on both sides.                                                                                                 |
| One active official hotel authority                    | Atomic two-party consent and immediate revocation                 | Load test the SQLite index and alarm backlog. At higher volume route mail by recipient, explicitly version consent, and verify revocation before every delivery. Do not put private bodies on the public graph. |
| Fixed desk footprint and account-at-upgrade identity   | Current floor position and session contract                       | Share desk geometry with the floor and integrate active sign-out invalidation across all tabs.                                                                                                                  |

Twelve named tests in `postcards.test.mjs` (exercising `postcardLife`, `openPostcards`, `postcardLink`, and `postcards`) cover SQLite and simulated WebSocket identities, including guest denial, spoof rejection, reach, mutual permission, third-party privacy, offline delivery, reconnect, exact expiry, deletion, transaction rollback, capacity, transport failure, the real client's journal/cache isolation, and `#27709` `clientNonce` retry idempotency, cursor pagination, and 240-row 10× inbox paging. They require the integrated world and sync dispatch paths. Verification results belong in the release ledger. No production test messages were sent from this implementation task.
