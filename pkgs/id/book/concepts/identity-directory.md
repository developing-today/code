# Identity, the directory and groups

## Two identities per node

Every node holds two identities: a server identity and a client identity. `id id` prints the server identity; `id id --client` prints the client identity. Each identity is an Ed25519 keypair in its own key file. The file names are constants from `id-core`: `KEY_FILE = ".iroh-key"` for the server key and `CLIENT_KEY_FILE = ".iroh-key-client"` for the client key, both relative to the data directory. The node ID that other commands take as a remote target is the 64-hex form of the identity key; parsers reject a value that is not 64 hex characters with `invalid node ID: must be 64 hex characters`.

Almost every identity command takes `--client` to act on the client identity instead of the server identity. The exceptions are `id keyset recovery status` and `id keyset enrol-accept` (which reads the joining device's key file directly), neither of which takes `--client`.

## Keys: export, import, seed phrases

`id key` manages the raw key files. Passphrases are always hidden prompts, never flags. The commands are:

- `id key export <OUTPUT>` — write the key to a file; `--client` selects the client key.
- `id key import <INPUT>` — read a key from a file; `--client` selects the client key, `--replace` permits overwriting an existing key.
- `id key export-seed` — print a 24-word seed phrase once; it writes no file.
- `id key import-seed` — restore a key from a seed phrase; `--client` and `--replace` apply.

The failure shapes are exact: a short passphrase fails with `passphrase must be at least {MIN_PASSPHRASE_BYTES} bytes` (`MIN_PASSPHRASE_BYTES = 8` in [`crates/id-core/src/key_envelope.rs`](../../crates/id-core/src/key_envelope.rs)), mismatched passphrases fail with `passphrases do not match`, and a file that is not a 32-byte key fails with the message that the path `is not a 32-byte key file`. The seed phrase mechanism is the `seed_phrase` module in `id-core`. The local key envelope — the identity key wrapped under a passphrase (`MAGIC = b"IDKEY"`, `VERSION = 1`) — is [`key_envelope`](../../crates/id-core/src/key_envelope.rs) in `id-core`, with a design record dated 2026-11-04.

## Keysets and guardians

A keyset turns one identity into a set of device keys under an authorization log. Keyset records live in JSONL files: `.id-keyset.jsonl` for the server identity and `.id-keyset-client.jsonl` for the client identity. Every `id keyset` subcommand takes `--client` except `recovery status` and `enrol-accept`. The commands are `show`, `explain [--key <HEX>]`, `enrol <DEVICE_KEY_FILE> --label <NAME>` (the label is required), `enrol-offer --label <NAME>`, `enrol-accept <OFFER> <DEVICE_KEY_FILE>`, `enrol-complete <ACCEPT>`, `device-qr`, `revoke <DEVICE_KEY>` with `--reason <TEXT>` defaulting to `revoked`, `rotate <NEW_ADMIN_KEY_FILE>`, `guardians <GUARDIANS>... --threshold <N>` (the threshold is required), `recovery`, and `checkpoint`.

First keyset use migrates a single-key account through a genesis record. The identity ID does not change in the migration.

Guardians are the recovery path. A guardian set with a threshold is recorded by `id keyset guardians`. Recovery then runs as a six-step exchange over a relay file; `--relay <FILE>` is required on all six subcommands:

- `id keyset recovery publish --relay <FILE>` — publish the recovery material.
- `id keyset recovery request <IDENTITY> --relay <FILE>` — open a request; `--reason <TEXT>` defaults to `lost every key`.
- `id keyset recovery approve <REQUEST> --relay <FILE>` — a guardian approves.
- `id keyset recovery cancel <REQUEST> --relay <FILE>` — cancel the request.
- `id keyset recovery status <REQUEST> --relay <FILE>` — read the request state.
- `id keyset recovery complete <REQUEST> --relay <FILE>` — finish the recovery.

The library code is in `id-directory`: `keyset`, `keyset_explain`, `keyset_file`, `keyset_pairing` (offline QR/invite pairing for enrolment and revocation), `recovery`, `recovery_flow`, `recovery_relay`, `recovery_view` and `restored_key`. The fuller ceremony designs — guardian social recovery record formats and successor-key authority (#2382), the keyset authorization log ADR (#2380), and the delegation and cross-signing ceremony — are design records carried in [Design: identity, directory, groups and delegation](../design/identity-directory-groups.md).

## Choosing a recovery path

The relay-file flow above exchanges signed requests, approvals, cancellations
and keyset records. The [relay implementation](../../crates/id-directory/src/recovery_relay.rs)
records first-seen times and persists them across restart; it does not decide
whether a recovery is authorized. A relay can delay delivery and see the
records it carries. Do not describe it as a private mailbox or proof of
independent guardian consent.

For a future multi-device recovery screen, offer different actions for
different failures. This is a design recommendation, not evidence that any
web or Android recovery screen is shipped.

| Situation                                       | First action to offer                                                                                | Boundary and verification                                                                                                                                                                                                                                                                                                                          |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| One device missing, another still trusted       | Revoke the missing device from the trusted device.                                                   | Show the affected identity and device before confirmation. A disconnected device may not have seen the new keyset yet; do not claim revocation has propagated until the receiving host verifies it.                                                                                                                                                |
| No trusted device, enrolled guardians reachable | Request a new successor key through delayed, cancellable approvals.                                  | A quorum authorizes a transition; it does not reconstruct an old key. Distinguish waiting for approvals from waiting for the delay. A missing relay or missing approval must not look like success.                                                                                                                                                |
| Offline recovery materials available            | Open the locally held recovery material and verify the recovered identity before replacing anything. | [SLIP-0039](https://github.com/satoshilabs/slips/blob/master/slip-0039.md) illustrates splitting recovery material into threshold shares. It does not provide a waiting period, cancellation, or an ID compatibility claim. An unavailable backup must not suppress the guardian path.                                                             |
| Supported passkey credential still available    | Consider a device-tested passkey-wrapped backup as a separate option.                                | The [WebAuthn PRF extension](https://www.w3.org/TR/webauthn-3/#prf-extension) provides a credential-associated derivation. Test support and actual restore on the target device before enrollment; never transmit a client-only wrapping key to the server. PRF support alone does not prove that a backup can be recovered on a different device. |
| An offline device reconnects with unsynced work | Preserve a clearly named local copy before requesting a fresh authorization context.                 | A journal writer fence and a document conflict answer different questions. Do not auto-resubmit signed changes under the revoked identity or pretend that fencing reconciles document contents. The [collaboration issue](https://github.com/developing-today/code/issues/26263) owns the editor behavior.                                         |

First verify a two-device drill with synthetic identities: rotate or revoke
from the trusted device, reopen the other device offline, then reconnect with
unsent edits. The old pending copy and current accepted head must both survive
a cancelled recovery; a newly authorized submit should require an explicit
action. Separately, run the guardian drill with a stalled relay and a cancelled
request. Record which state survives restart, not just whether the recovery
dialog closed. Historical readability is a separate check: changing signing
authority neither supplies missing decryption material nor proves old content
was wiped.

A recovery status should keep three claims separate: **identity updated**
(the successor can act), **history linked** (verified lineage links the old
and successor envelopes), and **older content opened** (an authorized
restore actually read and authenticated the selected older version).
Do not infer the third from the first two. If a key or artifact is unavailable,
show which check remains unverified without discarding a surviving local copy
or silently switching the selection to the latest version.

For a recovery drill, use synthetic old and new versions with different
contents. After rotation, reopen after restart and confirm that the UI
identifies the selected version, reports an authorized old-version read only
after it succeeds, and does not substitute the current content when the older
material is unavailable. The [sealed blob conformance tests](../reference/data-stores.md#sealed-blob-migration-conformance)
cover local format and lineage boundaries; they are not a completed
cross-device recovery drill.

## The directory

The directory is the home-server account layer, in the crate `id-directory` (split step 6b, #4409). Its core type is `Directory`, with methods `new`, `open`, `replay`, `replay_read_only`, `append`, `sign_up`, `sign_up_keyed`, `add_key`, `remove_key`, `confirm_email`, `account_for` and `verify_account`, among others named in the library survey.

The directory persists as a journal: `directory.jsonl`, one JSON `DirectoryEntry` per line, in the server-config directory. Replay runs entries through the same `apply` path as live changes. The journal has 17 entry kinds: `account_signed_up`, `account_keyed`, `account_verified`, `account_key_added`, `account_key_removed`, `account_email_confirmed`, `account_email_removed`, `group_created`, `group_updated`, `group_visibility`, `group_deleted`, `member_set`, `tier_set`, `friend_requested`, `friend_accepted`, `friend_removed` and `friend_removal_noted`.

Supporting types are fixed. A directory `Member` is one of two kinds, tagged `account` or `group`. Access levels are `Level`: `access`, `read`, `write`, `manage`, `moderator`, `admin`. Account tiers are `Tier`: `anonymous`, `registered`, `verified`. Account secrets enter the directory only as SHA-256 digests, and the account key domain is `id-account-v1`. Directory groups are the directory's own group records (`group_created` and its sibling entries); they are distinct from the event-log groups in the next section.

Four sibling modules in `id-directory` complete the directory surface: `directory_auth` (in-memory sessions, one-time email confirmation codes, and credential/key/admin-token caller verification), `directory_log` (signed append-only `LogRecord`/`Log` deterministic merge keyed by `(lamport, author, hash)` replayed through `Directory::apply`), `directory_mail` (confirmation mail sinks: outbox directory, external program, or loopback plain SMTP without TLS/login/SMTPUTF8), and `directory_view` (`DirectoryView` transport-uniform visibility projection serialized as JSON over HTTP and rendered as text over SSH).

Admission to a directory runs through seitan, in `id-directory` (modules `seitan` with accept, admit, derive, freshness and token parts). The seitan V2 admission protocol derives invites with HMAC-SHA512 and a scrypt stretch. Invite records carry the magic `IDINV` (V2). The web surface exposes the same flow at `POST /api/seitan/invite` and `POST /api/seitan/admit`. Separately, `id-directory`'s `invites` module handles pasted `EndpointTicket` strings, `id:join?group=G&ticket=T&by=K` links, and inviter-signed invite events with delegation terms. World invites are a separate minting path with their own shape: `id world invite <NODE> --name <NAME>` requires the participant display name, takes `--role` from `spectator`, `observer`, `player`, `guest`, `delegator`, `builder`, `moderator` (documented default `guest`), `--expires-in` (documented default 7 days, maximum 30 days) and `--uses <N>` (at least 1; omitted means unlimited).

Operator provisioning writes directory state at serve startup. The `--server-config` TOML names `[[users]]` entries (a key name, a 64-hex Ed25519 public key as `id`, an optional alias) and `[[groups]]` entries (key, name, a creator user key who becomes Admin, optional alias, and `[[groups.members]]` rows with roles from `pull`, `read`, `write`, `manage`, `admin`). Provisioning is idempotent. The full key list is in [Configuration and environment](../reference/configuration.md).

## Namespace resolution context

`id_store::namespace_registry::RegistryState::resolve_context` resolves a currently defined namespace and returns an owned `NamespaceResolutionContext`. Its equality key includes the normalized server authority supplied by the caller, local `RegistryId`, namespace ID, handler token, handler schema version and captured registry generation. A captured context does not change when the registry mutates; callers needing freshness compare it with a newly resolved context. This is a resolution snapshot, not a cache integration, authorization decision or write-policy enforcement. The method follows `resolve` definition-presence semantics; time-aware reads continue to use `resolve_live`, where expired leases are absent.

## Graph-native upstream name bindings

`id_core::graph::namespace_binding::NamespaceBinding` is the signed `id.ns.binding/v1` payload for an upstream name opinion. It binds an upstream namespace graph and original path components to an opaque stable `LogicalObjectId`, with an explicit comparison mode, `FollowCurrent` or `Pinned` version policy, and required `lease_expires_at`. `open` verifies canonical payload bytes, the envelope signature and domain/context, that the envelope graph matches the namespace, and that the envelope predecessor matches `supersedes`. A verified publisher key is not by itself an authorization decision: the selected upstream's signer policy must admit it.

Time is caller-supplied Unix seconds; a binding is live exactly when `now < lease_expires_at`. `OpenedNamespaceBinding::renew` appends a successor from the same publisher key before expiry, extends the prior expiry, and preserves path, target and pinned version. Expiry changes whether the name is live, never the identity of an existing logical-object bookmark.

`id_store::namespace_binding_resolution` composes these verified records with ordered priority and k-of-n quorum. Callers supply the requested namespace graph, a `NamePath`, `now`, and an explicit publisher-key allowlist for every upstream. Only live bindings with the matching namespace/path/profile and an allowed envelope signer enter the policy; the selector returns every collision from the first matching priority upstream or every candidate for a quorum-winning target. This is a pure selection layer, not network retrieval, persistent caching, curation, dispute trails or target-rebind UI.

`id_core::graph::namespace_delegation::NamespaceDelegation` is the graph-native signed `id.ns.delegation/v1` record. It grants one delegate publisher key a finite, renewable lease over a non-empty component prefix in one namespace graph and comparison profile. `OpenedNamespaceDelegation::covers_binding` requires both records to be live at caller-supplied `now`, graph and comparison-profile equality, the binding publisher key to equal the delegate key, and component-wise prefix containment under the selected comparison profile. The prefix check compares typed components (NFKC then Unicode lowercase for `NfkcCaseFold`), never string prefixes. Only the delegator key may append a renewal, and the namespace binding consumer remains responsible for authorizing the delegator itself.

## Event-log groups

The second group system lives in the signed event log. The model — group record, deterministic fold projection, friendship, policy, wire forms — is owned by `id-events` (`groups` with delegation, event, fold, friendship, policy and wire parts). `id-groups` is the enforcement remainder over that model: group actions, the group log, local warnings, the blob gate and group encryption. Group encryption runs on p2panda-encryption's `DataScheme`, with causal ordering, history modes and welcome chunking bounded by `id_core::frames::MAX_FRAME_BYTES`.

The CLI writes group actions to a log file: the global flag `--groups-log <FILE>`, with runtime default `groups.jsonl` in the data directory. `id group --json` prints one JSON object per action, and an array for `list`. A refused action exits non-zero, and its event stays in the log.

Group creation takes a template. `id group create --template <normal|friendship>` defaults to `normal`. A normal group makes its creator Admin and optionally takes `--max <N>`. A friendship group requires `--with <ACCOUNT>`, has exactly two members, has no Admin unless `--admins-on-create` is passed (which makes both friends Admin), and rejects `--max`: the error is `a friendship has two members, so it takes no --max`.

Membership commands are `id group add <GROUP> <MEMBER>` with `--role` defaulting to `read`, `id group role <GROUP> <MEMBER> <ROLE>`, `id group remove <GROUP> <MEMBER>`, `id group policy <GROUP>` and `id group list`. Removal takes `--mode` from `server-default`, `revoke`, `transfer`, `keep-prior`, `reassign-to-group`; the successor flags `--successor-kind` and `--successor <ACCOUNT>` require `--mode transfer`. Group status surfaces report member count, size tier, and device re-add churn inside `CHURN_WINDOW_SECS` via `id-groups::groups::churn` (`GroupStatus`, `readd_times`; IDEA-0306, #22363 / #31789), wired into both `crates/id-cli/src/commands/group.rs` and `crates/id-web/src/groups.rs`.

One command is a stub, and the book states it plainly. `id group join <INVITE>` parses the invitation ticket, then always fails: `group join is unavailable: invitation parsing works, but admission and network acceptance are not implemented yet; no group membership was recorded`. No group membership is recorded by that command. The top-level clap help (`crates/id-cli/src/cli/mod.rs`) once listed `join` among the `group` verbs (disagreement CLI-9, resolved — it now lists only `create`, `policy`, `add`, `remove`, `set roles`, and `list`), while the verb's own help and handler record it as unavailable.

## Delegation and revocation

Delegation is two top-level commands over the group log. `id delegate <GROUP> <GRANTEE>` grants a role: `--scope <ROLE>` defaults to `read`, `--redelegate` permits the grantee to delegate further, `--expires-at <UNIX_SECONDS>` sets an optional signed expiry bound, and `--mode` takes `keep_prior`, `cascade` or `transfer`. The command prints the delegation's event ID. `id revoke <GROUP> <GRANT>` revokes, where the grant argument is the event ID that `delegate` printed. Both commands accept `--json`.

The same delegation vocabulary is present in the event store's group projection (`id_events::groups::delegation`) and in the world layer's agent delegation (`id_caps::agent_delegation`, with `Delegation`, `JoinGrant` and `verify_join`). The generic invite-delegation design — encoding, depth, leakage and group live-set semantics — is a design record, carried in [Design: identity, directory, groups and delegation](../design/identity-directory-groups.md).

## Writer sets

A writer set names the set of authors whose events count for an object. The types are in `id-events`: `idset::{WriterSet, Entry, Excludes}`, with the view projection `idset::view::expand_set`. Writer sets are also a sync gate: `id-events` owns writer sets and sync gating together, so the set decides whose writes a node accepts during ingest.

The CLI surface is `id writer-sets`, with `--event-store` as its store (runtime default `events` in the data directory) and three subcommands: `show <EVENT>`, `expand <EVENT>` (with `--resolution <HEX>` and `--retro`), and `discover` (with `--scope <SCOPE>` and `--resolution <HEX>`; no scope means all sets). The writer-set v2 design — view-as-object, set algebra, federation and discovery v2 — is a design record carried in [Design: sync, replication and FileOps](../design/sync-fileops.md). The shipped surface is the v1 projection and discovery above.

## Canonical living specifications and CI

- **Core wire & envelope constants:** [`key_envelope.rs`](../../crates/id-core/src/key_envelope.rs) (`MIN_PASSPHRASE_BYTES = 8`, `MAGIC = b"IDKEY"`, `VERSION = 1`) and [`frames.rs`](../../crates/id-core/src/frames.rs) (`MAX_FRAME_BYTES = 1024 * 1024`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations, ceilings, and provider contracts paired with `id_caps::agent_delegation`.
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host Plaza ABI v1 boundary for worlds consuming directory identities and invites (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC`, plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC`, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
