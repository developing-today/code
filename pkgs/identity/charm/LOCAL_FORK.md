# Identity-local Charm module

This is the identity-owned copy of `github.com/charmbracelet/charm` from
`developing-today-forks/charm` at
`v0.12.7-0.20240623052414-4e00e033848b` (the source pinned before this
replacement). It exists so identity can preserve the Charm Cloud command,
storage, protocol, and HTTP behavior while porting its SSH server off Wish v1.

The local changes replace the Charm module's three SSH/Wish v1 importers with
`charm.land/ssh` and `charm.land/wish/v2`. Keep `go.mod` and `go.sum` tidy in
this module when updating those dependencies. When the upstream fork provides
an equivalent Wish v2 server, replace this local module with that compatible
revision and keep identity's Wish v1 module-graph regression test.
