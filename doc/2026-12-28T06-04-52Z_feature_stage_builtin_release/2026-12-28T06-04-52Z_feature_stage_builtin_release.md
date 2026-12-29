# Match a staged built-in to a promoted graph release

2026-12-28 06:04:52 UTC · #32440, #32442, #32473, #32290, #32431

A publisher can already promote a single first-party graph release. The browser stage separately carries a catalog row and a module. The operator needs to know that these are the exact approved objects before advancing the name.

## Decision

Keep the signed named release and verified closure authoritative. Have the private release host select an immutable revision, application ID, namespace, exact path and binding, expected previous binding and exact source and platform IDs. Compare the staged row, bytes and version to that independent selection and to the verified release. Require the existing catalog gate for the exact candidate. Repeat the host authorization throughout closure verification and immediately before advancing. Keep all public reads and deployment configuration unchanged. No release keys or authority enter an app or the staged catalog.

## Recovery and evidence

Process one selected app at a time. A failed candidate leaves the last promoted version intact. An identical retry must reopen the retained proof without a new transfer or history entry. A different concurrent promotion must surface a conflict. Retain private evidence for each successful selection. Exercise a real staged Checklist build, mismatches, withdrawal, interruption, retry, changed permission and predecessor fallback on Fleet. Live release still requires #32290 and a verified main candidate.
