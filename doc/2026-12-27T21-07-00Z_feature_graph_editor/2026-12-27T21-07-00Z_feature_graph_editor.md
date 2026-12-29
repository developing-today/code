# Authenticated graph editing in the ID client

[Session requirements](https://github.com/developing-today/code/issues/32507)
and the [editor contract](../../pkgs/id/PROSEMIRROR_STEP_CONTRACT.md) require
independent editor identities, a recorded host and exact recovery.

Mount the existing editor in a host-provided private surface. Enter it
before the regular file shell registers its offline worker, identity,
image upload or tags. No grant, keys or addresses come from markup.
Check each newly admitted target against an independent replica, preserve
the encoded step protocol and pair it with a bounded control stream.
One disconnected stream invalidates the pair. Keep the editor's confirmed
cursor and pending steps for rejoin, clearing them on explicit revocation.

**Verified when** two browser processes with separate replica identities
type in the app over both hosted WebSocket and a peer connection, resume
from exactly the missed range, converge without replacing the editor and
match the reopened authoritative database after host loss. Include
negative tests for stale targets, invalid proofs and half-open sockets.
