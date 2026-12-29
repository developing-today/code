# Native fleet queue client path

Decision for [code#22556](https://github.com/developing-today/code/issues/22556),
recorded 2026-12-12: **fleet CLI/broker → D1 HTTP query API** through the D1
gateway, speaking Hrana/libSQL over `/v2/pipeline`. Native clients do not call
the hosted queue door.

The selected endpoint is
`https://d1-gateway.developing-today.workers.dev/db/fleet-queue`, backed by D1
database `fleet-queue` (`c17186b0-e27f-4b0b-9429-54c1ecf2f4fb`). In the native
client, `TursoBackend` names the Hrana transport and compatibility surface; it
does not imply that the physical database is Turso. The default is declared by
`DEFAULT_TURSO_URL` in
[`core.rs`](../../crates/fleet-queue/src/turso_queue/core.rs), and the broker
can override it with `QUEUE_BROKER_TURSO_URL`.

The hosted queue door remains a separate Worker client of the same D1 database
through its `QUEUE_D1` binding and `D1QueueStore`. Keeping that Worker API and
the native SQL client separate avoids routing native broker transactions
through a second queue-command implementation.

This records the client-path choice for #22556. It does not claim row-count
parity, claim/lease acceptance, event-drain route verification, or completion
of the overall cutover. The configured native endpoint is also recorded in the
[consumer inventory](fleet-queue-consumer-inventory.md); the deploy and
one-cycle rollback posture remains the one in #22556.

## Related documentation

- [Fleet schedule registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of recurring fleet automation, scheduled GitHub Actions workflows, and host timer cadences across the estate.
