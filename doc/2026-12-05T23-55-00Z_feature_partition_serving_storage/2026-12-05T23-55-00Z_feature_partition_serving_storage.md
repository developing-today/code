# Partition-local non-hosted serving storage (#3898)

Lane oc-code-03: non-hosted `serve --world-partition P` selects `.id-worlds/partitions/P/worlds` as its durable world root. Unscoped serving retains `.id-worlds/<world>`. Partition and world names must be validated before path construction. Visibility, creation refusal, byte accounting, journal open and records namespace use the same selected path. Binding validation remains required inside that root.

Legacy partition-bound flat directories are not consulted by partitioned serving: fail closed with no fallback and no automatic migration. Operators must explicitly arrange a verified offline migration before using existing data in the new layout. Unscoped serving's existing flat behavior is unchanged.

Hosted serving is deliberately excluded: `--world-host` plus `--world-partition` is refused after configuration merges, since HostLifecycle and host control still use flat paths. Do not split control and serving roots silently. A later host-root migration must update both together. `host.rs` is unchanged.

Verified when: partition serving tests show independent same-name worlds, no consultation of flat/foreign/unassigned data, path agreement across listing/creation/stat/open and fail-closed invalid components. A property test uses the explicit partition/world path product as its oracle. Config tests must refuse the hosted combination even when merged from TOML. Existing in-file tests remain in the registered serve suite; no dependencies added.

This is a bounded slice, not completion of #3898: caller jurisdiction is not inferred, guests remain disabled, and hosted migration and broader authorization work remain separate.
