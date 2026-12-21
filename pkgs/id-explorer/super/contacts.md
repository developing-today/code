# S5.14 · Petnames and My friends

In the hotel menu, choose **Private contact** beside a visitor. Add a petname, tick **Add to my friends**, or do both. The star marks a personal friend. Quotation marks distinguish a petname from the visitor’s public display name. Check the full room ID in the editor if two names match. Use **My friends** to see current rooms or an Away label, edit saved entries, clear one petname, forget someone or confirm clearing everything.

## Data and access

- Only an admitted, online room actor can view or change contacts. The client checks the active Launchpad owner and the full room ID. Guest room IDs can change. Anyone sharing that browser guest profile could see its contacts.
- The owner-scoped contacts.v1 entry stores the room actor and up to 64 rows of full peer ID, petname and friend flag. Petnames allow up to 20 Unicode code points and are normalized to NFC. The data stays in ordinary browser storage. Browser storage is readable by same-origin scripts and device users. It is not encrypted or backed up by Super. Clearing the application’s browser data also removes it.
- Room blocks hide saved contacts until unblocked. Clearing all removes hidden entries too. Mail blocks suppress petnames on blocked mail. Friendship grants no invitation, access, role or postcard permission. The local friendIDs selector returns unblocked signed-in IDs without names. Any room allowlist needs a separate explicit choice.
- Names are rendered at display time. The guest list, chat, live announcements, warehouse search, map and active Rally player use the private label. The postcard UI retains the address suffix. Reports, score tables with abbreviated IDs, and public event records retain the original server identity. Browser-only labels can be visible in screenshots and screen shares.
- Editing checks that storage still matches what the tab loaded and verifies the write. Changes from another tab invalidate open contacts. This is optimistic detection. A truly simultaneous cross-tab write can still race. Visibility loss, identity changes and disconnects close protected contact views. Ordinary game screens stay available.

## Verification

From pkgs/id-explorer run node --test super/contacts.test.mjs and node super/online-smoke.mjs. Unit tests cover identical public names, renaming, guest key rotation, blocks, owner changes, stale writes, quota errors and the 64-contact boundary. The two-browser scenario saves a private marker, checks the other browser and outgoing WebSocket frames, confirms blocked contacts disappear after reload, then verifies restoration on unblock and confirmed clearing. The guest scenario does not exercise a real signed-in account switch.
