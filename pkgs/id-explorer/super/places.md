# Optional rooms

The hotel remains the single default destination at `/try/super/`. There is no guest room directory. A signed-in visitor can open **Hotel menu → Rooms → My room** to create or return to their own room. The first visit creates one closed room per account. Use **Room name** and **Save access** to name it. A guest must sign in first.

## Access and invitations

- Give a signed-in visitor the owner’s hotel ID and add their hotel ID to **Allowed hotel IDs**. They can paste yours under **Room owner ID** and select **Enter room**. **Leave room** returns to the hotel.
- **Choose from friends and visitors** adds one reviewed ID at a time. No membership or nickname list is sent to the server. Save the lists to apply them. A visitor cannot appear on both lists. A block overrides all other visitor access.
- **Allow anyone signed in with my room address** opens entry to any signed-in account with that address, subject to blocks. Closing that switch preserves access from lists and current invitations.
- **Create invite** returns a one-time display of a reusable bearer link. Copy it to a private channel. Anyone with the link and a signed-in account can use it until blocked or revoked. **Replace invite** and **Revoke invite** require confirmation and disconnect anyone relying solely on the old link. Neither option removes individual grants or switches off open access.
- The invitation travels in a URL fragment that the client removes from the current history entry on load. Only the room owner ID appears in the WebSocket URL. The client sends the credential in the initial WebSocket message and keeps it in memory for reconnection. It never asks for a password or adds a credential to game logs, saves, query strings or chat. Browser extensions, clipboard managers and anyone to whom the link was forwarded may retain it. Revoke an exposed link.
- After refreshing, invite-only visitors must reopen the original link. The app requires online admission at startup. On denial or eviction it hides the world and offers **Return to hotel**. A disconnected client can continue locally after admission, subject to the same movement reconciliation as the hotel. Revocation cannot erase a visitor’s local history.

## Scope and checks

The room is a separate world, with room-specific fixtures, movement receipts, safety state, postcards, activity and chat. Rooms are recorded. Account IDs and Launchpad profiles remain the same. The sole shared Super device preference is the account’s contact book. Room snapshots, pending motion, transit stamps, preferences, local game records and replays use both account and owner IDs in their keys. Named-room route journals use their own IndexedDB space. Official journal and Rally cloud backups are disabled inside named rooms. Launched apps and public feedback still use their own services.

Policy changes recheck the account, compare the owner’s reviewed revision and require a matching server receipt. No automatic retries follow a lost response. Reopen **Rooms** to inspect the saved policy. Room names permit 1–40 printable UTF-16 code units. Each list allows 64 distinct signed hotel IDs. To support 640 entries, use paged, revisioned membership rows and indexed lookups instead of larger unbounded socket frames. Expiring scoped invitations, multiple rooms per owner, cloud archive namespaces and policy gates for achievements or currency remain future work.

Run `node --test super/places.test.mjs super/trace.test.mjs super/contacts.test.mjs` from the explorer package. The assertions cover the public wire format, fragment stripping, local key isolation, ID validity, owner commands, receipt mismatches, admission errors, eviction and prevention of silent fallback. A browser check should use separate signed-in profiles for owner, invitee and blocked visitor. Verify policy changes, reload, eviction and offline handling, then confirm that the hotel’s earlier route and records remain unchanged.
