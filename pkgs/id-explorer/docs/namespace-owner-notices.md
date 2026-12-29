# Private namespace notices

PM and ID use the same authenticated account inbox. A successful dispute
screen, extension, dormancy detection, follow-up or claim request now
records an owner notice in the signed control transaction. A refused
screen or a takedown counter does not create a namespace owner notice.

Delivery means that the immutable event and the source delivery timestamp
committed together. It does not mean anyone has opened the message.
Reading or marking it never changes a deadline, accepts a claim, grants
access or transfers a name. Each account keeps its own read state.

Use the existing `AccountNotifications.handle` inbox, resolve and mark
commands. A namespace notice identifies the event, the namespace, its
current spelling and the reason. Dispute cards show the active evidence
deadline for that round. They update after an extension and show a closed
period after a decision. The shared review panel resolves the event again
before opening it. No notice includes a reporter, claimant, evidence,
case file or operator rationale.

The active account must own the namespace in the same ownership era or
hold a current group mandate. Supply the namespace controller's trusted
`membership(group, actor, "notice", namespace, era)` lookup for group
access. It must return a verified membership graph ID. Follows, operator
status and knowledge of the event ID do not establish ownership.
Classification and a full freeze still restrict the view.

For catalogs predating inbox delivery, call `inbox.deliverPending()`
until it returns fewer than 32. Each call is one bounded transaction.
Opening the newest inbox page also advances one batch. A retry preserves
the event identity and previous read marks.

Run `node --experimental-transform-types --test test/namespace-owner-notices.test.mjs`
and `node --experimental-transform-types test/namespace-owner-browser.mjs`
from `pkgs/id-explorer` on Fleet. The tests use an isolated SQLite
catalog, workerd, signed device sessions and private Chromium pages.
No public route or external delivery service is installed.
