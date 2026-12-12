# Host record jurisdiction metadata (#3898 bounded slice)

Persist an optional jurisdiction label in `WorldRecord`, preserving old host files as unassigned. Add an explicit `HostFile::bind_jurisdiction` operation: a first assignment succeeds, the same assignment is idempotent, and a different assignment fails without mutation. Keep the field private with a read-only accessor. Accept the existing partition-label syntax (nonempty ASCII `[a-z0-9-]`, at most 63 bytes), including when deserializing; syntax does not establish account authority or provisioned placement.

Callers must supply a trusted value and explicitly save the host file. No caller is wired in this slice. No account, directory name, filesystem path or journal is consulted to guess a jurisdiction. Rebuild leaves records unassigned. This is supervisor catalog metadata, not a replacement for the durable journal fence, a concurrent disk compare-and-swap, or a security boundary against editing/replacing the catalog. Runtime routing, shard creation and guest admission are excluded.

Verified when: the existing `partitioned_host_storage` roundtrip oracle preserves a label through load/save; legacy and rebuilt records remain unassigned; generated valid label pairs prove idempotence and rejection without record mutation; malformed assignments and persisted labels fail closed. Cargo verification is dispatched remotely, not run on this seat.

References: [world partition design](../2026-11-01_design_id3397.md), [issue #3898](https://github.com/developing-today/code/issues/3898).
