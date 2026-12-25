# Sync, replication and FileOps

## Discovery: gossip, mDNS, DHT, bootstrap

A node finds peers four ways, and each way has a literal switch on `id serve`.

Gossip is the default wide-area mechanism. Peers announce on a gossip topic and hear announcements from others. The topic fallback constant is `id-peer-discovery-v1` and the topic-secret fallback constant is `id-public-discovery-v1`. The operative defaults normally come from the embedded `defaults.json` (shipped content: mode `append`, topic `id-peer-discovery-v1`, topic secret `id-public-discovery-v1`, plus optional bootstrap and web binding entries), and `--no-default-topic` makes serve fall back to the hardcoded constants. `--topic` and `--topic-secret` override. `--no-gossip` turns gossip discovery and announce off; `--gossip` forces it on, and the two flags conflict. Disagreement CLI-6 (resolved in `crates/id-cli/src/cli/mod.rs`): older `--topic` help text presented the fallback constant as the default; current `--help` states directly that a stock serve reads `topic` and `topic_secret` from `defaults.json` first and falls back to the hardcoded constants only when `defaults.json` supplies no value or `--no-default-topic` is passed.

mDNS is local discovery, on by default. `--no-mdns` disables it on both `serve` and the remote file commands.

The DHT is mainline DHT address lookup and publishing. It is off by default. `id serve --dht` enables it, and the lookup code lives in `id-sync` behind the `dht` cargo feature; the flag exists in the parser regardless of the feature. Disagreement DES-6: the older documents named three different discovery mechanisms (ARCHITECTURE.md said mDNS plus Iroh's DHT; the 2026-03-22 peer-discovery record says iroh-gossip plus a distributed topic tracker; the README said only local discovery). The shipped flags above are the code's answer: gossip, mDNS and opt-in DHT coexist. The README and `ARCHITECTURE.md` now state that same answer, so DES-6 is reconciled in those documents; the 2026-03-22 record remains as history.

Bootstrap nodes seed the first contacts: `--bootstrap <IDS>` takes comma-separated node IDs and is repeatable, and `--no-default-bootstrap` ignores bootstrap IDs from `defaults.json`. Relays carry traffic when direct connections fail; `--no-relay` on serve and on the remote commands means direct connections only.

`id peers` reads the result. Its default mode is RPC-then-gossip against a running serve; `--gossip` restricts it to gossip and `--rpc` to RPC. Defaults: `--depth` is `1`, `--max-peers` is `1000`, `--timeout` is `30` seconds.

## The meta protocol and log sync

Commands reach a store through the meta protocol. The ALPN is `/iroh-meta/3` (`META_ALPN = b"/iroh-meta/3"` in `id-sync`). The protocol surface — `MetaRequest`, `MetaResponse`, `MetaProtocol`, `FindMatch`, `TaggedMatch`, and `MatchKind` — lives in `id-sync::protocol`. `MetaClient` lives in `id-cli` (over `id-sync::meta_client`). `MetaClient` chooses between a running serve (detected by the `.iroh-serve.lock` file in the data directory) and the in-process local node, which is why the same `id get` command works with or without a serve running.

Event replication runs on log sync, in `id-sync::log_sync`: p2panda log-sync sessions with a range-sync bridge, exposed as `SyncProtocol`. Ingest of a replicated event ends in one of five outcomes, the same five the hosted bridge records: accepted, duplicate, fork, waiting or refused. Writer sets gate ingest: an event from an author outside the object's writer set is not accepted into that object's projection (see [Identity, the directory and groups](identity-directory.md)).

Friend traffic runs on envelopes. The envelope ALPN is `/id-envelope/1`. The outbox is an append-only journal (`envelope_outbox::Outbox` in `id-sync`), replayed on open, so an undelivered envelope survives a restart. Signed artifacts travel the same layer: four kinds, `friend_remove`, `home_declared`, `document` and `tag`, each a signed body with author, sequence, previous hash, kind and body. Signed announcements (`announcement::{Announcement, SignedAnnouncement}`) carry peer announcements with signature verification.

Federation is a module family inside `id-sync`: `federation` with record join, record store and exchange networking, plus slices covering key lifecycle and revocation, replay guard, signature suites, signer binding, rejection events, conflict reports, sync scope, anti-entropy, peer priority, fanout budget, query grants and privacy, signed receipts, request identity, result dedup, loop inform, routing state, topology probe, claim log, takeover response, receipt contradiction, peer classes and the ingest gate. The federated query fan-out and peer trust class designs that extend this family are design records, carried in [Design: sync, replication and FileOps](../design/sync-fileops.md). In the shipped codebase, log sync in `id-sync::log_sync` uses `/id-sync/1` (`SYNC_ALPN`) and `/id-sync/2` (`SYNC_ALPN_V2`), while event-store range sync in `id-events::event_store::sync` uses `/id-range-sync/1`. Sibling shipped ALPNs include `/iroh-meta/3` (`META_ALPN`), `/id-envelope/1` (`ENVELOPE_ALPN`), `/id-artifact-push/1` (`PUSH_ALPN`), `/id-artifact-pull/1` (`PULL_ALPN`), `/id-fed-exchange/1` (`EXCHANGE_ALPN`), `/id-chained-relay/1` (`CHAINED_RELAY_ALPN`), `/id/public-services/1` (`dht::directory::ALPN`), `/id/replay/1` (`replay::ALPN`), and in `id-worlds`, `/id-program-registry/1` (`REGISTRY_ALPN`), `/id-world/1` (`WORLD_ALPN`), `/id-world-replication/1` (`REPLICATION_ALPN`), and `/id-ssh-tunnel/1` (`SSH_TUNNEL_ALPN`).

## FileOps: one implementation, three rules that decide outcomes

FileOps (`crates/id-sync/src/fileops.rs`) is the single implementation of put, rename, copy, delete and transfer for the CLI, the REPL, the meta protocol and the web layer. A file is a name bound to an immutable blob hash, plus tag-store metadata (see [The file core: content addressing, names and tags](file-core.md)). Three rules decide the outcomes users see:

Rule 1 — archives belong to their owner, and only the owner takes them away. A rename or replace archives the previous binding as `{name}.archive.{unix-ts}` (collision-bumped, claimed under an in-process lock). The archive records `archive.owner`; the live name records `archive.rename` or `archive.replace`. There is no per-archive delete. Deleting the owner deletes its archives with it.

Rule 2 — delete is a hard delete of the name, and blob bytes outlive it. `FileOps::delete` removes the name, its metadata and its owned archives in one operation. The blob bytes stay in the store until garbage collection, because another name or a hash-only holder can still reference the same hash. The web layer's delete is a different operation built on top: a soft delete with a matching restore (`POST /api/delete`, `POST /api/restore`, `POST /api/hard-delete` for the permanent form).

Rule 3 — transfer moves bytes server to server, never through the client. `id send <SOURCE_NODE> <NAME> --to <DEST_NODE>` instructs the source server to push the file to the destination with the source server's own identity; no bytes pass through the client process. The web form is `POST /api/files/send` (#5346), and the library form is `id_sync::transfer` (server-to-server file transfer, #5345), re-exported at `id::transfer`. `--as <NAME>` names the file at the destination, and `--replace` archives the old destination file first, under Rule 1.

A note on numbering: the three rules above are stated in the order this chapter presents the FileOps survey material (archive ownership, delete semantics, transfer path). The surveys attest each rule's substance — archive ownership and the absence of per-archive delete, hard delete with blob survival, and the server-to-server push — in web-config survey §5.4 and CLI survey §1.4. The source states the same invariants as bulleted module-doc items in `crates/id-sync/src/fileops.rs` (`# Semantics` and `# Name and archive contract`): put verifies the blob before creating the name, rename and copy archive what they replace, and delete is a hard delete with blob survival and no per-archive delete. The source carries no numbered Rule 1–3 list; the numbering here is this chapter's presentation order, not the source's.

Copy and rename complete the operation set. Both refresh the identity metadata keys `name`, `file` and `path` on the destination. Rename archives the source binding under Rule 1 when the destination already holds a file; the exact archive-on-rename trigger is recorded in the web-config survey as the rename handler's optional archive of the original or replaced file (`POST /api/rename`).

## Replica and mirror

Two commands keep a second copy of a world without hosting it.

`id world mirror <NODE> --capability <C>` runs a local replica endpoint that accepts sync connections. It is not a world host (the F13.8 boundary in [Worlds and the Roc guest runtime](worlds.md)). `-f`/`--follow` keeps it syncing; `--dir <PATH>` makes the replica persistent; `--timeout-secs <N>` defaults to `30`, with range `0..=86400`.

`id world replica <NODE> --dir <DIR> --admin-token <T>` is the operator form. `--dir` is required. `--once` runs a single pass and conflicts with `--follow`; `--source <HEX>` pins a source; `--lease <FILE>` takes a lease file. Its `--world <NAME>` flag is the only world-command flag with a clap default: `lobby`.

World journal replication as a network service — read replicas over a signed stream (F12.13, #806) — is a design record, carried in [Design: sync, replication and FileOps](../design/sync-fileops.md). The shipped replication surface is the mirror and replica commands above, plus the log sync of the event store.

## The walk skeleton: the sync model in miniature

`id walk` is the walking skeleton for #9106, the extensible-primitives and federation programme. It is a complete, small sync system: signed records, heads, conflicts and peer sync, with demo keys. It is not feature-gated; it works in a `--no-default-features` build (CLI survey §3). Every command takes the node directory first, and one process holds a node directory at a time.

- `id walk init <DIR> --name <NAME>` — create a node directory. `--name` is required. Re-initialising keeps the records, and the recorded name must match.
- `id walk write <DIR> --as <alice|bob> --text <TEXT>` — write a record. `--as` and `--text` are required. Writers are demo keys derived from the name. `--parent <HEX>` is repeatable; omitted, the write parents on the current heads; two or more parents resolve a conflict. The command prints an `id://…` address for the record.
- `id walk read <DIR> <ADDRESS>` — read a record by its address. Reading a record the node does not hold is an error, not a fetch: the walk never retrieves on read.
- `id walk reports <DIR>` — print heads and conflict reports.
- `id walk serve <DIR>` — run until interrupted; prints a peer token of the form `<endpoint-id>@<socket-address>` (shown in backticks; the token is the two parts joined by `@`).
- `id walk sync <DIR> --peer <TOKEN>` — sync with the peer named by the token. `--peer` is required.

The walk is the proof of the sync model because it isolates the model's moving parts at demo scale. Two node directories diverge by writing under different demo keys, converge by `walk sync`, and surface their divergence as heads and conflict reports rather than hiding it. Records move only during sync, never during read — the same rule the full system states as ingest outcomes and writer-set gating, reduced to six commands. The full command reference is in [Gallery, match-audit and walk](../reference/cli-gallery-walk.md).

### Read a conflict report on two peers

Compare the report's shared conflict key, common base and two version
addresses. The report ID itself is local: it includes how each version
arrived at that node. Two peers can show the same conflict with different
report IDs. Repeating sync from the other peer before resolution should
leave both heads and each local report intact.

After a new record names both heads as parents, each node closes its own
report. The merged record becomes the only head, but both original edits
remain readable by address in the demo. [The two-node Fleet test](https://github.com/developing-today/fleet/actions/runs/50378098717)
checks that after reopening both directories. It uses demo identities and
does not establish production retention, editor conflict handling, or
automatic resolution on other hosts.

## Recover an offline edit without duplicating its effect

The [local-first sync research](https://github.com/developing-today/code/issues/27735) distinguishes an optimistic edit from a confirmed write. ID has evidence for two pieces of that design, not for the whole flow on every host:

| Evidence                                                                                                                                                                                                                 | What it does not prove                                                                                                                                                                                                           |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `id walk` exposes divergent heads and conflict reports after explicit peer sync.                                                                                                                                         | The demo uses local directories and demo writers. It is not a browser's optimistic rebase or an authorization check for a partial subscription.                                                                                  |
| The `id-store` test `durable_outbox_pending_entry_drains_cleanly_after_restart` commits an operation, makes its delivery hook fail, reopens the file ledger and outbox, then verifies one successful retry after reopen. | This is a recreated pipeline in one test process with a controlled hook. It does not model a server that accepted a submission before its acknowledgment was lost, user-visible conflict resolution, or delivery across devices. |

For an interrupted [field form submission](https://github.com/developing-today/code/issues/22589), test the missing boundary: commit on the receiving host, hold back the acknowledgment, then restart the client and resubmit the **same** operation. Check that the draft was still available before retry, the host returns the original receipt, and there is exactly one durable submission. Repeat on a second host before treating that result as portable. Keep read subscription and write retry evidence separate; seeing a replicated row is not proof that a pending local operation was acknowledged.

## Membership vs consensus: the SWIM/Raft boundary

Two planes, kept separate by rule (issue #24058):

- **Control plane — small, strongly consistent.** Raft-class consensus is reserved for small, fixed quorums guarding control-plane state that must not fork: control-plane membership itself, leader election, and shared configuration. A Raft quorum stays small (single digits); it never carries per-object data replication and never scales with the peer fleet.
- **Membership and discovery — gossip at fleet scale.** Large-fleet membership and peer discovery stay gossip-based, as shipped: iroh-gossip announcements, mDNS locally, and the opt-in DHT. No SWIM or Lifeguard implementation ships today (repo searches at the time of writing: `SWIM` — only a seed-wordlist hit; `Lifeguard` and `memberlist` — none), and no Raft implementation ships either; event replication is log sync gated by writer sets, not consensus.

Guidelines that bind any future work crossing this boundary:

`id world replica <NODE> --dir <DIR> --admin-token <T>` is the operator form (`WorldReplicaArgs` in `crates/id-cli/src/cli/world.rs`). `--dir` is required; `--admin-token` also reads `ID_WORLD_ADMIN_TOKEN`. `--once` runs a single pass and conflicts with `--follow`; `--source <HEX>` pins a source; `--lease <FILE>` takes a lease file; `--addr` is repeatable for direct socket addresses. Its `--world <NAME>` flag defaults to `lobby` (and reads `ID_WORLD`); other `id world` subcommands also carry clap defaults (such as `--timeout-secs` `30` on `mirror`, `--via` `iroh`, and duration/count defaults on lease and diagnostic commands).
Federation is a module family inside `id-sync`: `federation` with record join, record store and exchange networking, plus slices covering key lifecycle and revocation, replay guard, signature suites, signer binding, rejection events, conflict reports, sync scope, anti-entropy, peer priority, fanout budget, query grants and privacy, signed receipts, request identity, result dedup, loop inform, routing state, topology probe, takeover response, peer classes and the ingest gate. The federated query fan-out and peer trust class designs that extend this family are design records, carried in [Design: sync, replication and FileOps](../design/sync-fileops.md). On the wire, `id-sync` and `id-events` ship dedicated ALPNs per protocol family rather than multiplexing all sync traffic onto one handshake: `/iroh-meta/3` (`protocol::META_ALPN`), `/id-sync/1` (`log_sync::SYNC_ALPN`, raw-header compatibility) and `/id-sync/2` (`log_sync::SYNC_ALPN_V2`, signed-carrier log sync), `/id-range-sync/1` (`id_events::event_store::sync::ALPN`, `serve`'s own range-sync sessions, deliberately split from `/id-sync/1` under #179), `/id-envelope/1` (`envelope_net::ENVELOPE_ALPN`), `/id-artifact-push/1` and `/id-artifact-pull/1` (`artifact::{PUSH_ALPN, PULL_ALPN}`), `/id-fed-exchange/1` (`federation::exchange_net::EXCHANGE_ALPN`), `/id-chained-relay/1` (`relay_ingest::CHAINED_RELAY_ALPN`), `/id/public-services/1` (`dht::directory::ALPN`), `/id/replay/1` (`replay::ALPN`), and `/id-program-registry/1` for the program registry.
Federation is a module family inside `id-sync`: `federation` with record join, record store and exchange networking, plus slices covering key lifecycle and revocation, replay guard, signature suites, signer binding, rejection events, conflict reports, sync scope, anti-entropy, peer priority, fanout budget, query grants and privacy, signed receipts, request identity, result dedup, loop inform, routing state, topology probe, takeover response, peer classes and the ingest gate. The federated query fan-out and peer trust class designs that extend this family are design records, carried in [Design: sync, replication and FileOps](../design/sync-fileops.md). In the shipped codebase, log sync in `id-sync::log_sync` uses `/id-sync/1` (`SYNC_ALPN`) and `/id-sync/2` (`SYNC_ALPN_V2`), while event-store range sync in `id-events::event_store::sync` uses `/id-range-sync/1`. Sibling shipped ALPNs include `/iroh-meta/3` (`META_ALPN`), `/id-envelope/1` (`ENVELOPE_ALPN`), `/id-artifact-push/1` (`PUSH_ALPN`), `/id-artifact-pull/1` (`PULL_ALPN`), `/id-fed-exchange/1` (`EXCHANGE_ALPN`), `/id-chained-relay/1` (`CHAINED_RELAY_ALPN`), `/id/public-services/1` (`dht::directory::ALPN`), `/id/replay/1` (`replay::ALPN`), and in `id-worlds`, `/id-program-registry/1` (`REGISTRY_ALPN`), `/id-world/1` (`WORLD_ALPN`), `/id-world-replication/1` (`REPLICATION_ALPN`), and `/id-ssh-tunnel/1` (`SSH_TUNNEL_ALPN`).
1. **Do not put consensus in the data path.** Replicated objects converge through log sync and writer-set ingest gating (above). A design that needs a quorum to accept an ordinary object write is on the wrong plane.
2. **SWIM without Lifeguard is not acceptable.** If SWIM-style probing is ever adopted for failure detection, Lifeguard's Local Health Awareness is required with it: a node under local stress (slow event loop, packet loss on its own link) widens its suspicion of others instead of declaring healthy peers dead. Fixed suspicion timeouts alone turn one node's bad day into fleet-wide false evictions.
3. **Gossip-discovered routes are hints, and RPCs on them are epoch-checked.** Discovery output is untrusted: any RPC sent to a route learned from gossip carries the sender's membership epoch (incarnation), and the receiver rejects calls from a stale epoch. A route from an older membership epoch must never silently serve current traffic.
4. **Gossip never carries authority.** Membership in a gossip topic grants no write access; signatures and writer sets gate ingest regardless of how the sender was discovered. This is already the shipped rule for event replication, and the boundary work must not weaken it.
