# Join a signed world from the terminal with an ID ticket

People receiving an invitation from `id share` should be able to use it directly in the full-screen terminal. Previously the shell required a separate node ID and capability, and a manually supplied hash disabled release verification. Converting an invitation to those flags would lose the publisher, signed release and named world checks.

## Approach

Expose a small decoded destination from the existing CLI invitation parser. Both clients use the canonical ticket and legacy decoders, duplicate-field checks, bounded address hints and explicit-address precedence. Keep the invitation and the capability out of help and diagnostics. Permit a bounded file containing the exact URI as an alternative to passing a bearer ticket in a command argument.

A ticket sets the world and connection target. Keep its release expectations separate from the manual module pin. On each connection verify the host's proof, world, module, release identity and publisher on the stream that carries the join. Never fall back to a manual pin, another world or an unsigned release. Require every returned snapshot to identify the requested world before projection. Refusals use a fixed message rather than echoing a host error.

## Verified when

A ticket produced by the CLI codec yields the same target in the terminal, including endpoint hints and user-supplied overrides. Invalid or conflicting inputs are refused without echoing the ticket. A live signed Iroh world proves the correct binding, rejects changes to any release field and sends a snapshot for the requested world. Existing manually pinned and verified connections remain compatible.
