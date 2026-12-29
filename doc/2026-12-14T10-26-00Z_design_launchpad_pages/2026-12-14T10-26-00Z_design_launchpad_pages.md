# Launchpad identities, Android navigation and collaborative Pages

Drew wants the classic ID editing experience, expressive identities, durable appearance choices and Android links that keep the account context visible.

## Design

Use the public Launchpad origin as the verified Android entry point. Serve a Digital Asset Links statement for the pinned release certificate. Validate every incoming link as untrusted input. Explicit browser launches select a browser and keep its cookie jar independent of the app. The in-app viewer reuses the first-party WebView session.

Keep identity, nickname and hue policy independent. Add a recognisable per-ID avatar and a public profile. Fetch visible activity at read time as the viewer. Never disclose other people's nicknames, hidden groups or private activity. Restore the original Sneak, Arch and Mech themes and expose independent controls for body, heading and monospaced typography.

Port the original ProseMirror document and collaboration model to a small client backed by the public Worker. Use a versioned authority with rebase and bounded deltas. Associate outstanding edits with the active identity and a random tab ID. Cursor presence is ephemeral and drops after inactivity. Keep durable data, access lists and circle membership in the same SQLite authority, so the current membership and grants govern every operation. Make a fork a new private copy. Redact hidden source links. Accept structured edits with bounded, validated embedded raster images, never arbitrary HTML.

## Verification

**Verified when** simultaneous editors converge after racing writes, viewers see peer cursors, access revocation blocks further reads and writes, signed-out visitors can only read public pages, and fork, image and permission rules hold under automated tests. Check small and large viewports, appearance persistence, identity rendering, external browser routing and the live association file. Compare release signing identity and browser assets before announcing the update.
