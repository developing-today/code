# Local-first saves for ID Launchpad

Every hosted player should keep data across sessions before a person chooses a sign-in method. Device writes complete first. A private Cloudflare replica catches up on open, edits and reconnect. A failed upload leaves local work usable. A status control offers retry, opt-out and an explanation of which ID holds the backup. Sharing to the graph remains a separate action.

Anonymous installs reuse the original non-extractable Ed25519 key in IndexedDB, creating it once if absent. A purpose-specific challenge provides save access only. It cannot authorize a public post, a link or a catalog change. A full account takes precedence. Namespaces stay separate on disk and in the cloud, and existing unscoped files belong to the original device. Both parties must prove possession and confirm before linking. Linked IDs can then be selected on another device. No browser credentials, social drafts, arbitrary storage keys or signing keys enter backups.

Use the existing private version graph for player autosaves. For artwork, named flights, notebooks and other save slots, use an owner-specific Durable Object to compare revisions and commit metadata for private objects. A local last-synced record distinguishes an edit from a stale copy. Recover missing data and never discard local work on a conflict. Keep standalone, explicit peer and offline routes independent.

Verified when a browser can save without a login, reload, reconnect after failure and obtain the same bytes on a second authorized device. A different account must see its own files. Unlink and sign-out must preserve the original identities. Test with isolated Worker storage, real browser views and the Android build on Fleet. Check the final APK label and signer separately.
