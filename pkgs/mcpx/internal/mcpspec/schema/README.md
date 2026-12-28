# Vendored MCP schemas

Copied verbatim from github.com/modelcontextprotocol/modelcontextprotocol at commit
`046fa30efd374370afb87ef830bd788eac5f217e`: `schema/<rev>/schema.json` and, where the revision ships them,
`schema/<rev>/examples/**`.

Licence: the spec repository's `LICENSE` is copied beside this file. At that commit the project is moving from MIT
to Apache-2.0; schema contributions are under Apache-2.0 or, where relicensing consent was not given, MIT. Both
permit vendoring with the notice kept.

These files exist only for tests (`internal/mcpspec` is imported from `_test.go` files, never from the binary). To
refresh, copy the same paths from a newer commit and update the hash above.

## Scheduled verification & fleet registry

- **Scheduled CI workflows:** Vendored MCP schemas are exercised nightly by [`.github/workflows/mcpx-conformance.yml`](../../../../../.github/workflows/mcpx-conformance.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `10–30 min` per-job timeouts) and [`.github/workflows/mcpx-test.yml`](../../../../../.github/workflows/mcpx-test.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, `5–75 min` per-job timeouts).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../../doc/fleet-schedule-registry.md).
