# Fleet machine placement reader

The `fleet-machine-placement` package installs the machine-registry selector
with its runtime Python modules and PyYAML dependency. Build it with:

```sh
nix build .#fleet-machine-placement
```

Queue clients invoke the reader before an automatic claim. Each execution
host configures `FLEET_MACHINE_PLACEMENT_REGISTRY` and `FLEET_MACHINE_ID`
together; `FLEET_MACHINE_PLACEMENT_BIN` may point to this package's
`bin/fleet-machine-placement`. The registry path should reference the live,
watchdog-managed registry because health is a cache and stale health removes a
machine from placement. These settings belong in the queue-client/worker
environment, not on the queue-broker server.

To include machine and health-tier values in emitted placement records, also
configure `FLEET_PLACEMENT_POLICY` and `FLEET_PLACEMENT_RECORD_BIN`.

## Scheduled verification & fleet registry

- **Companion placement Go module workflow:** [`.github/workflows/placement-build.yml`](../../../.github/workflows/placement-build.yml) runs on a daily `23 7 * * *` (`07:23 UTC`) schedule and `workflow_dispatch` (`build` job, `15 min` timeout, verifying `go mod tidy`, `go build ./...`, `go vet ./...`, and `go test ./...` for `pkgs/fleet/placement`, which provides `placement-record`).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md).
