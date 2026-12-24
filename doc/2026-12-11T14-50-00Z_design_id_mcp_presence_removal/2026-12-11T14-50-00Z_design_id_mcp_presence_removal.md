# Remove the unsupported v1 MCP presence setter (#22376)

Lane: code-j. Inventory: IDEA-0318. Survey disagreement: WEB-13.

## Request and decision

Remove `presence.set` from the pinned agents-in-worlds MCP definitions and
translator dispatch. Do not add a world-session frame. The world protocol
represents presence by joining a connection; `world.leave` closes it. A setter
with no protocol action is not a usable v1 tool. The remaining seven tools keep
their existing order, commands and ceiling keys. The `presence` ceiling for join
and leave is unchanged. Remove the now-unused `NoFrameMapping` error variant;
a direct call to the removed name returns `UnknownTool`, before or after join.

This intentionally changes the pinned definition hash. A running session that
is presented the changed definitions must terminate under the existing
anti-poisoning rule, not silently accept a new surface. New sessions pin the
seven-tool definitions. It does not alter the separate general MCP gateway.

## Evidence and alternatives

Live sources read: `pkgs/id/crates/id-caps/src/mcp_bridge.rs`,
`pkgs/id/crates/id-worlds/src/world_session/types.rs`, and the book's
`reference/websockets.md` world-frame vocabulary. There is no presence setter
frame. Keeping an advertised tool that always fails preserves the mismatch;
adding a frame grows the shell protocol without a specified setter contract.
Removal is the bounded resolution selected on #22376.

Atlas query `presence.set MCP presence join WEB-13`, context `public-surface`
(shareable ceiling), query_id `01a26591-e97b-78b4-b600-6385c01d0d12`, returned no
shareable matches. This is not evidence that no prior decision exists.

## Verified when

The exact discovery oracle is the ordered list of seven supported tools. The
surface integration test must successfully translate every discovered tool with
valid arguments; `presence.set` must be unknown with and without a joined
session and must not change session state. A unit regression must prove that
presenting the former eight-tool definitions terminates a session pinned to the
new set. Dispatch focused `id-caps` tests through Fleet Actions. Update all live
book statements and IDEA-0318 in the same PR; dated historical sources stay intact.
