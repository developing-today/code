# Transaction notification preferences

The private harness owns the #32438 transaction notification controls.
Mount `showTransactionNotifications(region, { user, label, signal, store })`
from [notification-view.mjs](../player/isolation/notification-view.mjs)
in a dedicated region of the trusted top-level document. Supply the stable
authenticated wallet ID as `user` and an optional display label. The label
is plain text and never a storage key. Keep the adapter and account data
out of the guest. Abort the signal on sign-out or withdrawal. Mounting
another account in the same region closes the previous view.

A new account starts with notifications enabled for all transactions. The
master switch retains the selection when turned off. Choose one class
and tap **Save preferences** to commit.

| Class                              | Trusted condition while enabled           |
| ---------------------------------- | ----------------------------------------- |
| All transactions                   | Any transaction                           |
| Failures only                      | The transaction failed                    |
| Multi-stage transactions           | The transaction has multiple stages       |
| Transactions with an offline party | At least one party is known to be offline |

[notification-policy.mjs](../player/isolation/notification-policy.mjs)
exposes `transactionNotifications({ user, signal, store })`. Use its
`read()` snapshot with `save(snapshot, { enabled, mode })`. The pure
`matchesTransaction(snapshot, { failed, multiStage, offlineParty })`
predicate consumes trusted flags. Unknown presence does not imply offline.
The [shared account inbox](account-notifications.md) reads this policy
on refresh. Its private catalog verifies the statement and enforces
recipient and classification checks before filtering. A disabled or
unreadable policy hides wallet notices without suppressing other inbox
items. The separate receipt queue remains available.

## Persistence and withdrawal

The standalone device adapter stores one record per wallet in IndexedDB
on the host origin. Persistence is local to this browser profile. Clearing
site data removes these device-local records.
A concurrent tab must reload after a conflicting update.

An injected host adapter must bind operations to the active authenticated
account. Its `read(user, signal)` returns the stored record, or `undefined`
only for an absent row. Its `commit(user, revision, next, signal)` checks
the current revision and writes the next record atomically. Revision zero
represents absence. Return true only after commit. Abort pending work on
withdrawal. A completed commit survives sign-out. The panel hides stale
controls on failure and requires a reload before another save.

Run the private checks on Fleet from `pkgs/id-explorer` with
`node --test test/notification-policy.test.mjs` and
`node test/notification-policy-browser.mjs`. The Chromium exercise uses
a test origin and accepts `CHROME_BIN` when needed.

## Signed account preferences in ID and PM

The shared review panel uses the account catalog when the trusted host
provides the active primary identity, its signer, a transaction wallet
and no custom preference store. The service pins the account key, wallet,
namespace and current ownership era. No page or app supplies those pins.

The first visit defaults to enabled for all transactions. If this
browser already has a saved device preference, the signed panel keeps
using that choice until the user selects **Sign and save preferences**.
No preference migrates automatically. A saved account choice applies
on the next refresh in both apps, including separately hosted origins.
The signature covers the wallet, mode, switch, revision and previous
decision. A conflicting tab must reload before it can write. The
catalog rechecks the saved selection before returning a transaction card,
including one already open in another tab. It never treats a switch as
permission to read a wallet.

A session without an account signer retains its device-local controls.
A custom host store remains explicit. Failed account reads never silently
enable notifications or revert to device settings. Only signed preferences
are shared. No receipt, payment, login access or global setting changes.
