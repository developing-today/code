# Hosted catalog and storage partition agreement

Issue: [#3898](https://github.com/developing-today/code/issues/3898).

The standalone and supervisor journal openers already enforce catalog/journal equality. The serving `HostedOpener` must additionally compare the catalog to its underlying opener's explicit server-configured partition. A default `WorldOpener::partition()` returns `None` for legacy storage; partitioned `ServeWorlds` returns its configured label. This is not caller identity, placement evidence, or a residency promise.

Existing records require exact equality, including unassigned. New creates persist that explicit partition atomically with their provisional lifecycle record. Admission refuses malformed labels or mismatch before invoking storage. The journal opener still checks its immutable binding under lock; admission never infers authority from the journal, world name, or directory. Existing rollback removes provisional creates or restores the prior asleep state/history when storage returns an error or absence. Rollback persistence failure is reported by the existing warning; no new transaction/crash-recovery guarantee is claimed.

Verified when: the registered `hosted_partition_admission` integration suite demonstrates the three-way equality model over catalog/storage/journal labels, successful configured creation, and exact lifecycle rollback on storage refusal. Command: `cargo test --locked --manifest-path pkgs/id/Cargo.toml -p id-worlds --test hosted_partition_admission`. Compilation runs remotely through Fleet; a submitted run is not a pass.

Out of scope: multi-partition same-name directories, account-authoritative session admission, shard creation, guest enablement, and end-to-end residency. This bounded slice deliberately preserves legacy unassigned operation.
