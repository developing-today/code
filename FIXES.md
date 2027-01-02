## Drive fix-forward r51 worlds round-2 fix lane — set fix12b51-id-worlds-1 (PR #37482)

Cascade verify run 53338514802: 4/5 stems `TEST_RC=0`, personally read in
`joblogs-h/165187747610.log`; only
`shell_listing_invariants_20270101_201039_proptest` still `TEST_RC=101`
(E0382 at test :499). `CLIPPY_RC_id-worlds=101` stopped in dependency
`id-grants` (lib) on the pre-existing `clippy::redundant_feature_names`
baseline (`test-support`) before clippy reached any own test file, so
own-path clippy in the touched file was audited by hand (no
`unwrap`/`expect`/`panic`/`todo`/`dbg!`). Test-side fix only; no
production code, no API change, no assertion weakened, no local cargo run
(CI-first; compile/runtime/clippy proof is the parent's verify).

- **shell_listing_invariants_20270101_201039_proptest** (compile, E0382):
  `prop_assert_eq!(inspection.evidence, …)` at test :474 partially moved
  `inspection`, because `EvidenceStanding` is `Clone` but not `Copy`
  (`pkgs/id/crates/id-worlds/src/shell_listing.rs:408-418`, `String`
  payloads), and `inspection.shows_current_compatibility()` at :499 then
  borrowed the partially moved value. The evidence comparison now borrows
  both sides; the `Compatibility::Matches` comparison directly above it
  gets the same treatment, since `Compatibility` is likewise non-`Copy`
  (shell_listing.rs:387-392, `Incompatible(String)`) and would partial-move
  on the same path. Identical oracles; `shows_current_compatibility()`
  itself is shell_listing.rs:465-472.

Residual risk: this stem has not executed yet (compile-blocked in both
verify rounds) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline.

## Drive fix-forward r51 child fix lane — set fix12b51-id-sync-1 (PR #37480)

Verify-1 run 53327295970: both stems `TEST_RC=101` compile-fail,
personally read in `joblogs-h/165150083896.log`; `CLIPPY_RC_id-sync=101`
stopped in dependency `id-grants` (lib) on the pre-existing
`clippy::redundant_feature_names` baseline (`test-support`) before clippy
reached any own test file, so own-path clippy was audited by hand and the
sibling `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic,
missing_docs)]` header normalized on the transfer file (already present on
the checked_json file). Test-side fixes only; no production code, no API
change, no assertion weakened, no local cargo run (CI-first;
compile/runtime/clippy proof is the parent's verify).

- **audit_143717_transfer_proptest** (compile, E0063/E0027 at test
  :206/:215): `MetaResponse::Send` now carries `replaced: bool`
  (`pkgs/id/crates/id-sync/src/protocol.rs:1226-1239`) alongside
  `already_present`. The constructed response now sets
  `replaced: receipt.replaced`, the decode pattern binds it, and the
  round-trip asserts it — the same field-for-field oracle as the other
  four fields, extended to the new one. Oracles re-checked against
  production: `outcome()` precedence / `pushed_bytes()` / `is_renamed()`
  are `pkgs/id/crates/id-sync/src/transfer.rs:93-114`, and trailing-byte
  refusal is `decode_meta_exact` (protocol.rs:519-527).
- **gemini_r260_checked_json_whitespace_keys_proptest** (compile, invalid
  format capture at test :45): `prop_assert!` stringifies its condition
  into a format string, so the captured `format!("{err:#}")` inside it
  does not compile. Bound to `rendered` first, then asserted — identical
  oracle. Production premise: a duplicated key is refused with
  `duplicate JSON object key {key:?}`
  (`pkgs/id/crates/id-core/src/json_unique.rs:163-167`), so the rendered
  error names `key_a`; `from_slice_without_duplicate_keys`
  (json_unique.rs:197-205) validates then typed-decodes, and truncated
  input loses at least the closing brace, so it is always refused.

Residual risk: neither suite has executed yet (compile-blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; oracles were audited line-by-line against production
above, but compile/runtime/clippy proof is the parent's verify dispatch.

## Drive fix-forward child fix lane — set fix12b48-id-worlds-1 (PR #37203)

Verify-1 run 53282059243 (tag r48worlds1v1): both stems `TEST_RC=101`
compile-fail (E0507 move out of shared reference, 5 sites);
`CLIPPY_RC_id-worlds=101` stopped in the id-grants baseline
(#35382, `clippy::redundant_feature_names` on `test-support`) before clippy
reached any own test file, so own-path clippy cleanliness is by audit
(no `unwrap`/`expect`/`panic` in either file). Test-side fixes only; no
production code, no API change, no assertion weakened.

- **program_bundle lineage/profile:** `ProgramBundle::manifest()` returns
  `&BundleManifest` (`pkgs/id/crates/id-worlds/src/program_bundle.rs:754`),
  whose `lineage: Vec<ProgramIdentity>` (program_bundle.rs:335) and
  `profile: Option<GuestProfile>` (program_bundle.rs:384) are not `Copy`,
  so `prop_assert_eq!` cannot move them out of the borrow. The lineage
  assertion now compares `as_slice()` on both sides (same form as the
  grandchild assertion directly above it); the profile assertion clones
  the `Option<GuestProfile>` — identical oracles.
- **world_audit JSONL round-trip:** `expected` is borrowed from
  `records.iter()`, and `AuditRecord`'s `action`/`outcome`/
  `correlation_id` are `String`
  (`pkgs/id/crates/id-worlds/src/world/actor.rs:40,44,55`), so the three
  decoded-vs-expected comparisons now borrow both sides (`&decoded.action`
  vs `&expected.action`, etc.) — same form as the snapshot comparison loop
  directly above them in the same test.

## Drive fix-forward r48 child fix lane — set fix12b48-id-sync-1 (PR #37201)

Verify-1 run 53281972408 (tag r48sync1v1): all 6 stems `TEST_RC=101`,
personally read in `joblogs-h/165008559043.log`; `CLIPPY_RC_id-sync=101`
stopped in dependency `id-grants` (lib) on the pre-existing
`clippy::redundant_feature_names` baseline (`test-support`) before clippy
reached any own test file, so own-path clippy was audited by hand and the
sibling `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic,
missing_docs)]` header normalized on all six files. Test-side fixes only;
no production code, no API change, no assertion weakened, no local cargo
run (CI-first; compile/runtime/clippy proof is the parent's verify).

- **audit_063049_admission_proptest** (compile, E0425 at test :69):
  `id_core::id_shape::IdError` does not exist. `PayloadId::of` returns
  `Result<Self, IdShapeError>`
  (`pkgs/id/crates/id-core/src/signed_envelope.rs:79`), and `IdShapeError`
  is declared at `pkgs/id/crates/id-core/src/id_shape.rs:306`. The helper
  signature now names `IdShapeError`; the `?` propagation and every oracle
  are unchanged. Oracles re-checked against production: carrier domain /
  payload refusal is `decode_carrier`
  (`pkgs/id/crates/id-sync/src/admission.rs:388`), revoked-author policy
  refusal is `check_carrier_revocations` (admission.rs:409), and the exact
  topic whitelist `["ws", "http/pull", "http/log"]` is admission.rs:546
  with `allows_topic` at admission.rs:571.
- **audit_073110_world_facts_pkarr_proptest** (runtime, 3/6 failed):
  (a) `make_announcement` hardcoded the endpoint node seed `[8; 32]`, so
  generated `world_seed = 8` made the world key equal the endpoint key,
  which `Publisher::prepare` refuses ("one pkarr packet per key",
  `pkgs/id/crates/id-sync/src/announcement_pkarr.rs:623-640`, check at
  :635). Node seed is now 251, outside every generated world (<=240),
  operator (<=250) and other (<=200) seed range. (b) The duplicate-record
  packet carried the announcement plus two full ~282-byte facts records,
  exceeding the 1000-byte DNS budget (`MAX_DNS_PACKET_BYTES`,
  announcement_pkarr.rs:27; enforced per record in `txt_packet_multi`,
  announcement_pkarr.rs:198), so packet construction refused before the
  resolver ran. `resolve_facts` refuses duplicates by count before
  decoding any body (`records.len() <= 1`,
  `pkgs/id/crates/id-sync/src/world_facts_pkarr.rs:57-65`), so the second
  `_idf` record is now one byte; the count==2 and "facts records" refusal
  oracles are identical.
- **audit_20270102_0721_b29_receipt_contradiction_proptest** (compile,
  invalid format string at test :265): `prop_assert!` stringifies its
  condition into a format string, so the struct-pattern braces in
  `matches!(…, Err(CommitmentError::StatementTooLarge { .. }))` do not
  compile. Bound to `oversized_refused` first, then asserted — identical
  oracle. Production premise: `finding_statement` returns
  `StatementTooLarge` exactly when the rendered statement exceeds
  `MAX_STATEMENT_BYTES`
  (`pkgs/id/crates/id-sync/src/federation/slices/b29_receipt_contradiction.rs:805-821`).
- **audit_20270102_0721_discovery_join_proptest** (compile, E0382 moved
  `route` at test :54/:73): `prop_assert_eq!(route, JoinRoute::…)` moved
  the non-`Copy` route before `opens_direct()`/`disclosure()` borrowed it.
  The borrow assertions now run before the equality assertion; no clone,
  same oracles. Production premise: `route_for` returns `RelayOnly` only
  with a relay in relay-required mode and `DirectAllowed` otherwise
  (`pkgs/id/crates/id-sync/src/discovery_join.rs:206-220`);
  `opens_direct`/`disclosure` are discovery_join.rs:68-81.
- **xmod_082533_meta_client_proptest** (compile, invalid format string at
  test :51/:71/:135): same `prop_assert!` brace-stringification failure on
  three struct-variant `matches!` patterns (`MetaResponse::Get { … }`,
  `Whoami { … }`, `Put { … }`). Each bound to `preserved` first, then
  asserted — identical oracles. Also `format!("{}", …)` on the capped
  error became `.to_string()` (clippy audit). Production premise:
  `expect_ok` passes every non-`Error` response through verbatim and
  turns `Error { message }` into that message
  (`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`);
  `capped_response_error(TooLong)` names `MAX_RESPONSE_BYTES`
  (meta_client.rs:58-65).
- **xmod_212058_b03_replay_guard_proptest** (compile, invalid format
  string at test :201; plus one latent oracle fix): the struct-literal
  `PresentedEvent { … }` inside `prop_assert!(g2.admit(…).is_ok())` hit
  the same brace-stringification failure; bound to `age_ok_admitted`
  first. Latent: the random-trace test asserted an event ID is admitted
  at most once ever, but `admit` prunes ledger entries once they can no
  longer be presented fresh (`self.prune(now)`,
  `pkgs/id/crates/id-sync/src/federation/slices/b03_replay_guard.rs:339`,
  `prune` at :390), so a pruned ID re-presented with a fresh binding is
  legitimately re-admitted. The trace now records each admission's
  `fresh_until` and asserts re-admission only after the prior entry's
  `fresh_until` — the at-most-once-while-live oracle production actually
  guarantees (check order: malformed, clock, prune, freshness,
  replay/binding, capacity, b03_replay_guard.rs:317-376).

Residual risk: five suites have never executed (compile-blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; oracles were audited line-by-line against production
above, but compile/runtime/clippy proof is the parent's verify dispatch.

## Drive fix-forward child fix lane — set fix12b47-id-store-1 (PR #37059)

Verify-1 run 53260231702 (tag r47store1v1): both stems `TEST_RC=101`
compile-fail; `CLIPPY_RC_id-store=101` stopped in the id-grants baseline
(#35382, `clippy::redundant_feature_names` on `test-support`) before clippy
reached any own test file, so own-path clippy cleanliness is by audit
(sibling `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic,
missing_docs)]` normalized on both files). Test-side fixes only; no
production code, no API change, no assertion weakened.

- **prop_assert! format-string braces (4 sites, 2 files):** `prop_assert!`
  stringifies its condition into a format string, so struct-pattern braces
  (`ReplayError::Fork { segment_seq: 1, .. }` in
  audit_053119_session_replay_proptest.rs; the `HostFrame::Terminated { .. }`
  revoke pattern in audit_graph_live_feed_20270102_045532_proptest.rs) and
  nested `format!("{}", …)` / `format!("{err}")` captures fail to compile.
  Fix everywhere: bind the exact condition/rendering first
  (`let fork_matched = matches!(…); prop_assert!(fork_matched)`,
  `let rendered = format!(…); prop_assert!(!rendered.is_empty())`) —
  identical assertions.
- **graph_live_feed watermark field:** `adapter.head(&vis_key)` returns
  `CausalWatermark` (`pkgs/id/crates/id-store/src/graph_live_feed.rs:188`),
  whose sequence field is `log_seq`, not `seq`
  (`pkgs/id/crates/id-core/src/graph/live_sub.rs:136-145`: `store_epoch`,
  `log_seq`, `prev_delta_digest`, `policy_epoch`). The 4 `.seq` reads now
  read `.log_seq` — same monotonicity/equality oracles.
- **graph_live_feed malformed-CBOR setup (verify-2 run 53261432639,
  session_replay green 3/3, graph_live_feed 5/6):**
  `on_index_commit_rejects_malformed_cbor_terms` committed to a fresh
  `GraphIndex::open` file, but a new file "has no tables until
  `GraphIndex::rebuild` or `GraphIndex::rebuild_all` runs, so it reports
  unavailable" (`pkgs/id/crates/id-store/src/graph_index/mod.rs:472-476`;
  `commit_batch` then fails `Unavailable("meta")`, mod.rs:655). Every
  sibling test in the file seeds via `rebuild([seed])` first; this one now
  does the same (seed record 0, disjoint from the malformed triple's
  `rec in 1..=200`) — the malformed-commit → `InvalidTermEncoding` oracle
  is unchanged.

## Drive divergent union — set fix12b47-divergent-id-sync-1 (r47)

Evidence: `divergent-r47-under80.json` (round 47-divergent-under80, compared
against origin/main 6cb801e; this branch built off origin/main 3394db6).
All 7 merge-candidates are same-file divergences: main already carries a
different generation of each test file, so plain `git am` + merge-up would
conflict. Manual union instead: main's file retained verbatim (insertions
only, 1936 lines across 7 files), patch-only tests appended from each
patch post-image in `dl/<slug>`. Test-side only; no production code, no
public API widened, no assertion weakened.

- **announcement_relay** (`...-151511-announcement-relay-proptest-v1`, sim
  0.166): scripted-`BridgeHttp` publish/fetch tests added — HTTP status
  classification, PUT URL construction, highest-seq selection across
  mixed/failing relays, empty-sink behavior. Production:
  `RelaySinks::publish` announcement_relay.rs:153, `fetch_payloads` :191,
  `fetch` :222. Helper `arb_outcome` collided with main's, renamed
  `div_arb_outcome` (also `div_block_on`, `div_make_fields`).
- **federation_b09_anti_entropy** (`...-022853-b09-anti-entropy-proptest-v1`,
  sim 0.171): `Replica` reconcile convergence/idempotence with B08 scope
  withholding added. Production: `Replica` b09_anti_entropy.rs:229,
  `produce` :300, `reconcile` :517; slice is public
  (federation/slices/mod.rs:22). Main uses `#[path]` includes while the
  patch used the public `id_sync` API, so patch imports are aliased
  `Div*`/`div_*` to keep the two type universes apart; inner
  `allow(unwrap_used, expect_used, panic)` added for patch `unwrap()`s;
  `i as u8` casts replaced with `u8::try_from(i).unwrap()`.
- **federation_b07_conflict_report**
  (`...-120445-b07-conflict-report-proptest-v2`, sim 0.184): VersionHeader
  decode rejection (unknown resolves-tag, duplicate/descending parents),
  parent canonicalization, `ConflictReport::canonical_bytes`/`report_id`
  determinism+sensitivity added. Production: `VersionRef`
  b07_conflict_report.rs:211, `ConflictReport` :257, `canonical_bytes`
  :279, `report_id` :299. Patch used `#[path]` includes; adapted to the
  public API main already uses (all needed types are `pub`); helpers
  renamed `div_*`.
- **federation_b02_key_revocation**
  (`...-140817-fed-b02-key-revocation-proptest-v1`, sim 0.194): inverted-
  interval/duplicate-id rejection, admission/relay parity with
  key-before-peer precedence, sweep flag/quarantine/escalation,
  witness/re-attestation boundaries, display non-empty added. Production:
  `is_peer_blocked_at` b02_key_revocation.rs:415, `admission_decision`
  :426, `relay_decision` :440, `apply_revocation` :490, `revalidate`
  :549; slice public (slices/mod.rs:15). Main `#[path]` vs patch public
  API: patch types aliased `Div*`, helpers `div_*` (`arb_reason` collided).
- **federation_b28_takeover_response**
  (`...-061816-federation-b28-takeover-response-proptest-v1`, sim 0.244):
  BlastRadius Prior/Suspect partitioning by `admitted_at` ignoring
  `issuer_claimed_at`, `historical_validity`, honest-rotation
  re-attestation, error-path state preservation added. Production:
  `BlastRadius` b28_takeover_response.rs:181, `in_window` :194,
  `historical_validity` :543. Same `#[path]` universe as main; only
  missing imports added, helpers renamed `div_*`, inner allow added.
- **negative_cache** (`...-042034-negative-cache-proptest-v1`, sim 0.305):
  differential operation-sequence equivalence against a reference map,
  constants/empty-cache, strict TTL/saturating-expiry boundaries added.
  Production: `MAX_NEGATIVE_CACHE_BYTES` negative_cache.rs:10 (= 16 MiB,
  as asserted), `insert` :58, `contains` :80, `payload_bytes` :105.
  Helper renamed `div_digest_for_id`.
- **serving_limits** (`id-sync-audit-serving-limits-proptests-20261222-190429-v1`,
  sim 0.305): `ServingGate::serve_fetch` aggregate-refusal-does-not-burn-
  reader-rate-slot added (plus patch effective/plan_fetch/rate/owner
  variants). Production: `ServingGate` serving_limits.rs:714,
  `serve_fetch` :739. Helper renamed `div_arb_valid_share_limits`;
  `sizes.len() as u64` replaced with `u64::try_from(..).unwrap()`.

Verification: org-run dispatch tag `r47divsyncv1`, run 53260053220:
all 7 stems `TEST_RC=101` compile-fail, `CLIPPY_RC_id-sync=101` in the
id-grants baseline (`test-support` redundant-suffix, pre-existing).
Test-side fixes (assertions unchanged except negative_cache oracle
correction below): `prop_assert!` format-brace sites bound to a bool /
precomputed string first (announcement_relay format captures + `matches!
{ .. }`, b02 struct-literal `apply_revocation` conditions and
`format!("{reason}")`/`format!("{err}")`, b28 `matches! { .. }`,
serving_limits `matches! { .. }`); moved-value borrows (b02 `&r.status`,
b07 `&decoded.parents`/`&decoded.body`, b09 bind `inventory()` before
`versions()`); rename bug `rt.div_block_on` -> `rt.block_on`.
negative_cache runtime red: `saturating_expiry_near_u64_max_never_wraps`
asserted `contains(MAX-1)` whenever `now < MAX`, but production expiry is
`now.saturating_add(ttl)` (negative_cache.rs:58-80, live iff
`now < expires_at`), so with gap > ttl the entry is already expired at
MAX-1; oracle corrected to `contains(MAX-1) == (MAX-1 < expires_at)`.
Re-dispatch tag `r47divsyncv2`, run 53261039399: 6/7 stems
`TEST_RC=0` (b02 10 passed, b07 8, b09 19, b28 11, negative_cache 10,
serving_limits 10); announcement_relay `TEST_RC=101` compile-fail
(moved `SinkOutcome` out of `report.outcomes[i].1` — not `Copy`; borrow
both sides of the three `prop_assert_eq!`s); `CLIPPY_RC_id-sync=101`
id-grants baseline only. Re-dispatch tag `r47divsyncv3`, run
53262458229: all 7 stems `TEST_RC=0` (announcement_relay 12 passed,
b02 10, b07 8, b09 19, b28 11, negative_cache 10, serving_limits 10);
`CLIPPY_RC_id-sync=101` stopped in the id-grants baseline
(`clippy::redundant_feature_names` on `test-support`) before clippy
reached any own test file — baseline only, no own-path clippy errors in
the log. Carved: none. PR #37055, not merged by this lane.

## Drive fix-forward child fix lane — set fix12b44-id-store-1 (PR #36829)

Verify-1 run 53216075663: all 42 stems `TEST_RC=101` (40 compile-fail,
identity + vfs_turso runtime-fail); `CLIPPY_RC_id-store=101` stopped in the
id-grants baseline (#35382) before clippy reached any own test file, so
own-path clippy cleanliness is by audit (sibling
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic,
missing_docs)]` normalized on all 42 files; `as` casts replaced with
`try_from`/`cast_unsigned`). Test-side fixes only; no production code, no
API change, no assertion weakened.

- **prop_assert! format-string braces (48 sites, 19 files):** `prop_assert!`
  stringifies its condition into a format string, so struct-pattern /
  struct-literal braces, `\u{0301}` escapes, and nested `format!("{x}")`
  captures fail to compile. Fix everywhere: bind the exact condition to
  `let matched = …;` then `prop_assert!(matched)` — identical assertions.
  Files: location_policy, app_graph_sync_pass4, namespace_snapshot,
  port_adapter, setup_custody (`format!("holds {len} bytes")`),
  session_replay, sidecar_migration, tag_claims, documents, vfs_manifest
  (incl. `format!("/{epoch_text}/…")`), note_checkpoints, talk_page
  (incl. `PostDraft { … }` literal), vfs_reconciler, grant_store,
  vector_job, issuer_rotation, media, stream_subscribe_pass5,
  related_links (the `InvalidPathRef { .. }` patterns below).
- **Moved-value / temporary borrows (clone or bind first, assertions
  unchanged):** numeric_registry (`err.clone()` before `err.code()`;
  bind `admit(..).unwrap()` before `.value()`), namespace_snapshot (bind
  `snapshot_digest(..)`), collab_graph (`&snap2.parents`), grant_authority
  (bind `hex::decode(..)`), dedup_scope x2 (error `.clone()` before
  `.class()`), name_candidates (`parts.clone()`), documents (bind
  `blob_hash()`), bucket_broker (`p1/p2.clone()` before `.len()`),
  removal_visibility (`rec.clone()` before `rec.hide`), oidc_http
  (`&provider.endpoints().issuer`), recommendation_object
  (`snap_a.spec.clone()`, `page.content.clone()`), thread_resolution
  (`&r1.base` / `&r1_stale.base` — `review()` returns references).
- **location_policy:** `TypedLocator::parse("file://…")` does not exist;
  production is `parse_tagged` over `r2/…` / `laptop/<host>/<abs path>` /
  `drive/…` (`pkgs/id/crates/id-core/src/location_ref.rs:355-362,423-468`).
  Sample/absent locators now `parse_tagged("laptop/host/tmp/….bin")`.
- **sidecar_migration:** field is `parent_snapshot_id`, not
  `previous_snapshot_id` (`sidecar_snapshot.rs:433-434`).
- **note_navigation_pass5:** `Step { edge, node }` has no `created_at`
  (`pkgs/id/crates/id-core/src/graph/navigation.rs:838-843`); the deduped
  backlink receipt time is the edge's (`Edge::created_at`,
  navigation.rs:258-266), now asserted via `items[0].edge.created_at`.
- **vector_envelope:** `IndexOutcome::Indexed(VectorRecord)` is a tuple
  variant (`vector_job.rs:173-179`); assert `matches!(outcome,
IndexOutcome::Indexed(_))` via a bound bool.
- **tiered_blobs_pass6:** `TieredBlobs { local, remote, … }` fields are
  private (`tiered_blobs.rs:73-82`, constructor :90). Test doubles now
  share state through `Arc` (`MemLocal`/`MemRemote: Clone`) and the test
  keeps clones outside `TieredBlobs` to seed/inspect tiers — same oracles.
- **replay_graph:** the hand-written JSON in `format!(r#"{"schema":…}"#)`
  needed its literal braces escaped (`{{`/`}}`), keeping the single `{}`
  payload placeholder.
- **recommendation_turso_store:** `pages_prefix` is `pub(crate)`
  (`recommendation_store.rs:631-633`, over `tenant_space` :623-625 and
  `SNAPSHOT_SPACE = "rec/v1/"` :93); the test now carries a local replica
  of that exact key format instead of importing it.
- **event_rows_pass5:** `with_write_transaction` requires
  `&mut Tx: RowWrite` and returns `Result<(T, bool), StoreError>`
  (`event_rows.rs:56-76,93-99`). `StubTx` now implements `RowWrite`
  (kv put/remove; multimap no-ops, unused by this dispatch test) and the
  result assertions check the exact `(payload, changed)` pair.
- **notes_pass5:** `mint_policy_event_id(note: Hash, author: AuthorKey, …)`
  takes both by value (`notes.rs:170-175`); dropped the borrows.
- **vfs_rebuild_pass5:** `BucketObjects::get` vs `BTreeMap::get`
  disambiguated (`vfs_rebuild.rs:54-60`); `Rebuilt` has no `PartialEq`
  (:77-83) so `NoManifest` is asserted via `unwrap_err()` equality against
  `RebuildError` (PartialEq, :105-106); the manifest-error match now
  borrows `&res` instead of partially moving it.
- **identity (runtime):** non-identity filler events used kind
  `chat.message.v1` with `chat: None`, which `sign` rejects
  (`chain.rs:501-517`); filler kind is now `"message"`, as in production's
  own identity tests (`identity.rs:198-212`). Order-invariance oracle
  unchanged.
- **graph_live_feed 213056:** `GraphIndex::open(path)` takes no durability
  argument (`graph_index/mod.rs:476`); `HostConfig` has no `Default` —
  fields are `store_epoch/retention/ring_cap`
  (`pkgs/id/crates/id-core/src/graph/live_sub.rs:290-297`), constructed
  explicitly (1/16/8, the production test values); `SubRegister::
initial_credits` is `u64` (`live_sub_wire.rs:60`), widened with
  `u64::from`.
- **graph_live_feed_pass5 204344:** `Query` is a struct literal
  `{ patterns, projection, limit, cursor }`, `TriplePattern` positions are
  `Option<TermPattern>` plus `graph`, and the exact-term variant is
  `TermPattern::Exact` (`pkgs/id/crates/id-core/src/graph/query.rs:
168-199`); `SubQuerySpec::new(query)` takes one argument
  (`live_query.rs:250`); `VisibilityScope::new(graphs)`
  (`accelerator.rs:48-55`).
- **related_links:** `HashProfile::RawBlake3_256`, not `Blake3V1`
  (`pkgs/id/crates/id-core/src/id_shape.rs:169-172`); `SnapshotId` is an
  `EnvelopeId` alias built via `EnvelopeId::from_content_id(ContentId)`
  (`signed_envelope.rs:113-120`, `sidecar_snapshot.rs:65-66`);
  `PathRef::new(&str)` (`related_links.rs:337`); `LinkError::
InvalidPathRef { problem }` / `ResourceLimit { limit, actual }` are
  struct variants (:112-123); `canonical_links` / `set_view_links` /
  `LinkTarget::canonical_bytes` return `Result` (:480-482,601,641-645)
  and are now unwrapped in the oracles.
- **vfs_turso_store (runtime):** `arb_cursor` generated
  `last_tombstone_basis` / `last_tombstone_sequence` independently, but
  production requires the sequence present exactly when a basis is
  (`location_index.rs:1205-1213`); the strategy now derives the sequence's
  presence from the basis, keeping both values arbitrary.

Verify-2 run 53218126431: 37/42 green. Remaining five, fixed test-side:
app_graph_sync_pass4 temporary `val.to_string()` bound first;
sidecar_migration `head0.clone()` before `head0.snapshot_id`;
issuer_rotation `&resolved_a.status` (partial-move borrow);
related_links resolver closure returns `bool` (`resolve_link` /
`resolve_links` take `impl Fn(&LinkTarget) -> bool`,
`related_links.rs:709-725`), not `Option<usize>`;
vfs_turso_store cursor strategy also pairs `head_snapshot_id` presence
with `head_generation` (`location_index.rs:1199-1204`), generating an
arbitrary snapshot id when a generation is present (and keeping the CAS
stale-cursor mutation paired the same way).

## Drive fix-forward lane B round 44 — set fix12b44-id-sync-3 (PR #36828)

Verify-1 run 53216019651 POISON: stripped-escape gate (#31894) failed on
`xmod_132856_envelope_proptest.rs:249`, zero markers. Series
`id-sync-xmod-132856-envelope-proptest-v2` carved (marked carved/blocked in
set-results.json, test file removed from branch, returns to pool); 8 series
remain. Verify1b-r44sync3 run 53217470824: all 8 stems `TEST_RC=101`
(compile errors); `CLIPPY_RC_id-sync=101` on id-grants baseline (#35382).
Test-side fixes only; no production code, no API widened.

- **FMTSTR (registry_query, b02_key_revocation, admission, meta_client):**
  `prop_assert!` stringifies its condition into a format string, so struct
  patterns / struct literals with `{ .. }` / `{ field: .. }` fail with
  "invalid format string: expected `}`". Fix: explicit `"assertion failed"`
  message argument on each such `prop_assert!` — assertions unchanged.
- **b24_topology_probe:** `LinkStatus::Up/Down` do not exist; production
  declares `Reachable`/`Unreachable`
  (`pkgs/id/crates/id-sync/src/federation/slices/b23_routing_state.rs:74-79`).
  Strategy now generates those variants.
- **registry_query / b02_key_revocation / listing / namespace_front:**
  `prop_assert_eq!` moved non-`Copy` values later reused
  (`attribution[1]`, `rec.status` — `RecordStatus` field at
  `b02_key_revocation.rs:367`; `listing.facts`/`listing.subject` —
  `listing.rs:84-86`, and `Result<Listing, ListingRefusal>` values;
  `comp.answer` — `namespace_front.rs:109`). Fix: compare by reference
  (`&value, &expected`); same equality oracle.
- **admission:** 4 bridge admit/replay tests forged a
  `VerifiedBridgeBatchReceipt` via `after_authenticated_transport`, which is
  `pub(crate)` by design — "Unforgeable (outside this crate)"
  (`pkgs/id/crates/id-sync/src/bridge.rs:265-277`). External tests cannot
  construct one and production visibility is not widened; those 4 tests and
  their now-unused helpers/imports were dropped. Allowlist and sync
  carrier-gate tests remain.
- **meta_client:** `Vec<FindMatch>` has no `PartialEq` (`FindMatch` derives
  only `Debug, Clone, Serialize, Deserialize`,
  `pkgs/id/crates/id-sync/src/protocol.rs:642-643`). Fix: field-wise
  comparison (`hash`, `name`, `kind`, `is_hash_match`) — same oracle.
- **protocol_ranked:** temporary `project_rows(&rows)` borrowed via
  `.as_slice()` in `prop_assert_eq!` (E0716). Fix: bind to `let projected`
  first.

## Drive fix-forward child fix lane — set fix12b43-id-sync-2 (PR #36793)

Verify-1 run 53207606728: both stems `TEST_RC=101` (compile errors, tests never
ran); `CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors in
`crates/id-grants/src/{lib,persist}.rs`) — clippy died there and never reached
either own test file, so own-path clippy cleanliness is by audit against the
crate lint set (pedantic/nursery warn, `-D warnings`), not a green clippy run.
Test-side fixes only; no production code, no API change, no assertion weakened.

- **exchange_net** (`audit_20270101_2034_exchange_net_proptest.rs`): 2x E0308
  at the `WireOutcome::Conflict(id)` / `Resolved(id)` constructions — the test
  generated `id: u64`, but production declares `Conflict(ReportId)` /
  `Resolved(ReportId)` (`pkgs/id/crates/id-sync/src/federation/exchange_net.rs:152-160`)
  and `ReportId = [u8; 32]`
  (`pkgs/id/crates/id-sync/src/federation/slices/b07_conflict_report.rs:82`).
  Fix: generate `id in any::<[u8; 32]>()`. Oracles re-checked against
  production and unchanged: `EXCHANGE_ALPN = b"/id-fed-exchange/1"`
  (exchange_net.rs:64); `WireEnvelope` is `deny_unknown_fields` with the eight
  fields the strategy/filter enumerate (exchange_net.rs:70-90); `signature:
Option<[u8; 64]>` crosses as a byte list and `de_signature` rejects any
  length but 64 (exchange_net.rs:78-79,105-118), matching the bad-length
  rejection property. Clippy hardening: added the sibling audit-proptest
  crate-level `#![allow(clippy::unwrap_used, clippy::expect_used,
clippy::panic)]`, replaced the `(0..bad_len).map(..).collect()` repeat with
  `vec![Value::from(1_u64); bad_len]`, and wrapped >100-col lines.
- **b02_key_revocation** (`audit_213108_b02_key_revocation_proptest.rs`): 3x
  "invalid format string: expected `}`, found `.`" — `prop_assert!` stringifies
  its condition into a format string, so the struct-pattern braces in
  `prop_assert!(matches!(rec.status, RecordStatus::Quarantined { .. }))` (and
  the `Flagged` / negated `Revalidated` twins) do not compile. Fix: bind each
  `matches!` to a named bool first, then `prop_assert!(bool)` — same exact
  variant assertions. Oracles re-checked against
  `pkgs/id/crates/id-sync/src/federation/slices/b02_key_revocation.rs` and
  unchanged: half-open coverage and interval validity (`covers` :107-116,
  `interval_valid` :120-125); key-over-peer decision precedence with relay
  delegating to admission (:406-442); inverted-interval and duplicate-id
  rejection before any mutation (:494-507); sweep leaves records admitted at
  or after the exclusive bounded `until` alone, escalates `Flagged` records
  admitted at or after `from`, and quarantines/flags by `admitted_at >= from`
  (:518-542) — the second-sweep oracle is exact for the generated ranges
  (`rev2_from < 150 <= rev1_from`, so no already-quarantined record can fall
  below `rev2_from`); status releasability/historical validity (:207-223);
  revalidation unknown-record, eligibility, and `through < admitted_at`
  witness boundary (:556-584, status set :600-607); summary partition
  (:610-652). Also wrapped >100-col lines; no other changes.

## Drive fix-forward child fix lane — set fix12b43-id-sync-3 (PR #36794)

Verify-1 run 53207655461: all three stems `TEST_RC=101`;
`CLIPPY_RC_id-sync=101` stopped in the id-grants baseline (#35382, 6 errors,
ignored per lane brief) before clippy reached the id-sync test targets, so
own-path clippy cleanliness is by audit plus the sibling-suite
`missing_docs` allow added to each file. Test-side fixes only; no production
code, no API change, no assertion weakened. No local cargo run (CI-first);
rustfmt `--check` (edition 2024) on the three files: clean.

- **gemini_r242_meta_client_invariants_proptest** (4 compile errors):
  `prop_assert!` stringifies its condition into a format string, so the
  struct-pattern braces in `matches!(decoded, MetaResponse::Get { hash: out }
..)` (:36) and the `MigrateTags { migrated: m }` twin (:76) fail with
  "invalid format string"; bound each `matches!` to a named `matched` bool
  first, then `prop_assert!(matched)` — same exact variant/value assertions.
  `decode_meta_exact(&[])` (:20) and the trailing-byte
  `decode_meta_exact(&encoded)` (:63) left the generic `T` uninferred
  (E0283); spelled `decode_meta_exact::<MetaResponse>(..)` and annotated the
  three successful decodes `let decoded: MetaResponse`. Production citations:
  `decode_meta_exact<T: DeserializeOwned>` at
  `pkgs/id/crates/id-sync/src/protocol.rs:519-527` (postcard
  `take_from_bytes` + trailing-bytes refusal, so empty and padded buffers are
  `Err`); variant shapes `MetaResponse::Get { hash: Option<Hash> }` at
  `protocol.rs:1138-1141` and `MigrateTags { migrated: usize }` at
  `protocol.rs:1190-1193`; `expect_ok` passes non-`Error` responses through
  at `pkgs/id/crates/id-sync/src/meta_client.rs:46-51`, cap/timeout constants
  at `meta_client.rs:31` / `:34`, capped-error limit naming at
  `meta_client.rs:58-65`.
- **gemini_r243_checked_json_edges_proptest** (3 compile errors, E0308):
  the test passed byte strings/`as_bytes()` to
  `parse_json_without_duplicate_keys`, whose production signature takes
  `text: &str` (`pkgs/id/crates/id-core/src/json_unique.rs:62-64`). Changed
  the raw literal `br#".."#` to `r#".."#` and the two `valid`/`invalid`
  calls to pass `&valid` / `&invalid`; the byte-slice entry point
  `from_slice_without_duplicate_keys` (`json_unique.rs:197-205`, which
  UTF-8-decodes then delegates to the `&str` parser) keeps its byte
  arguments unchanged. Duplicate-key errors name the repeated key
  (`json_unique.rs:163-166`, `duplicate JSON object key {key:?}`), matching
  the `contains('a')` / `contains('v')` oracles.
- **gemini_r243_discovery_client_invariants_proptest** (1 runtime failure,
  `subscription_insertion_order_independent`, minimal keys `[0;32]` /
  `[0..0,1]`): oracle error, not production. `ClientDiscoveryConfig` derives
  `PartialEq` (`pkgs/id/crates/id-sync/src/discovery_client.rs:36`) over
  `subscribed_registries: Vec<[u8; 32]>`, documented as "in the order the
  operator added them" (`discovery_client.rs:38-40`), and `subscribe` pushes
  unseen keys (`discovery_client.rs:70-74`) — so reversed insertion yields a
  reversed list and the configs are correctly unequal. Renamed the test to
  `subscription_membership_order_independent` and now compares the sorted
  subscribed-key lists for exact set equality, plus `relay_required` /
  `facts_required` equality, retaining the count
  (`discovery_client.rs:97-99`), invite-only (`:91-93`), and per-key
  membership (`:83-87`) assertions. The other three tests in the stem passed
  in verify-1 and are unchanged.

## Round 31 fix round 2 — set fix12b31-id-sync-2 (PR #35968)

Verify-2 run 53003995728: b19 green; b21 `result_set_deduplicates_merges_provenance_and_rejects_body_conflicts` red at line 44, left `New` right `Merged` (minimal r1 all-zero prefix).

Root cause: test oracle error, not production. `ResultSet::register` in `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs:177-206` keys solely on `result_id`: unseen ID → `Registration::New` (None arm, :194-205); seen ID + same body digest → `Merged`, adding responder provenance via `or_insert` (:190); seen ID + different body → `ConflictingBody`, no mutation (:186-188). No all-zero-ID or responder-identity special case; `Registration` docs at :65-78 state the same verdict order.

In the reverse-order set (`set_b`), only `r2` had been registered when `r1` was first offered, so `New` is the production truth; the following `r1`/`p1` offer is the actual merge. Fixed line 44 oracle `Merged` → `New` with an explanatory comment in `pkgs/id/crates/id-sync/tests/audit_20261231_1417_b21_result_dedup_proptest.rs`. No assertions weakened: exact verdicts for all six registrations, len/provenance counts, cross-order digest equality, and conflicting-body no-mutation checks all retained.

## Round 33 fix-forward lane B — set fix12b33-id-store-2 (PR #35992)

Verify-1 run 53022743984: `TEST_RC_id-store_audit_graph_index_20261231_165109_proptest=101`,
`CLIPPY_RC_id-store=101` (clippy errors only on baseline `id-core/*` / `id-grants/*`
paths; no own test path reached).

Root cause (3 compile errors, all in
`pkgs/id/crates/id-store/tests/audit_graph_index_20261231_165109_proptest.rs`):
`prop_assert!` stringifies its condition into a format string, so the struct-pattern
braces in `prop_assert!(matches!(res, Err(IndexError::Corrupt { table: "willow_3d", .. })))`
fail with "invalid format string: expected `}`, found `t`/`f`" (lines 133, 427, 505).
Fix is test-side only: bind each `matches!` result to a named bool first, then
`prop_assert!(bool)`. Assertions unchanged in strength.

Oracle alignment (production citations):

- Short willow value → `Corrupt { table: "willow_3d", .. }`:
  `pkgs/id/crates/id-store/src/graph_index/codec.rs:320-324` (`decode_willow_3d`
  rejects non-72-byte values via `corrupt("willow_3d", ...)`); variant shape at
  `pkgs/id/crates/id-store/src/graph_index/types.rs:469-474`.
- Oversized `type_tag` → `ValueTooLarge { field: "type_tag", .. }`:
  `types.rs:565-572` (`validate_type_time`), invoked by `append_type_time` at
  `pkgs/id/crates/id-store/src/graph_index/secondary.rs:124-130`.
- Oversized willow path → `ValueTooLarge { field: "willow_path", .. }`:
  `types.rs:590-597` (`validate_willow`), invoked by `append_willow_3d` at
  `secondary.rs:158-164`.
- Author-seq window is `[lo, hi)`: `secondary.rs:1080-1096` (Included lower /
  Excluded upper bound), matching the test's `t >= lo && t < hi` oracle.

Clippy hardening (own path, since clippy never reached the test target):
added the sibling audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
(cf. `tests/audit_004808_chain_proptest.rs:5`) and made `id_from` a `const fn`
(pedantic `missing_const_for_fn`). No production changes, no API widening.
No local cargo run per lane rules; re-verify via dispatch.

## Round 33 fix-forward lane B — set fix12b33-id-sync-3 (PR #35994)

Verify-1 run 53022750522: all three applied suites red (`TEST_RC=101` each), `CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors) before clippy reached id-sync test targets. Test-side fixes only; no production code, no public API change, no local cargo (rustfmt `--check` on the three files: clean).

- **b19** (`gemini_r216_b19_signed_receipt_proptest.rs`): the test ran and failed at line 152, `ledger.record(ret_verified).is_err()`. Oracle error, not a production bug: `ReceiptLedger::record` in `pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs:618-624` documents and implements identical re-record as an idempotent no-op (`Some(held) if held.receipt == receipt.receipt => Ok(())`, :623); only a _different_ receipt under a held id is `Err(DuplicateId(id))` (:624). Aligned and strengthened: identical re-record asserts `Ok(())` with len still 1; a conflicting receipt (flipped payload digest, different scope, same `receipt_id_1`, properly signed and verified) asserts exact `Err(ReceiptError::DuplicateId(receipt_id_1))` with len still 1; a distinct `receipt_id_2` receipt then records alongside (len/count 2), exercising the previously only-assumed-distinct second id. Extracted a `verified_retained` helper for the three issue+verify sites. Also dropped `ctx1.clone()` ×2 (`ReceiptContext` is `Copy`, b19_signed_receipt.rs:377 — clippy `clone_on_copy`).
- **b21** (`gemini_r216_b21_result_dedup_proptest.rs`): 3× E0382 borrow-of-moved (`first`, `dup`, `after_evict`) — `prop_assert_eq!` moved each `ShortCircuit` before the predicate assertions. Reordered predicate assertions before the equality assertion in all three cases; no clones added, no assertion weakened. Clippy own-path audit: capacity loop `i as u8` (cast-truncation) replaced with `(0u8..).take(cap)`; two previously unasserted `ResultSet::register` verdicts now assert `Registration::New`; one >100-col line rewrapped.
- **xmod** (`xmod_171726_discovery_client_proptest.rs`): 1× E0382 borrow-of-moved `cfg` — `prop_assert_eq!(cfg.clone(), cfg)` moved `cfg` before the `Debug` format. Now binds `cloned = cfg.clone()` and asserts `&cloned == &cfg`, leaving `cfg` live for the Debug assertions. One >100-col line rewrapped.

Residual risk: clippy could not reach these files in verify-1 (id-grants baseline #35382 blocks the `id-sync --tests` clippy build), so own-path clippy cleanliness is by audit against the crate lint set (pedantic/nursery warn, `-D warnings`), not by a green clippy run; verify-2 test runs are the compile/pass evidence for the three suites.

## Round 33 fix — set fix12b33-id-sync-2 (PR #35995)

Verify-1 run 53022750669: both suites `TEST_RC=101` (compile), `CLIPPY_RC_id-sync=101` on baseline id-grants errors (#35382, untouched; clippy never reached the two new test files). Four E0382 borrow-of-moved-value errors, all test-side: b04 `err_wrong_key` (test :265), `err_len` (:290), `err_no_sig` (:312); b05 `err_sig` (:200).

Root cause: `prop_assert_eq!(err, …)` moves the error, and the following `label()` / `is_policy_rejection()` / `is_identity_failure()` assertions then borrowed it. Neither error type is `Copy`: `SuiteError` derives only `Debug, Clone, PartialEq, Eq` (`pkgs/id/crates/id-sync/src/federation/slices/b04_signature_suites.rs:239-240`), likewise `BindingError` (`pkgs/id/crates/id-sync/src/federation/slices/b05_signer_binding.rs:88-89`). The borrowing accessors are `SuiteError::label` (b04:266) / `is_policy_rejection` (b04:283-288 — only Unknown/Disallowed/Unimplemented are policy, so InvalidSignature and BadSignatureLength correctly assert `!is_policy_rejection()`), and `BindingError::label` (b05:116) / `is_identity_failure` (b05:127-129 — BadSignature is the sole non-identity failure).

Fix (test files only, no production/API change, no assertion weakened or dropped): reorder each affected assertion group so the borrowing checks run first and the moving `prop_assert_eq!` runs last — the same order the suites already use for the unknown/disallowed-suite (b04 test :218-221, :232-237) and unbound/mismatch (b05 test :143-151, :157-166) groups. This also fixes the latent third borrow in each of the `err_wrong_key` / `err_len` / `err_sig` groups (`label()` after the move), which rustc did not reach. Files: `pkgs/id/crates/id-sync/tests/audit_20261231_1713_b04_signature_suites_proptest.rs`, `pkgs/id/crates/id-sync/tests/audit_20261231_1713_b05_signer_binding_proptest.rs`. No local cargo run (remote verification only, per lane rules); clippy own-paths for these files were not reached in verify-1, so any own-path lint would surface in the parent's re-verification.

## Round 33 fix lane B — set fix12b33-id-worlds-1 (PR #35993)

Verify-1 run 53022750505: all three applied test targets failed to compile (`TEST_RC=101` each); clippy stopped in the id-grants baseline (#35382, untouched) before reaching these files, so own-paths clippy was audited by hand. `world-net-records-budget` was not in the set (git-am merge-up failed) and is untouched. Test-side fixes only; no production or API change, no assertion weakened.

### creator_index_audit_115123_proptest.rs (4 errors)

- `prop_assert!(matches!(res, Err(IndexError::WrongWorld { .. })))` (and the `UnsupportedJournalVersion` / `Malformed { line: 2, .. }` twins): proptest's `prop_assert!` stringifies its condition into a format string, so struct-pattern braces are a compile error ("invalid format string: expected `}`, found `.`"). Bound each `matches!` to a named bool first, then `prop_assert!(bool)` — same exact variant/line assertions. Oracle alignment: duplicate is refused before reading at `crates/id-worlds/src/creator_index.rs:219-221`, wrong-world at `:344-349`, unsupported version (outside `1..=MAX_JOURNAL_VERSION`) at `:350-355`, malformed line (1-based) at `:326-330`; builder-unchanged contract documented at `:206-210` and honoured by inserting only after a successful read at `:252-253`.
- `prop_assert_eq!(world.active_module, expected_active)` moved `Option<String>` out of a shared reference (E0507; `world()` returns `&WorldEntry`, `creator_index.rs:479-481`). Compare references instead: `prop_assert_eq!(&world.active_module, &expected_active)`. The journal oracle itself matches production: torn tail labelled and excluded from `journal_bytes` (`:311-318`), blank lines skipped without counting as entries (`:320-330`), activity is the max issued/revoked time and installs/active module track the last `ProgramInstalled` (`:358-375`); entry JSON shapes match `JournalEntry` (`world/journal.rs:216` Created, `:223` Issued, `:256` Revoked, `:451` Committed) and `WorldEventKind::ProgramInstalled` (`world/mod.rs:421-441`).
- Hardening while here: replaced three `assert_eq!("literal", "literal")` failure hacks in the boundary tests with `unreachable!(...)` (same fail-the-test semantics, no constant-assertion clippy risk), and made the `fresh_or_rebuild` rebuild closure `move` the index instead of cloning it (last use; avoids a redundant-clone warning). Search/order/by-world/from-json oracles re-checked against `creator_index.rs:438-558` (deny-unknown-fields at `:163`, schema-version gate at `:444-452`, name/world/recent-activity orderings at `:503-544`, empty worlds retained by `by_world` at `:546-558`) and `fresh_or_rebuild` at `:591-613` — all aligned, unchanged.

### multi_node_session_router_edge_proptest.rs (2 errors)

- `string_regex(...).unwrap_or_else(|_| Just(...).boxed())`: `string_regex` yields `RegexGeneratorStrategy<String>`, so the fallback `BoxedStrategy<String>` mismatched (E0308 at both strategy helpers). Added `.map(|s| s.boxed())` before `unwrap_or_else`, the same pattern as the landed `world_line_edge_proptest.rs:7-9`. Oracles re-checked against `multi_node_session/router.rs`: blank world id refused (`:187-191`), duplicate registration (`:196-198`), unminted cap → `InvalidJoinCapability` (`:282-286`), disconnect/resume touch only the named link (`:340-408`), cross-world resume token → `CrossWorldCapabilityReuse { presented_for, minted_for }` (`:373-380`), missing link → `LinkNotFound` and carrier update gated by `authorize_write` (`:315-338`; Https tier 2 → IrohQuic tier 3 is an upgrade, `multi_transport.rs:47-54,135-150`) — all aligned, unchanged.

### world_spill_gate_edge_proptest.rs (1 error)

- Same `string_regex`/`BoxedStrategy` mismatch (E0308) in `host_strategy`; same `.map(|s| s.boxed())` fix. Oracles re-checked against `world/spill_gate.rs`: `replay_lag` is the saturating difference and predicates are variant-exact (`:82-108`), unscoped + valid lease allows and `dispatch_spill` sends exactly once while a denial never sends (`:169-200,243-257`), and lease denial covers foreign holder / epoch mismatch / expiry via `WriteLease::check_writer` (`world/mod.rs:1182-1201`) with expiry at `now_ms >= expiry` (`world/mod.rs:1168-1170`) — all aligned, unchanged.

### Risks

- No local cargo run (per lane rules); compile/runtime/clippy proof is the parent's verify dispatch. Residual risk is a masked secondary error the first compile pass did not surface, or a pedantic/nursery clippy warning in these files that the id-grants baseline failure hid; the hand audit covered the known patterns (clones, constant assertions, format strings, wildcard prelude import as in sibling landed tests).

## Round 33 fix lane B — set fix12b33-id-worlds-2 (PR #35991)

Verify-1 org-run 53022613192: `TEST_RC_id-worlds_world_profile_audit_105238_proptest=101`,
`CLIPPY_RC_id-worlds=101`. Test compile failed with 3× "invalid format string:
expected `}`, found `.`" at `pkgs/id/crates/id-worlds/tests/world_profile_audit_105238_proptest.rs:202,223,243`.
Clippy never reached the id-worlds test target: it stopped in dependency `id-grants`
(lib) on the pre-existing baseline lints (#35382: `redundant_feature_names`,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) — not
fixed here per lane scope.

Root cause (test-side only): `prop_assert!(cond)` with no message stringifies
`cond` into the failure format string, so the struct-variant patterns
`WorldProfileError::RoomMismatch { .. }` / `EpochRegression { .. }` /
`EpochJump { .. }` inject a bare `{` into that format string. The variants are
struct variants in production (`pkgs/id/crates/id-worlds/src/world_profile.rs:29-53`),
and `apply_replica` returns them in the asserted order — room check first
(world_profile.rs:302-307), epoch regression before the snapshot branch
(:314-319), delta epoch jump after the no-snapshot check (:337-344) — so the
oracle was right and only the assertion form was broken. Fix follows the
sibling-test convention (e.g. attachment_dispatch_multi_transport_net_proptest.rs:149):
pass an explicit message, `prop_assert!(matches!(...), "expected RoomMismatch")`
(and EpochRegression / EpochJump likewise). No assertion weakened; the
`code()` / `is_sequence_or_epoch_error()` / `is_asset_cache_error()` checks
(world_profile.rs:71-106) are unchanged.

Pre-emptive own-path clippy hardening in the same file (pedantic+nursery warn,
`-D warnings`, crates/id-worlds/Cargo.toml:180-181; clippy had not reached this
target, so these are unverified-by-log): `default_cadence` → `const fn`
(`missing_const_for_fn`, the lint that fired in id-grants); the four
`assert_eq!("valid tracker", "failed")`-style constant assertions in the two
boundary tests replaced with bind-then-`assert!(res.is_ok(), ...)` +
let-else-return (avoids `assertions_on_constants` without `panic!`/`unwrap`,
both denied at Cargo.toml:183-185); manual max-update in the prefetch oracle
collapsed to `(*entry_max).max(priority)`. No production code changed, no
public API widened. Remaining risk: clippy own-paths for this file are still
unobserved until a verify run gets past the id-grants baseline; test oracles
were re-checked by reading production (apply_replica :300-377, register_asset
:413-445, should_interpolate_step :451-453) but not executed locally per lane rules.

## Round 34 fix-forward lane B — set fix12b34-id-store-2 (PR #36011)

Verify-1 run 53031155844: `TEST_RC_id-store_sidecar_migration_offline_replay_tests=101`
(compile, 4× E0609), `CLIPPY_RC_id-store=101` on the id-grants baseline
(#35382: `redundant_feature_names`, `missing_const_for_fn` persist.rs:57,63,
`nonminimal_bool` lib.rs:540,623) before clippy reached the id-store test
target — no own-path clippy diagnostic in the log; own path audited by hand.

Root cause (test-side only, in
`pkgs/id/crates/id-store/tests/sidecar_migration_offline_replay_tests.rs`):
the test used field names that do not exist in production.

- `previous_snapshot_id` (lines 256, 316, 325) → `parent_snapshot_id`:
  `SidecarBodyV1.parent_snapshot_id: Option<SnapshotId>` at
  `pkgs/id/crates/id-store/src/sidecar_snapshot.rs:434` ("absent at genesis",
  :433), set to `None` at genesis and `Some(head.snapshot_id)` on advance by
  `migrate` at `pkgs/id/crates/id-store/src/sidecar_migration.rs:519-531`
  (genesis, `None` at :524) and `:498-510` (successor, `Some(head.snapshot_id)` at :503) — exactly the asserted oracles.
- `bad_payload.payload` (line 402) → `bad_payload.raw_payload_bytes`:
  `SidecarEnvelopeV1` fields are `body` / `raw_payload_bytes` / `signature`
  at `sidecar_snapshot.rs:611-618`; `verify` checks the payload digest over
  `raw_payload_bytes` at `sidecar_snapshot.rs:741` and the signature at
  `:743-750`, and `migrate` verifies the current snapshot before any
  AlreadyMigrated/Advanced decision (`sidecar_migration.rs:478`), so both
  tamper cases must error. Also strengthened the payload tamper: the
  `if let Some(first)` silently no-opped on an empty payload; it now errors
  the test if the genesis payload is empty, so the tamper always happens.

No production changes, no assertion weakened. No local cargo run per lane
rules (CI-first); re-verify via dispatch. Residual risk: runtime oracles
were never exercised (compile failed first) and own-path clippy was not
reached in verify-1, so both are proven only by the next verify run.

## Round 34 fix-forward lane B — set fix12b34-id-sync-2 (PR #36010)

Verify-1 run 53031098316: both stems `TEST_RC=101` (compile errors, tests never
ran), `CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors:
`redundant_feature_names`, `missing_const_for_fn` persist.rs:57,63,
`nonminimal_bool` lib.rs:540,623) — clippy stopped in the dependency and never
reached the two id-sync test files, so there are no own-path clippy diagnostics
in the job log; own-path clippy was audited by hand. Test-side fixes only; no
production code, no public API change, no assertion weakened or dropped, no
local cargo run (CI-first).

- **b02** (`audit_20261231_1816_b02_key_revocation_proptest.rs`): 5× E0507
  cannot-move-out-of-shared-reference (test :192, :204, :214, :215, :230).
  `RecordStatus` derives only `Debug, Clone, PartialEq, Eq` — not `Copy`
  (`pkgs/id/crates/id-sync/src/federation/slices/b02_key_revocation.rs:176-177`)
  — and `find_record` returns `Option<&AcceptedRecord>` (:399-401), so
  `prop_assert_eq!(rec.status, …)` tried to move the status out of a borrow.
  Fixed by comparing references on both sides
  (`prop_assert_eq!(&rec_early.status, &RecordStatus::Flagged { … })`, likewise
  quarantined / accepted / escalated), leaving the records live for the
  following `is_releasable` / `historical_validity` / `signed_bytes` checks.
  Clippy hardening: `idx as u8` (pedantic `cast_possible_truncation`) →
  `u8::try_from(idx).unwrap()` in the summary test (idx < 8 by generator).
- **b03** (`audit_20261231_1816_b03_replay_guard_proptest.rs`): 6× E0382
  borrow-of-moved-value (`err_null` :52, `err_future` :72, `err_old` :98,
  `err_replay` :155, `err_conflict` :172, `err` :291) plus 1× invalid format
  string at :239. `ReplayError` derives only `Debug, Clone, PartialEq, Eq` —
  not `Copy` (`pkgs/id/crates/id-sync/src/federation/slices/b03_replay_guard.rs:99-100`)
  — so the moving `prop_assert_eq!(err, …)` invalidated the following
  `as_str()` (:202-210) / `is_capacity_or_clock_fault()` (:217) borrows.
  Fixed by comparing references (`prop_assert_eq!(&err_null,
&ReplayError::MalformedEnvelope { … })`, etc., the sibling
  `audit_034740_b03_replay_guard_proptest.rs` form). Also fixed the latent
  seventh instance, `err_sat`, whose E0382 was masked because the format-string
  error was in the same test function. The format error itself:
  `prop_assert!` stringifies its condition, so the struct-pattern braces in
  `matches!(err_late, ReplayError::Expired { .. })` (variant at
  b03_replay_guard.rs:119) broke the format string; hoisted the `matches!`
  into `let late_is_expired = …;` and asserted the bool.

Residual risk: neither suite has executed yet (compile blocked verify-1), and
own-path clippy remains unobserved until a verify run gets past the id-grants
baseline; oracles were left exactly as authored apart from the reference
compares above.

## Round 34 fix-forward lane B — set fix12b34-id-worlds-1 (PR #36012)

Verify-1 run 53031212361: both stems `TEST_RC=101` (compile failures, no test
ran); `CLIPPY_RC_id-worlds=101` stopped in dependency `id-grants` (lib) on the
pre-existing baseline (#35382: redundant `test-support` feature name,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) —
not fixed here per lane scope, and clippy never reached either test file, so
own-path clippy was audited by hand. Test-side fixes only; no production or
API change, no assertion weakened, no local cargo run.

### creator_endpoint_audit_124138_proptest.rs (2 errors)

- `prop_assert!(matches!(res, Err(EndpointError::WrongRole { role: r }) if r == role))`
  (and the `serve_world` twin): `prop_assert!` stringifies a bare condition
  into its failure format string, so the struct-variant braces fail with
  "invalid format string: expected `}`, found `r`". Added explicit messages,
  the same form production's own tests use
  (`pkgs/id/crates/id-worlds/src/creator_endpoint.rs:927,1115`). Oracle
  unchanged and aligned: `WrongRole { role }` is a struct variant
  (creator_endpoint.rs:105-108) and `authorize` returns it with the presented
  role after the malformed-key check and before the author-equality check
  (creator_endpoint.rs:247-262), matching the test's precedence order.
- Clippy hardening (own path, unreached by clippy): three
  `assert_eq!("valid OptOutList", "failed")`-style constant assertions in the
  boundary tests replaced with `unreachable!(...)` (same fail-the-test
  semantics; cf. landed `creator_index_audit_115123_proptest.rs:423`), and one
  > 100-col line rewrapped.

### world_blob_authorization_edge_proptest.rs (6 errors + 1 warning)

- E0308 `slug_strategy`: `string_regex` yields `RegexGeneratorStrategy<String>`,
  so the `BoxedStrategy<String>` fallback mismatched. Added
  `.map(|strategy| strategy.boxed())` before `unwrap_or_else` (same pattern as
  the landed round-33 id-worlds fixes).
- E0599 `JoinCapability::from_bytes([u8; 32])` does not exist; the only
  constructor is `JoinCapability::from_wire(token: String)`
  (`pkgs/id/crates/id-worlds/src/world/mod.rs:297-303`). Now builds the
  arbitrary capability as `from_wire(encode_hex(&cap_raw))`
  (`world_session::encode_hex`, `src/world_session/hex.rs:26`), and clones it
  for the first resolution since `resolve_world_blob_authorization` consumes
  the capability by value (`src/world_blob_authorization.rs:56-61`) and the
  test resolves twice — a masked borrow-of-moved error behind the E0599.
- E0609 ×4: `WorldHandle::issue` returns `(Participant, JoinCapability)`
  (`src/world/handle.rs:1577-1585`), not a struct with named fields.
  `issued.capability` → `issued.1` (×3) and `issued.participant_id` →
  `issued.0.id` (`Participant { id, display_name }`, world/mod.rs:314-319) —
  the same tuple access production's own tests use
  (`src/world_blob_authorization.rs` tests: `issued.1`, `issued.0.id`).
  Oracles unchanged: uniform `WorldBlobAccessDenied` for missing caller /
  unassigned partition / cross-jurisdiction / unknown name
  (world_blob_authorization.rs:62-72 denial order), and the resolved
  `world_id`/`jurisdiction`/`participant_id` on the matching-jurisdiction path
  (world_blob_authorization.rs:73-86).
- Warning (would be `-D warnings` clippy): `std::future::Future` →
  `Future` (`unused_qualifications`, crates/id-worlds/Cargo.toml `[lints.rust]`).
  One >100-col line rewrapped.

Residual risk: clippy own-paths for both files remain unobserved until a
verify run gets past the id-grants baseline; the hand audit covered the known
patterns (constant assertions, redundant clones, qualifications, format
strings, line length). Compile/runtime proof is the parent's verify dispatch.

## Round 35 fix-forward lane B — set fix12b35-id-worlds-1 (PR #36035)

Verify-1 run 53040311949: `TEST_RC_id-worlds_program_gallery_audit_133621_proptest=101`
(single compile error, no test ran), `CLIPPY_RC_id-worlds=101` stopped in
dependency `id-grants` (lib) on the pre-existing baseline (#35382:
`redundant_feature_names`, `missing_const_for_fn` persist.rs:57,63,
`nonminimal_bool` lib.rs:540,623) — clippy never reached the id-worlds test
target, so own-path clippy was audited by hand. Test-side fix only; no
production or API change, no assertion weakened, no local cargo run
(rustfmt `--check` on the file: clean after formatting).

Root cause: `error[E0596]` at
`pkgs/id/crates/id-worlds/tests/program_gallery_audit_133621_proptest.rs:547` —
the boundary test declared `let gallery` but then calls the `&mut self`
admission mutations on it for the unknown-hash checks: `Gallery::remove`
(`pkgs/id/crates/id-worlds/src/program_gallery.rs:423-429`), `Gallery::refuse`
(`program_gallery.rs:449-455`), and `Gallery::approve`
(`program_gallery.rs:497`). The earlier calls in the same test are shared
borrows (`Gallery::search`, `program_gallery.rs:853`; `Gallery::author_page`,
`program_gallery.rs:294`), which is why only the last three sites errored.
Fix: `let gallery` → `let mut gallery`, exactly rustc's suggestion; the
binding is genuinely mutated, so no `unused_mut` follows.

Oracle alignment (the unknown-hash assertions the error masked):
`remove`/`refuse`/`approve` each resolve the held bundle first via
`Gallery::held` (`program_gallery.rs:838-842`), which returns
`AdmissionError::NotFound(content_hash.to_owned())` for an unheld hash
(variant at `pkgs/id/crates/id-worlds/src/program_gallery_admission.rs:299-303`,
`PartialEq` derived at :299) — so the exact
`Err(AdmissionError::NotFound(missing_hash))` comparisons are the production
truth. The preceding boundary oracles also match production:
`SearchIndex::search` rejects `query.text.len() > MAX_QUERY_BYTES` with
`SearchError::QueryTooLong(len)` (`program_gallery.rs:128-131`, constant at
:41; `Gallery::search` delegates at :853-854), and `author_page` gates on
`check_author_key` (`pkgs/id/crates/id-worlds/src/program_gallery_operator.rs:254-258`,
canonical lowercase hex via `parse_hex::<32>`), so `""` / `"not-hex"` /
uppercase `"AB"×32` yield `OperatorError::AuthorKey` while `"cd"×32` yields an
empty page (`program_gallery.rs:294-309`).

Latent-error check: rustc reported exactly one error for the target and
type-checked the rest of the file, including the three masked comparison
sites, so no second compile error is hiding behind the E0596. Clippy
hardening from the hand audit (pedantic+nursery warn, `-D warnings`,
crates/id-worlds/Cargo.toml `[lints.clippy]`): dropped the last-use
`tag.clone()` in the operator-tags assertion (`vec![tag]`, avoiding
`redundant_clone`; the two overlay-insert clones remain load-bearing), and
applied rustfmt to two hunks. No `unwrap`/`expect`/`panic`, casts, or
struct-pattern `prop_assert!` format-string hazards in the file.

Residual risk: no test in this suite has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; runtime oracles were re-checked by reading
production as cited above. Compile/runtime proof is the parent's verify

## Round 35 fix-forward lane B — set fix12b35-id-store-1 (PR #36034)

Verify-1 run 53040259009: both stems `TEST_RC=101` (compile, no test ran) —
`audit_195314_node_backup_pass5_proptest` 1× "invalid format string: expected
`}`, found `a`" (test :140) and `audit_195314_note_links_pass5_proptest` 4×
"invalid format string: expected `}`, found `.`" (test :257, :261, :265, :269).
`CLIPPY_RC_id-store=101` on the id-grants baseline (#35382) before clippy
reached these test targets, so own-path clippy was audited by hand.

Root cause (test-side only): `prop_assert!` with no message stringifies its
condition into the failure format string, so struct-variant pattern braces
break it. Hoisted each `matches!` into a named bool and asserted the bool —
the sibling convention (e.g. round-33
`audit_graph_index_20261231_165109_proptest.rs:135-138`). No assertion
weakened: the exact variant, guard (`actual == archive_bytes && limit ==
small_limit`), and `..` field patterns are unchanged. No production change,
no API widening, no local cargo run.

Oracle alignment (production citations):

- Ceiling below `archive_bytes` → `ArchiveTooLarge { actual, limit }` with the
  target untouched: variant at
  `pkgs/id/crates/id-store/src/node_backup/archive.rs:58-63`;
  `restore_node_backup` verifies bounded by `options.max_archive_bytes`
  before creating any files (`archive.rs:735-741`), and the bounded verify
  returns `ArchiveTooLarge { actual: archive_bytes, limit: max_archive_bytes }`
  when `archive_bytes > max_archive_bytes` (`archive.rs:658-663`).
- The four `LinkProjectionError` struct variants are declared at
  `pkgs/id/crates/id-store/src/note_links.rs:163-198` (`UnknownSource` :163,
  `RevisionNotOfSource` :171, `UnknownTarget` :181, `PinNotOfTarget` :189)
  and returned in the asserted order by `project_links`: unknown source
  (`note_links.rs:422-425`), revision-not-of-source (:427-431), superseded
  (non-head) links dropped before target/pin validation (:433-435), unknown
  target (:438-441), pin-not-of-target (:444-449). Permutation-invariance
  oracle also re-checked: edges are sorted by (source, target, surface, link
  ID) at `note_links.rs:461-474`, independent of input order.

Clippy hardening (own path, unreached by clippy): dropped a redundant
`payload.clone()` in the node-backup round-trip test (`payload` is not used
after seeding the sample store; pedantic `redundant_clone`). Hand audit of
both files found no other own-path issues: no `unwrap`/`expect`/`panic`, no
casts, no line over 100 cols, remaining clones all feed later assertions.

Residual risk: neither suite has executed yet (compile blocked verify-1),
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 35 fix-forward lane B — set fix12b35-id-sync-2 (PR #36033)

Verify-1 run 53040203220:
`TEST_RC_id-sync_audit_20261231_1933_b07_conflict_report_proptest=101`, single
compile error E0507 at test :208 (`stored.report.base` moved out of a shared
reference); clippy stopped on the id-grants baseline (#35382) before reaching
this file, so own-path clippy was audited by hand. Test-side fix only; no
production code, no public API change, no assertion weakened, no local cargo
run (CI-first).

Root cause: `ConflictStore::report` returns `Option<&StoredReport>`
(`pkgs/id/crates/id-sync/src/federation/slices/b07_conflict_report.rs:557-559`),
and `ConflictReport::base` is `Vec<EventId>` (:264) on a struct deriving only
`Debug, Clone, PartialEq, Eq` (:256-257), so
`prop_assert_eq!(stored.report.base, vec![e_base])` tried to move the vector
out of the borrow. Fixed by comparing slices, no clone and no allocation:
`prop_assert_eq!(stored.report.base.as_slice(), &[e_base])` — same exact
oracle (base is exactly `[e_base]`).

Oracle alignment: `create_report` sets `base: self.common_base(heads)` (:778);
`common_base` (:843-862) intersects the heads' ancestries and keeps only the
maximal common ancestors, so for the two concurrent children of `e_base` the
base is exactly `[e_base]`, as asserted. The neighbouring assertions are
sound as authored: `ReportStatus` derives `Copy` (:317), so `stored.status`
and `store.report(&report_id).unwrap().status` copy out of the borrow legally,
and `conflict_key(&self)` (:311-313) only borrows.

Latent-error / clippy hand audit of the whole file (rustc reported only the one
error, but clippy never reached the target): every other `prop_assert_eq!`
left-hand side is owned or `Copy` (decoded header fields, `heads()` vectors,
summary counts, `Copy` statuses/keys); all `.clone()`s feed later uses
(parents/body/encoded, signer authorizations for the second `policy_digest`);
no casts, no constant assertions, no struct-pattern `prop_assert!` format
hazard. Hardening while here: rewrapped the three >100-column `ingest` call
lines in the retention test to rustfmt shape.

Residual risk: the suite has never executed (compile blocked verify-1) and
own-path clippy remains unobserved until a verify run gets past the id-grants
baseline; compile/runtime proof is the parent's verify dispatch.

## Round 36 fix-forward lane B — set fix12b36-id-store-2 (PR #36060)

Verify-1 run 53052364682: both stems `TEST_RC=101` (compile, no test ran) —
`audit_location_index_20261231_203946_proptest` 7× "invalid format string"
(test :75, :79, :83, :87, :267, :397, :422) and
`audit_thread_text_20261231_214626_proptest` 1× E0382 use of moved value
(test :225). `CLIPPY_RC_id-store=101` on the id-grants baseline (#35382,
6 errors) before clippy reached these test targets, so own-path clippy was
audited by hand. Test-side fixes only; no production change, no API
widening, no assertion weakened, no local cargo run.

Root causes and fixes:

- `prop_assert!` with no message stringifies its condition into the failure
  format string, so the struct-variant pattern braces in
  `LocationIndexError::Field { field: .. }` /
  `BasisAhead { head: .. }` broke it. Hoisted each of the seven `matches!`
  into a named bool and asserted the bool — the sibling convention (round-35
  `audit_195314_note_links_pass5_proptest.rs:257-277`). The exact variant,
  `field` value, `head: None` / `head: Some(_)` patterns, and `..` are
  unchanged.
- E0382: `prop_assert_eq!(parsed, Ok(command.clone()))` moved `parsed`,
  which the following `if let Ok(round_tripped) = parsed` then used. Fixed
  by comparing by reference, `prop_assert_eq!(parsed.as_ref(), Ok(&command))`
  — the same exact oracle (parse of the noisy line is exactly `command`),
  no clone, and `parsed` stays alive for the canonical re-format assertion.

Oracle alignment (production citations):

- Scope labels: `LocationIndex::new` checks `"namespace"` then
  `"tenant_scope"` (`pkgs/id/crates/id-store/src/location_index.rs:716-724`);
  `check_label` returns `Field { field, .. }` for empty and for
  `len > MAX_LABEL_BYTES` (`location_index.rs:1505-1519`, constant 256 at
  :86), so empty/over-long labels name exactly the asserted field and a
  256-byte label is accepted. Unpaired cursor halves are rejected by
  `from_entries` (`location_index.rs:1199-1210`).
- Non-array locations view: `decode_assertions` returns
  `Field { field: "locations", .. }` when the present
  `LOCATIONS_VIEW_KEY` value is not an array
  (`location_index.rs:1337-1342`); an absent key yields empty (:1334-1336).
- Tombstone fold: `apply_tombstone` verifies and scope-checks first
  (`location_index.rs:928-930`), then `BasisAhead { head: None }` with no
  folded head (:931-936) and `BasisAhead { head: Some(head) }` when
  `basis_generation > head_generation` (:937-942); replay at the same order
  is `OutOfOrder` (:944-948), and a later `Stale` tombstone does not
  resurrect a `Deleted` entry (:953).
- Thread text: `parse_command` tokenizes with `split_whitespace`
  (`pkgs/id/crates/id-store/src/thread_text.rs:103-104`, so the padded,
  tab-joined, upper-case-hex line parses to the same command; hex decoding
  is case-insensitive) and runs `event.check()` before returning
  (`thread_text.rs:181-183`); `format_command` likewise checks first
  (`thread_text.rs:194-199`). Oversized/non-NFC hints therefore surface as
  `ThreadTextError::Event` via `ChatLink::check`
  (`pkgs/id/crates/id-store/src/chat.rs:117-130`, `MAX_HINT_BYTES` 128 at
  chat.rs:60), while empty/whitespace hints are `Syntax` from `blob_text`
  (`thread_text.rs:357-366`) and `parse_blob` (`thread_text.rs:408-412`).
  `USAGE` is the seven asserted command forms (`thread_text.rs:87-94`).

Latent-error / clippy hand audit (pedantic+nursery warn, `-D warnings`,
`crates/id-store/Cargo.toml` `[lints.clippy]`): rustc reported only the
errors above for each target and type-checked the rest, so no second
compile error hides behind them; the remaining `prop_assert!(matches!(..))`
sites use tuple variants (`UnsupportedSuite(_)`, `Event(_)`, `Syntax(_)`)
with no braces and are safe. Hardening while here: `make_envelope_id` is
now `const fn` (both callees are const — `ContentId::new`,
`pkgs/id/crates/id-core/src/id_shape.rs:404`; `EnvelopeId::from_content_id`,
`pkgs/id/crates/id-core/src/signed_envelope.rs:118`; nursery
`missing_const_for_fn`), inlined the one positional format argument
(`{formatted:?}`; pedantic `uninlined_format_args`), derived `Debug` on
`AllowAll`/`DenyThread` (`missing_debug_implementations`), and rewrapped
the five >100-column lines in the location-index file. Remaining clones
all feed later assertions/uses; no `unwrap`/`expect`/`panic`, no casts.

Residual risk: neither suite has executed yet (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; runtime oracles were re-checked by reading production
as cited above. Compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 36 fix-forward lane B — set fix12b36-id-store-1 (PR #36059)

Verify-1 run 53052364883:
`TEST_RC_id-store_audit_215947_ordered_cache_pass5_proptest=101`, single
compile error at test :25 — "there is no argument named `cache`", with
rustc's note that `format_args!` cannot capture variables when the format
string is expanded from a macro (the error originates in `prop_assert`'s
expansion). Clippy stopped on the id-grants baseline (#35382) before
reaching this file, so own-path clippy was audited by hand. Test-side fix
only; no production code, no public API change, no assertion weakened, no
local cargo run (CI-first).

Root cause: `prop_assert!(format!("{cache:?}").contains("OrderedCache"))`
nests a captured-identifier format string inside `prop_assert!`, which
re-expands its argument through `concat!`/`format_args!`; macro-expanded
format strings cannot capture surrounding variables, so `{cache:?}` has no
argument to bind. Fixed by hoisting the formatting out of the macro —
`let debug = format!("{cache:?}"); prop_assert!(debug.contains("OrderedCache"));`
— same exact oracle. The `Debug` impl being asserted is
`pkgs/id/crates/id-store/src/ordered_cache.rs:27-33`
(`debug_struct("OrderedCache")` with the `budget` field, non-exhaustive),
so the rendered string contains `OrderedCache` as asserted.

Oracle alignment re-checked against production for the whole suite:
`open` creates both tables and never evicts on a smaller budget
(`ordered_cache.rs:44-52`); `get` returns `None` for absent rows (:55-61);
`put` counts logical key+value bytes, evicts unkept FIFO candidates only
when over budget/row cap, and returns the evicted count (:85-145), so the
within-budget roundtrip evicts 0 and the kept-rows scenario (budget =
kept + one unkept row, equal-sized old/new rows) evicts exactly the old
row; kept rows accept an identical-bytes overwrite with `Ok(0)` and reject
different bytes (:96-101); `get_binary` strips the `0` tag, rejects other
tags and any length other than the exact expected payload (:71-80);
`keep` rejects an empty selection and rolls back atomically when a later
key is missing because the write transaction is dropped uncommitted
(:149-166); `remove` refuses a kept row without `explicit` and releases it
with `explicit=true` (:169-182); keys must be non-empty and ≤4096 bytes
(`checked`, :36-39), so `""` and the 4097-byte key are rejected by
`get`/`put`/`remove` alike. Budget arithmetic in the binary test cannot
evict (worst case ≈313 of 4096 bytes), so no assertion depends on eviction
there.

Latent-error / clippy hand audit of the whole file (rustc reported only the
one error, but clippy never reached the target): the other two captured
format strings (`"{key}-json"`, `"{present_key}-missing"`) sit in plain
code, not inside a macro, so capture is legal there; no other
`prop_assert!` argument contains a format string or braces; every
`prop_assert_eq!` side is owned or `Copy`; both `.clone()`s (`value`,
`payload`) feed later assertions; no `unwrap`/`expect`/`panic`, no casts
(`u64::try_from(...).unwrap_or(u64::MAX)` only). Hardening while here:
rewrapped the one >100-column comment line in the atomic-keep test.

Residual risk: the suite has never executed (compile blocked verify-1) and
own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime proof is the parent's verify dispatch.

## Round 36 fix-forward lane B — set fix12b36-id-sync-3 (PR #36056)

Verify-1 run 53052365246: all three stems `TEST_RC=101` (compile only, no
test ran); clippy stopped in the id-grants baseline (#35382) before reaching
these files, so own-path clippy was audited by hand against the crate lint
set (pedantic/nursery warn, `-D warnings`). Test-side fixes only; no
production code, no public API widening, no assertion weakened, no local
cargo run.

- **discovery_client** (`gemini_r219_discovery_client_proptest.rs`): 1×
  E0382 use of moved `self_host` — `prop_assert_eq!(self_host, …)` moved the
  non-`Copy` config (`ClientDiscoveryConfig` derives `Clone` only,
  `pkgs/id/crates/id-sync/src/discovery_client.rs:39`) before the field
  assertions. Now compares references
  (`&self_host` vs `&ClientDiscoveryConfig::default()`;
  `fresh_self_host()` is `Self::default()` at discovery_client.rs:55-57).
- **meta_client** (`xmod_202609_meta_client_proptest.rs`): 2× "no argument
  named `err`" — `prop_assert!` stringifies its condition into a format
  string, so the captured `{err}` inside `format!("{err}")` cannot capture.
  Hoisted `err.to_string()` into `rendered` at both trailing-byte sites;
  oracle unchanged (`decode_meta_exact` refuses trailing bytes with that
  wording, `pkgs/id/crates/id-sync/src/protocol.rs:519-527`).
- **admission** (`xmod_220256_admission_proptest.rs`): 13 errors.
  - 6× invalid format string: struct-pattern braces (`EnvelopeError::Field
{ field: …, .. }`, `AdmissionRejection::Policy { .. }`) inside
    `prop_assert!(matches!(…))`. The two `SyncAdmission` sites now bind the
    `matches!` to a named bool first (domain check
    `pkgs/id/crates/id-sync/src/admission.rs:388-396`, payload check
    admission.rs:397-405); the four Bridge sites are replaced below.
  - 3× E0308: `apply_revocation` returns `Result<Vec<String>,
RevocationError>` (affected record ids,
    `pkgs/id/crates/id-sync/src/federation/slices/b02_key_revocation.rs:490-493`),
    not `Result<()>`. Bound as `affected_*` and asserted empty (no accepted
    records exist to sweep), strengthening the original oracle. Revocation
    problem strings re-checked against admission.rs:415-441.
  - 4× E0624: `VerifiedBridgeBatchReceipt::after_authenticated_transport`
    is `pub(crate)` by design — the receipt is documented "Unforgeable
    (outside this crate)" (`pkgs/id/crates/id-sync/src/bridge.rs:264-289`) —
    so it was not widened. Public-API equivalent: the two Bridge tests now
    drive a public `BridgeDialer::sync` session over a scripted
    authenticated `BridgeTransport` (challenge / empty HELLO / two all-skip
    range flights / one `TAG_BATCH` frame). The dialer mints the receipt
    internally for the exact received bytes and presents it to
    `BridgeBatchAdmission::admit` under topic `ws` (bridge.rs:801-820),
    the same path a live session takes. Mismatched binding (dialer
    `other_binding` vs adapter `binding_id`, valid encoded batch) asserts
    the exact gate refusal "Bridge peer receipt, binding, or topic is not
    authorized" (admission.rs:588-594) plus an empty store; malformed wire
    batch under matching binding asserts session failure plus an empty
    store (the dialer decodes the batch before admission, bridge.rs:802,
    so the admission `Malformed` branch at admission.rs:595-606 is only
    reachable in-crate). A bad topic or a receipt bound to other bytes
    cannot be presented through the public surface at all; those refusals
    are pinned via `allows_topic` (admission.rs:568-572, allow-list built
    at admission.rs:546-550) and `body_hash_hex` digest/length inequality
    (receipt digest basis, bridge.rs:261-263,284-289), and remain covered
    directly by the in-crate admission/bridge tests — the established
    pattern of `tests/admission_proptests.rs` and
    `tests/gemini_r213_admission_proptest.rs`.

Residual risk: none of the three suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; the scripted-session frame sequence was
derived by reading `BridgeDialer::run_session` (bridge.rs:667-830), not
executed locally per lane rules.

## Round 36 fix-forward lane B — set fix12b36-id-sync-2 (PR #36055)

Verify-1 run 53052364611: all four stems `TEST_RC=101` (compile, no test
ran) — `audit_20261231_2018_b08_sync_scope_proptest` 2 errors (invalid format
string at test :232, E0382 partial move of `plan` at :305),
`audit_20261231_2018_b09_anti_entropy_proptest` 1× E0382 (`second`, :176),
`audit_20261231_2126_b17_query_grants_proptest` 2× E0382 (`gp` :208,
`relay_pks` :237), `audit_212758_transfer_proptest` 1 error (no argument
named `receipt`, :81). `CLIPPY_RC_id-sync=101` on the id-grants baseline
(#35382) before clippy reached these targets, so own-path clippy was audited
by hand. Test-side fixes only; no production code, no public API change, no
assertion weakened, no local cargo run (CI-first).

Root causes and fixes:

- `prop_assert!` with no message stringifies its condition into the failure
  format string, so the closure braces in b08 :232 broke it, and the captured
  `format!("{receipt:?}")` inside `prop_assert!` in transfer :81 could not
  capture through the macro. Hoisted both into named bindings
  (`tenant_boundary_divergence`, `receipt_debug`) and asserted those — same
  exact predicates.
- `prop_assert_eq!` evaluates its operands by value, so comparing a
  `Vec` field moved it out of the parent (`plan.push_tombstones`,
  `second.forward.offer.refused_by_remote`, `gp.relays` + `relay_pks`).
  Switched those three comparisons to slice equality
  (`.as_slice()` vs `&[…]` / `relay_pks.as_slice()`) — identical exact
  oracles, no clone, no allocation, parents stay usable for the following
  `pending_transfer_count()` / `diverged_object_count()` / `can_forward()`
  and `relay_pks` loop assertions.
- Latent masked error (transfer): `prop_assert_eq!(receipt.clone(), receipt)`
  moved `receipt`, and the following format assertion that used it again was
  the very line the format error masked — fixing only the capture would have
  surfaced an E0382. The hoisted `receipt_debug` assertion now runs before
  the clone-equality, which is the last use of `receipt`.

Oracle alignment (production citations):

- b08: a remote tombstone retires local content only when the local record
  is inside the link's bounds; otherwise divergence is
  `excluded.divergence_kind()` (`b08_sync_scope.rs:697-707`), i.e.
  `TenantBoundary` for the cross-tenant record. `ExchangePlan::push_tombstones`
  is `Vec<String>` (:498) and `pending_transfer_count(&self)` sums the five
  transfer vectors (:535-541), so exactly `["tomb-00"]` ⇒ count 1.
- b09: `Offer::refused_by_remote` is `Vec<EventId>`
  (`b09_anti_entropy.rs:424`), populated when `remote_refused` contains the
  event (:366-368) instead of re-offering it; `diverged_object_count(&self)`
  is `self.divergence.len()` (:509-511).
- b17: `GrantPath::relays` is `Vec<PeerKey>` (`b17_query_grants.rs:381-383`),
  built as the grants' `relay_id`s in order (:460), and
  `can_forward(&self)` is `remaining_hops > 0` (:404-406).
- transfer: `TransferReceipt` derives `Debug, Clone, PartialEq, Eq`
  (`transfer.rs:72-73`), so the Debug rendering is non-empty and the
  clone-equality oracle is exact.

Clippy hardening from the hand audit (pedantic+nursery warn, `-D warnings`,
crates/id-sync/Cargo.toml `[lints.clippy]`): the three b09
`offer.withheld` comparisons also moved to slice equality (same
`useless_vec` exposure as the error sites), and the two `as` casts
(`i as u64` in b08, `(max_hops - 1) as usize` in b17) became
`try_from(...).unwrap()` (both files already allow `unwrap_used`; values are
bounded by the strategies, so semantics are unchanged). Remaining clones in
all four files feed later assertions; no other `prop_assert!` brace/format
hazards, no other move-then-borrow sites (rustc type-checked the rest of
b09/b17 and reported only the errors above; b08's remaining sites were
checked the same way).

Residual risk: none of the four suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; compile/runtime/clippy proof is the parent's
verify dispatch.

## Round 37 fix-forward lane B — set fix12b37-id-store-1 (PR #36081)

Verify-1 run 53065070291: both stems TEST_RC=101 (compile); clippy blocked
by the id-grants baseline (#35382, tolerated) before own-paths. Test-side
fixes only; no production changes. rustfmt applied to both edited files.

### audit_224803_chain_pass5_proptest.rs (3 errors: E0308 x2, E0277)

- `nonzero_seq` strategy `1u64..=10_000` -> `1u32..=10_000`. Current
  contract: `sign(key, seq_num: SeqNum, ...)` where `SeqNum` is
  `p2panda_core::SeqNum` (= `u32`, per the compiler) imported at
  `crates/id-store/src/chain.rs:21`, signature at `chain.rs:586-592`;
  the refusal carries the same type, `ChainError::MissingBacklink(SeqNum)`
  at `chain.rs:81`, produced at `chain.rs:596`. Oracle unchanged in
  substance: seq 0 + backlink -> `UnexpectedBacklink` (`chain.rs:595`),
  nonzero seq without backlink -> `MissingBacklink(seq)` (`chain.rs:596`).
- Clippy hardening (pedantic+nursery warn, `-D warnings`,
  crates/id-store/Cargo.toml `[lints.clippy]`): dropped the redundant
  `kind0.clone()` (original never reused; remaining clones feed later
  assertions). No other `prop_assert!` brace/format hazards in the file;
  validate oracles re-checked against `chain.rs:356-370` (after-count,
  duplicate, kind length, NFC — each test case isolates one defect).

### audit_233927_graph_live_sub_pass5_proptest.rs (10 errors: FMTSTR, E0063 x2, E0599 x7)

- FMTSTR (line 143): struct-pattern `prop_assert!` with no message —
  added explicit message `"expected empty complete snapshot page"`
  (recipe FMTSTR-a). Oracle: unreadable + non-disclosing subscribe seeds
  nothing (`crates/id-store/src/graph_live_sub.rs:173` refuses only
  `DiscloseUnauthorized`; seeding gated on `readable` at :179), register
  starts in Snapshot phase (`crates/id-core/src/graph/live_sub.rs:518-525`),
  first poll of an empty view is a complete empty `SnapshotPage`
  (`live_sub.rs:793-813`).
- E0063 x2: `Row` gained `support: Vec<Support>`
  (`crates/id-core/src/graph/live_sub.rs:69-76`, field at :75). Added
  `support: Vec::new()` to both literals; `decode_row_triple` reads only
  `row.key` (`crates/id-store/src/graph_live_sub.rs:90-92`), so empty
  support is faithful and the roundtrip/corrupt oracles are unchanged.
- E0599 x4: `HostConfig::default()` no longer exists — `HostConfig` is a
  plain struct `{ store_epoch, retention, ring_cap }` with no `Default`
  impl (`crates/id-core/src/graph/live_sub.rs:290-297`). Added a
  `host_config()` helper `{ store_epoch: 1, retention: 16, ring_cap: 8 }`
  (same values as sibling suite audit_023522) and used it at all 4 sites.
- E0599: `DisclosureProfile::HideUnauthorized` renamed — current variants
  are `DiscloseUnauthorized` / `LowDisclosure`
  (`crates/id-core/src/graph/query.rs:97-106`); `LowDisclosure` is the
  treat-as-empty profile (:102-105), matching the test's intent and the
  bridge check at `graph_live_sub.rs:173`. Comment updated to match.
- E0599 x2: `EndReason::ClientClosed` renamed — current variants are
  `Revoked` / `Cancelled` (`crates/id-core/src/graph/live_sub.rs:205-210`);
  `Cancelled` ("the subscriber cancelled", :208-209) is the client-close
  intent. End/release oracles re-checked: `end` marks `Phase::Ended`
  (`live_sub.rs:727-736`), `release` removes only ended subs and reports
  whether it did (:739-750), unknown ids fail `UnknownSub` in
  poll/grant_credits/resnapshot/end (:716-789).
- Remaining oracles re-checked against current production:
  vis-key pattern mismatch is checked before policy
  (`graph_live_sub.rs:166-170`); non-matching mutations filter to
  `Ok(None)` with head unchanged and matching ones commit
  (`graph_live_sub.rs:229-265`).

Residual risk: neither suite has executed yet (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 37 fix round 2 — set fix12b37-id-store-1 (PR #36081)

Verify-2 run 53066628508: `audit_224803_chain_pass5_proptest` TEST_RC=0
(green, untouched); `audit_233927_graph_live_sub_pass5_proptest` TEST_RC=101
(runtime, 3 passed / 1 failed); clippy own-paths empty (id-grants baseline
#35382 only). Failing test:
`prop_apply_mutations_filters_non_matching_and_advances_watermark` panicked
with `subscribe failed: graph index unavailable: meta missing` (minimal
input shrank `graph_match` to all-zero; the graph value is not the cause —
any readable subscribe against this setup hits it).

Root cause (test setup, not a production regression): the test opened a
fresh `GraphIndex` and immediately subscribed with a readable policy.
Current production contract: `GraphIndex::open` creates a file with "no
tables until `rebuild` or `rebuild_all` runs, so it reports unavailable"
(`pkgs/id/crates/id-store/src/graph_index/mod.rs:473-476`); a readable
subscribe seeds from the index (`pkgs/id/crates/id-store/src/graph_live_sub.rs:179-183`),
the seed scan opens a read session
(`pkgs/id/crates/id-store/src/graph_query_ir.rs:293`), and that fails
closed with `IndexError::Unavailable("meta")` when the meta table is absent
(`graph_index/mod.rs:522-524`, `:1070-1074`). The sibling
unauthorized/hide test passed precisely because seeding is gated on
`readable` (`graph_live_sub.rs:179`), so it never scanned the unbuilt
index. Production's own bridge tests rebuild before subscribing
(`graph_live_sub.rs:455`, `:568` — the latter with a possibly-empty seed
set, exactly this scenario).

Fix (test file only, no production change, no assertion weakened): after
`GraphIndex::open` in the apply-mutations test, initialize the empty
baseline with `index.rebuild(Vec::<IndexedTriple>::new())`
(`rebuild` replaces the whole index and initializes the secondary/meta
tables, `graph_index/mod.rs:567-580`), failing the case with a named
message if the rebuild itself errors. All original oracles stand:
non-matching mutation filters to `Ok(None)` with head unchanged, matching
mutation commits `Some(watermark)` and advances head
(`graph_live_sub.rs:229-265`), end/release succeed exactly once. No local
build/test per lane rules; rustfmt was not available in this seat, so the
added lines follow the file's existing formatting by hand. Compile/runtime
proof is the parent's verify dispatch.

## Round 37 fix-forward lane B — set fix12b37-id-store-2 (PR #36082)

Verify-1 run 53065121073: stem
`audit_removal_visibility_20261231_223338_proptest` `TEST_RC=101`
(compile, 2 errors, no test ran); clippy errors only on the
id-core/id-grants baseline (#35382), no own-path clippy diagnostic
in the test file. Test-side fixes only; no production changes, no
assertion weakened or dropped, no local cargo run (CI verifies;
rustfmt not available on the seat, edits preserve existing
formatting).

Root cause: 2× E0382 borrow-after-move in
`pkgs/id/crates/id-store/tests/audit_removal_visibility_20261231_223338_proptest.rs`.
`prop_assert_eq!` evaluates operands by value, and neither type is
`Copy`: `RemovalVisibility` derives only `Clone, Debug, Serialize,
Deserialize, PartialEq, Eq`
(`pkgs/id/crates/id-store/src/removal_visibility.rs:65`) and
`HideDirective` likewise (`removal_visibility.rs:49`), so
`record.hide` is `Option<HideDirective>`, also not `Copy`.

- Line 102: `prop_assert_eq!(record.hide, None)` partially moved
  `record`, then line 103 borrowed it for `record.visibility()`.
  Fixed to compare references: `prop_assert_eq!(&record.hide, &None)`.
- Line 146: `prop_assert_eq!(back, record)` moved `back`, then
  line 147 borrowed it for `back.visibility()`. Fixed to
  `prop_assert_eq!(&back, &record)`, the same reference-compare
  form the serde round-trip property in this file already uses
  (`&back, &record`).

Oracle alignment: no oracle changed — every expectation was
re-checked against current production and already matches:

- Visibility truth table (`Hidden` iff concurrent AND hide
  present) and membership-axis independence:
  `removal_visibility.rs:107-113` (`visibility`), `:116-118`
  (`is_visible`); membership is recorded context only
  (`:78-80`).
- `kept` constructor invariants (concurrent, `hide: None`, given
  id/kind/membership, therefore `Visible`):
  `removal_visibility.rs:89-102`.
- `hide: None` omitted from JSON and `null` deserializing to
  `None`: `#[serde(default, skip_serializing_if = "Option::is_none")]`
  at `removal_visibility.rs:82`.
- Unknown fields rejected on both structs:
  `#[serde(deny_unknown_fields)]` at `removal_visibility.rs:50`
  (`HideDirective`) and `:66` (`RemovalVisibility`).
- Snake-case enum serde and `Document < Tag` ordering:
  `ContentKind` derives `PartialOrd, Ord` in declaration order
  with `rename_all = "snake_case"` at `removal_visibility.rs:25-33`;
  `MembershipState` snake-case at `:38-45`.

Residual risk: the suite has not executed yet (compile blocked
verify-1) and own-path clippy was not reached past the baseline;
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 37 fix-forward lane B — set fix12b37-id-sync-3 (PR #36080)

Verify-1 run 53065023107: both stems `TEST_RC=101` (compile),
`CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors) before
clippy reached the id-sync test targets. Test-side fixes only; no production
code, no public API change, no local cargo/rustfmt on the seat (rustfmt not
installed; one >100-col signature hand-wrapped).

- **admission** (`gemini_r221_admission_proptest.rs`): 7 errors.
  4× invalid format string + 1× no-argument-named `admission`:
  `prop_assert!` stringifies its condition, so struct-pattern braces in
  `matches!(res, Err(... Policy { .. }))` / `Field { field: "domain", .. }`
  and the captured `{admission:?}` inside `format!` break its format string.
  Bound each `matches!` to a named bool and hoisted the `format!` into a
  `debug_repr` let (strengthened to assert it contains `SyncAdmission`,
  the `Debug` impl at `pkgs/id/crates/id-sync/src/admission.rs:137-141`).
  2× E0624: `VerifiedBridgeBatchReceipt::after_authenticated_transport` is
  `pub(crate)` by design — "Unforgeable (outside this crate)"
  (`pkgs/id/crates/id-sync/src/bridge.rs:265-277`) — so the direct
  `BridgeBatchAdmission::admit` binding-mismatch/tampered-batch property is
  not testable from an integration test; removed it with a header note,
  following the landed precedent in `tests/admission_proptests.rs` and
  `tests/gemini_r213_admission_proptest.rs`. The gate itself
  (binding/topic/receipt check → `AdmissionRejection::Policy`,
  `src/admission.rs:586-594`) is covered in-crate by
  `bridge_pipeline_refuses_bytes_that_do_not_match_the_receipt`
  (`src/admission.rs:1251-1276`). No production visibility widened.
  Remaining oracles re-checked against production: domain constants
  `SYNC_DOMAIN = "id/sync"` (`src/admission.rs:122`) and
  `BRIDGE_ADMISSION_DOMAIN = "id/bridge-batch"` (`src/admission.rs:440`);
  default topics exactly `ws` / `http/pull` / `http/log`
  (`src/admission.rs:546-549`, `allows_topic` at :571-573); non-sync domain
  → `Malformed(Field { field: "domain", .. })` and undecodable sync-domain
  payload → `Malformed(Field { field: "payload", .. })`, both from
  `decode_carrier` (`src/admission.rs:388-403`), which runs first in
  `admit_with_commit` (`src/admission.rs:276`) before revocation/pipeline
  checks; a <24-byte payload cannot decode as a signed chain event
  (`pkgs/id/crates/id-store/src/chain.rs:625`).
- **transfer** (`gemini_r221_transfer_proptest.rs`): 2× no-argument-named
  (`outcome`, `receipt`) from `prop_assert!(!format!("{x:?}").is_empty())`;
  hoisted both `format!`s into `debug_repr` lets (receipt one strengthened
  to assert it contains `TransferReceipt`). Clippy hardening:
  `outcome_from_index` → `const fn` (pedantic `missing_const_for_fn`).
  Oracles re-checked: labels `copied` / `already_present` / `replaced`
  (`pkgs/id/crates/id-sync/src/transfer.rs:62-68`), outcome precedence
  already-present > replaced > copied (`src/transfer.rs:93-101`),
  `pushed_bytes() == !already_present` (`src/transfer.rs:105-107`),
  `is_renamed() == (source_name != dest_name)` (`src/transfer.rs:112-114`),
  `TransferOutcome: Copy` (`src/transfer.rs:49`) and
  `TransferReceipt: Clone` (`src/transfer.rs:72`).

Residual risk: neither suite has executed yet (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; oracles were aligned by reading production, not by
local execution.

## Round 37 fix-forward lane B — set fix12b37-id-sync-2 (PR #36079)

Verify-1 run 53064973777: all four stems `TEST_RC=101` (compile, no test
ran), all FMTSTR — `audit_20261231_2237_b27_claim_log_proptest` 1 error
(invalid format string, test :275), `audit_20261231_2315_b28_takeover_response_proptest`
2 errors (invalid format string, test :118/:122),
`audit_20261231_2315_b29_receipt_contradiction_proptest` 1 error (invalid
format string, test :189), `audit_222723_discovery_client_proptest` 1 error
(no argument named `order_a`, test :150). `CLIPPY_RC_id-sync=101` on the
id-grants baseline (#35382) before clippy reached these targets, so own-path
clippy was audited by hand. Test-side fixes only; no production code, no
public API change, no assertion weakened, no local cargo run (CI-first).

Root cause and fix (all four stems): `prop_assert!` with no message
stringifies its condition into the failure format string, so struct-pattern
braces (`BindingError::UnboundKey { .. }`, `RecordStatus::Flagged { .. }`,
`RecordStatus::Quarantined { .. }`) broke the format parser, and the captured
`format!("{order_a:?}")` inside `prop_assert!` could not capture through the
macro. Hoisted each predicate/rendering into a named binding
(`unbound_is_unbound_key`, `prior_is_flagged`, `suspect_is_quarantined`,
`err_is_unbound_key`, `order_a_debug`) and asserted those — same exact
predicates. Clippy hardening from the hand audit: b28's
`payload_prior.clone()` was a redundant clone (the original is never used
after `admit`), now moved; all other clones in the four files feed later
assertions, there are no `as` casts, and no other `prop_assert!`
brace/format hazards or move-then-borrow sites (`Cause` and `Verdict` are
`Copy`, `b28_takeover_response.rs:80`, `b29_receipt_contradiction.rs:492`;
std `assert_eq!` borrows, so the discovery constructor test's reuse of
`self_host` is sound).

Oracle alignment (production citations; paths under
`pkgs/id/crates/id-sync/src/`):

- b27: kind tags are 1/2, so tags ≥3 decode as `UnknownKind`
  (`federation/slices/b27_claim_log.rs:60-61,186-192`) and trailing bytes as
  `Malformed` (b27_claim_log.rs:227-237). `append` rejects empty
  author/subject/statement and statements over `MAX_STATEMENT_BYTES`
  (b27_claim_log.rs:57,394-407), unknown reply targets and subject
  mismatches (b27_claim_log.rs:415-428), then verifies signer binding before
  the duplicate-id check (b27_claim_log.rs:429-440); an unbound key is
  `BindingError::UnboundKey` and a corrupted signature `BadSignature`
  (`federation/slices/b05_signer_binding.rs:295-315`). Summary/count/replies
  accounting is b27_claim_log.rs:490-532; evidence neutrality is
  b27_claim_log.rs:351-361.
- b28: `KeyCompromise` maps to non-hostile `Cause::KeyCompromise` while
  `ServerTakeover`/`Undetermined` map to hostile causes
  (`federation/slices/b28_takeover_response.rs:81-94,438-449`), with
  `peer_disabled` set exactly for hostile causes
  (b28_takeover_response.rs:495-500). Blast windows split at
  `suspected_from` on local `admitted_at` (b28_takeover_response.rs:522-531)
  and the revocation sweep flags pre-start records and quarantines
  at/after-start records (`federation/slices/b02_key_revocation.rs:524-541`),
  both historically `Indeterminate` (b02_key_revocation.rs:218-224).
  `decision` reports `RevokedKey` before `DisabledPeer`, then
  `HostileLineage` for lineage keys of a hostile server
  (b28_takeover_response.rs:368-378, b02_key_revocation.rs:426-436).
  Re-attestation by a hostile-lineage key is refused
  (b28_takeover_response.rs:562-574); witness/re-attestation clearance is
  b02_key_revocation.rs:576-600. Declaration validation order (duplicate
  incident, suspicion-after-detection, unknown server, empty/foreign key
  set) is b28_takeover_response.rs:423-449.
- b29: `RecipientSet::Exact` canonicalizes by sort+dedup for both `root()`
  and `canonical_bytes()`
  (`federation/slices/b29_receipt_contradiction.rs:148-165,231-242`).
  `verify_commitment` rejects empty recipients, inverted intervals, then
  binding/signature (only `BadSignature` is remapped, so unbound stays
  `Binding(UnboundKey)`), then `NotYetValid`/`Expired` outside the inclusive
  window (b29_receipt_contradiction.rs:375-404).
  `evaluate_commitments` reports `Dimension(Scope)` on scope mismatch,
  `DivergentCommitments` when bindings match but digest/set diverge, and
  `Consistent` for identical commitments
  (b29_receipt_contradiction.rs:664-720); empty receipts are `NoCounterpart`
  (b29_receipt_contradiction.rs:640-650). Counter dedup/expiry is
  b29_receipt_contradiction.rs:764-779, `is_live` is inclusive of
  `retention_expires` (b29_receipt_contradiction.rs:485-487), and
  `publish_finding` logs a claim whose subject is the accountable peer
  (b29_receipt_contradiction.rs:835-848,854-872).
- discovery_client: `subscribe` dedups and preserves order, `unsubscribe`
  retains non-matching keys (so injected duplicates all go)
  (`discovery_client.rs:71-82`); invite-only/count follow the subscription
  list (discovery_client.rs:92-102); `fresh_self_host()` is `Self::default()`
  and hosted subscribes to exactly the curated key
  (discovery_client.rs:55-68); relay disclosure/direct-connection contract is
  discovery_client.rs:107-132,164-167, and the `ClientDiscoveryConfig`
  `Debug` derive backing the non-empty rendering is discovery_client.rs:36;
  pkarr/registry visibility is discovery_client.rs:139-157.

Residual risk: none of the four suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; compile/runtime/clippy proof is the parent's
verify dispatch.

## Round 37 fix-forward lane B — set fix12b37-id-worlds-1 (PR #36083)

Verify-1 run 53065168678: `TEST_RC_id-worlds_world_replication_edge_proptest=101`
(single compile error, no test ran), `CLIPPY_RC_id-worlds=101` stopped in
dependency `id-grants` (lib) on the pre-existing baseline (#35382:
redundant `test-support` feature name, `missing_const_for_fn` persist.rs:57,63,
`nonminimal_bool` lib.rs:540,623) — clippy never reached this test file, so
own-path clippy was audited by hand. Test-side fix only; no production or
API change, no assertion weakened, no local cargo run.

Root cause: `error[E0382]: borrow of moved value: joined` at
`pkgs/id/crates/id-worlds/tests/world_replication_edge_proptest.rs:107` —
`prop_assert_eq!(reassembled, joined)` (test :104) moved the `Vec<u8>`, and
the following `joined.strip_suffix(b"\n")` then borrowed it. Fixed by
comparing slices, `prop_assert_eq!(reassembled.as_slice(),
joined.as_slice())` — the same exact byte-equality oracle, no clone, and
`joined` stays live for the malformed-payload check. Clippy hardening from
the hand audit (pedantic+nursery warn, `-D warnings`,
crates/id-worlds/Cargo.toml `[lints.clippy]`): the last-use `raw.clone()`
feeding `flipped` (test :142) became a move (`let mut flipped = raw;`),
avoiding `redundant_clone`; the earlier `raw.clone()` for `no_nl` is
load-bearing (`raw` feeds both digest assertions after it). No
`unwrap`/`expect`/`panic`, casts, constant assertions, or struct-pattern
`prop_assert!` format-string hazards in the file (the two `matches!` sites
use the tuple variant `Err(ReplicationError::MalformedPayload)`).

Oracle alignment re-checked against current production (all in
`pkgs/id/crates/id-worlds/src/world/replication.rs`, unchanged as authored):
base cursor is ordinal 0 with a digest seeded by domain/world/source/
header-version (:159-170), `is_base` is `ordinal == 0` (:141-143), and
`entries_ahead_of` is `checked_sub` on ordinals (:148-150), so the
domain-separation, `Some(count)`, and trailing-`None` oracles hold;
`advance_cursor` is length-prefixed and increments ordinal by one
(:176-190), so the two-step vs concatenated one-step split chains
differently at ordinals 2 vs 1; the cursor serde round-trip matches the
derived `Serialize`/`Deserialize` on `ReplicationCursor` (:127-135).
`split_entry_payload` returns `Ok(vec![])` for empty input, refuses a
non-newline-terminated payload with `MalformedPayload`, and otherwise
chunks only at newline boundaries within `MAX_REPLICATION_PAYLOAD_BYTES`
(256 KiB, :116) preserving exact concatenation (:225-253) — the generated
lines (≤15 × ≤64 bytes) sit far below the bound, so the non-empty,
newline-terminated, within-bound, reassembles-exactly oracles hold.
`chain_payload` returns the cursor unchanged for an empty payload and
`MalformedPayload` for a non-newline-terminated one (:554-566);
`frame_digest`/`payload_digest` are deterministic domain-separated BLAKE3
(:205-210, :537-542), so a flipped byte changes both; `Snapshot`/`Tail`
carry journal entries, neither is a sidecar chunk, and `Tail` is not
terminal (:293-308).

Residual risk: the suite has never executed (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 38 fix-forward lane B — set fix12b38-id-sync-2 (PR #36124)

Verify-1 run 53076363837: all three stems `TEST_RC=101`,
`CLIPPY_RC_id-sync=101`. Clippy stopped on the id-grants baseline (#35382,
6 errors) before reaching id-sync test targets, so own-path clippy was
unobserved; the hardening below is static. Test-side fixes only; no
production code, no public API change, no local cargo.

- **b32 ingest gate** (`audit_20270101_0034_b32_ingest_gate_proptest.rs`):
  compile error E0382 ×3 (lines 107/189/194) — borrow of moved `err` /
  `future_err` / `stale_err`. `RejectReason` derives `Clone`, not `Copy`
  (`pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs:173`),
  so `prop_assert_eq!(err, ...)` moves it before the predicate checks
  (`is_replay` :207, `is_freshness_error` :213). Fix: predicate asserts
  first, equality assert last, at all three sites; no assertion dropped
  or weakened, no clone added. Remaining oracles re-checked statically
  against `admit` stage order (signature presence → signer binding →
  signature → semantic digest → authorization → freshness → replay) in
  the same file; tampered-payload `SemanticInvalid` holds because the
  preimage binds `payload_digest`, not the payload bytes (:122-132).
- **negative cache** (`audit_20270101_0126_negative_cache_proptest.rs`):
  runtime oracle failure in `budget_accounting_and_model_equivalence`,
  left `1` right `0` at line 135; minimal input insert k0 ttl=1 at
  t=100, then insert k1 ttl=0 at t=101. Test model error, not production:
  expiry is lazy — `insert` removes/replaces only the same key
  (`pkgs/id/crates/id-sync/src/negative_cache.rs:58-77`), expired entries
  for other keys stay retained and counted by `entry_count` (:109-113)
  until `contains` on that key removes it (:84-86) or `prune_expired`
  sweeps (:134-143). The model swept expired entries on every insert
  (`model.retain(...)`); removed that sweep with an explanatory comment.
  Model `contains`/`prune`/`clear`/zero-TTL arms already matched
  production. Also made `key_for` a `const fn` (pedantic
  `missing_const_for_fn`, unobserved by clippy).
- **admission** (`audit_234450_admission_proptest.rs`): compile error ×2
  (lines 165/176) — invalid format string. `prop_assert!` stringifies its
  condition into a format string, so the struct-pattern braces in
  `EnvelopeError::Field { field: "domain", .. }` / `{ field: "payload", .. }`
  do not parse. Fix: bind each `matches!` to a named bool, then
  `prop_assert!(bool)`; assertions unchanged in strength. Oracle
  alignment: `decode_carrier` returns exactly those `Field` errors for
  wrong domain / undecodable payload before revocation checks
  (`pkgs/id/crates/id-sync/src/admission.rs:388-404`; `admit` calls it at
  :276 before `check_carrier_revocations` at :282); revocation policy strings
  ("envelope key" / "presenting peer" / "event author") at :420/:425/:432;
  topic allowlist `["ws", "http/pull", "http/log"]` at :546-549;
  `SYNC_DOMAIN`/`BRIDGE_ADMISSION_DOMAIN` at :122/:440.

Clippy hardening (own paths, since clippy never reached them): all three
files now carry the sibling audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
(admission previously had no allow line at all). Residual risk: b32 and
admission suites have never executed (compile-blocked in verify-1) and
own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; proof is the parent's verify dispatch.

## Round 38 fix-forward lane B — set fix12b38-id-store-1 (PR #36128)

Verify-1 run 53076363535: all three stems `TEST_RC=101`,
`CLIPPY_RC_id-store=101`. Clippy segment contains only baseline
`id-grants` (6 errors) and `id-core` (45 errors) paths — it failed in
dependencies before reaching any `id-store` test target, so no own-path
clippy errors were observed; own-path hardening below is static.
Test-side fixes only; no production code, no public API change, no
local cargo (rustfmt on the three edited files: clean).

- **default_home_store** (`audit_005026_default_home_store_pass5_proptest.rs`):
  E0382 borrow of moved `hex2` + 2× E0507 move out of `*author`/`*text`.
  `prop_assert_eq!` now compares by reference (`&hex2` vs
  `&hex::encode(..)`, `&q.author` vs `author`, `&q.text` vs `text`);
  no clones, no assertion weakened. Oracles stand as written:
  `put_scoped_hash` returns the hex BLAKE3 of the content and removes
  same-alias superseded hashes in that scope only
  (`pkgs/id/crates/id-store/src/default_home_store.rs:793-800,816-838`);
  `add_qotd` ids are `q-{next_seq}` starting at 1 on a fresh seed
  (`default_home_store.rs:563-570`).
- **login_wire** (`audit_005026_login_wire_pass5_proptest.rs`):
  2× E0599 invented `ChallengePurpose::UpdateBinding`/`RebindAccount`
  - E0369 `LoginRequest: PartialEq` missing. The real variants are
    `LoginAcceptance`, `DeviceEnrolment { device_key, scope }`,
    `PasswordReplacement`
    (`pkgs/id/crates/id-core/src/login_binding.rs:807-821`); the strategy
    now generates all three, with a valid Ed25519 device key and
    non-empty scope so `DeviceEnrolment` survives `from_wire`'s
    `check()` (`login_binding.rs:839-862,1082-1128`). `LoginRequest`
    derives only `Debug, Clone`
    (`pkgs/id/crates/id-store/src/login_authorizer.rs:183-184`), so the
    round-trip oracle is re-encode equality — canonical bytes equal
    means requests equal — exactly production's own oracle at
    `pkgs/id/crates/id-store/src/login_wire.rs:700-702`.
- **tag_index** (`audit_005026_tag_index_pass5_proptest.rs`):
  1× E0507 move of `bare_res[0].value` (`Option<String>`,
  `pkgs/id/crates/id-store/src/tag_index.rs:28-41`) out of an indexed
  `Vec<Entry>`; now compared by reference (`&bare_res[0].value` vs
  `&None`). Bare-tag `None` vs empty-string distinction is the
  `subject_name_value(.., None)` vs `Some("")` contract
  (`tag_index.rs:108-132`).

Clippy hardening (own path, unobserved in verify-1): added the sibling
audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
(cf. `tests/audit_004808_chain_proptest.rs:5`) to all three files.
Residual risk: suites have never executed (compile blocked verify-1);
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 38 fix-forward lane B — set fix12b38-id-sync-3 (PR #36127)

Verify-1 run 53076364083: all three stems `TEST_RC=101` (compile, no test
ran); `CLIPPY_RC_id-sync=101` stopped in dependency `id-grants` (lib) on the
pre-existing baseline (#35382: redundant `test-support` feature name,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623)
before clippy reached any of the three id-sync test files, so own-path
clippy was audited by hand against the crate lint set (pedantic+nursery
warn, `-D warnings`, `pkgs/id/crates/id-sync/Cargo.toml` `[lints.clippy]`;
`too_many_arguments` is crate-allowed there, so the 8-/11-argument test
helpers need no attribute). Test-side fixes only; no production code, no
public API change, no assertion weakened or dropped, no local cargo run.

- **r222 b04 signature suites**
  (`gemini_r222_b04_signature_suites_proptest.rs`): 4× E0382 use of moved
  value (`retired` :160, `wrong_key` :167, `res_unknown` :196,
  `res_bad_len` :217). `SuiteError` derives only `Debug, Clone, PartialEq,
Eq` — not `Copy`
  (`pkgs/id/crates/id-sync/src/federation/slices/b04_signature_suites.rs:239-240`)
  — so the moving `prop_assert_eq!(res, Err(...))` invalidated the following
  `if let Err(err) = res` label/policy assertions (`label(&self)` :266,
  `is_policy_rejection(&self)` :283-288). Fixed by comparing references
  (`prop_assert_eq!(&res, &Err(...))`) and matching `&res`, the established
  sibling form; exact error oracles unchanged. Oracles re-checked against
  production: suite resolution precedes signature work — unknown suite →
  `UnknownSuite` (b04_signature_suites.rs:138-139), known but unlisted →
  `DisallowedSuite` (:140-142), bad signature length → `BadSignatureLength`
  after typed-field extraction (:163-165), wrong key → `InvalidSignature`
  via `verify_strict` (:175-177); only Unknown/Disallowed/Unimplemented are
  policy rejections (:283-288), so InvalidSignature/BadSignatureLength
  correctly assert `!is_policy_rejection()`.
- **r223 registry signals** (`gemini_r223_registry_signals_proptest.rs`):
  1× "there is no argument named `signals`" (:147) — `prop_assert!`
  stringifies its condition into a format string, so the captured
  `format!("{signals:?}")` inside it cannot capture through the macro.
  Hoisted the rendering into `signals_debug` and asserted that; same exact
  oracle (`WorldSignals` derives `Debug`,
  `pkgs/id/crates/id-sync/src/registry_signals.rs:187-188`). Latent masked
  error in the same function: `prop_assert_eq!(signals.clone(), signals)`
  moved `signals` before the `curators` assertions that follow; now binds
  `cloned_signals` and compares references, leaving `signals` live.
  Clippy hardening: `i as u64` cast replaced by zipping `0_u64..` for
  `list_seq`, and the three >100-column lines rewrapped. Oracles re-checked:
  `relisted()` is delisted-then-listed in event order
  (registry_signals.rs:122-133), `current()` is the last event's state
  (:136-138), `span_seconds()` is max−min `issued_at` or 0 (:170-178),
  `latest()` is `links.last()` (:181-183), and empty
  `SignalLists::verified(&[])` succeeds with no curators (:222-255,
  :257-280).
- **r224 wire frame** (`gemini_r224_wire_frame_proptest.rs`): 4× E0382
  (`err` borrow-of-moved :96; `reserved_err` :122, `trail_res` :146,
  `decoded` :179 use of moved value). `FrameError` derives only
  `Debug, Clone, PartialEq, Eq` (+ `Error`) — not `Copy`
  (`pkgs/id/crates/id-sync/src/wire_frame.rs:110-111`) — so each moving
  `prop_assert_eq!` invalidated the following `err.code()` borrow
  (`code(&self)`, wire_frame.rs:145-155). Fixed by comparing references
  (`&err` / `&res` vs `&FrameError::...` / `&Err(...)`) and matching `&res`;
  exact oracles unchanged. One >100-column line rewrapped. Oracles
  re-checked: kind table is exactly 0..=6 (`from_wire`/`wire`,
  wire_frame.rs:62-89), reserved extension type 0 → `ReservedExtension` on
  encode (:196-203), trailing bytes → `Trailing(rest.len())` before the
  major check (:223-237), unsupported major → `UnsupportedMajor` (:234-236),
  duplicate extension → `Malformed` (:257-273), and the code map
  Oversized/OversizedCarrier→OversizedFrame, UnsupportedMajor→
  UnsupportedVersion, UnknownKind→UnknownType, Trailing/ReservedExtension→
  TruncatedFrame (:145-155).

Residual risk: none of the three suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; the hand audit covered the known patterns
(move-then-borrow, format captures, casts, redundant clones — all remaining
clones feed later assertions — constant assertions, line length; no
`unwrap`/`expect`/`panic`). Compile/runtime/clippy proof is the parent's
verify dispatch.

## Round 38 fix-forward lane B — set fix12b38-id-worlds-1 (PR #36129)

Verify-1 run 53076363316: both applied stems `TEST_RC=101` (compile errors,
no test ran), `CLIPPY_RC_id-worlds=101` stopped in dependency `id-grants`
(lib) on the pre-existing baseline (#35382: redundant `test-support` feature
name, `missing_const_for_fn` persist.rs:57,63, `nonminimal_bool`
lib.rs:540,623) — clippy never reached either own test file, so own-path
clippy was audited by hand against the crate lint table
(`pkgs/id/crates/id-worlds/Cargo.toml` `[lints.clippy]`: pedantic+nursery
warn under `-D warnings`, `unwrap_used`/`expect_used`/`panic` deny).
Test-side fixes only; no production or API change, no assertion weakened,
no local cargo run. The third candidate
(`id-worlds-audit-20261222-103213-world-net-records-budget-v1`) failed
git-am during build and is not on the branch; not added.

### instance_pool_edge_proptest

(`pkgs/id/crates/id-worlds/tests/instance_pool_edge_proptest.rs`)

Error class: 3 compile errors. (1) `unknown character escape: '.'` at
:85 — the proptest regex strategy `"id\.journal/v[1-9]"` is not a valid
Rust string literal; made it a raw string `r"id\.journal/v[1-9]"`, same
regex, same generated values. (2-3) `invalid format string: expected '}',
found '.'` at :125/:133 — `prop_assert!` stringifies its condition into a
format string, so struct-pattern braces in
`prop_assert!(matches!(..., Err(GraduationError::WorldIdChanged { .. })))`
(and the `JournalSchemaChanged` twin) fail to parse; each `matches!` is
now bound to a named bool first, then `prop_assert!(bool)`. Assertions
unchanged in strength.

Clippy hardening from the hand audit: dropped the redundant
`BTreeSet<String>` type annotation on `diff_caps_set` (type is fixed by
the `caps` strategy binding; `clippy::redundant_type_annotations` is warn
in this crate) and the then-unused `std::collections::BTreeSet` import.
All remaining `.clone()`s are load-bearing (originals read afterwards);
no `unwrap`/`expect`/`panic`, casts, or constant assertions in the file.

Oracle alignment re-checked against current production (all in
`pkgs/id/crates/id-worlds/src/instance_pool/mod.rs`, unchanged as
authored): `HostingShape::from_str` trims and lowercases before matching
the canonical labels/aliases and rejects anything else (:106-120), so the
label round-trip, padded-uppercase, and `invalid-…` rejection oracles
hold; every shape's `obligations()` sets `allows_custom_encrypted_relay`
and `preserves_world_id_on_graduation` (:68-104);
`verify_graduation_invariants` rejects empty/whitespace `world_id` then
`journal_schema` with `EmptyField`, then drifted world/schema/capabilities
with `WorldIdChanged`/`JournalSchemaChanged`/`CapabilitiesChanged`, and
ignores shape (:193-221) — the generated capability set (≤8 entries of
≤12 chars) can never already contain the 18-char `extra.cap.sentinel`, so
the drift case always drifts; `is_pinned_permanent`/`kind_str` match the
three persistence variants (:247-261); `utilization_permille` returns
1000 when `max_players == 0` (checked first in the test, so the
active==0/max==0 corner agrees), 0 at zero active, 1000 at full (:348-354);
`replica_freshness` echoes the verified sequence verbatim (:337-344);
`is_idle_for_drain` needs zero players, zero spectators, and
`saturating_sub` elapsed ≥ threshold (:359-364), matching the
at-threshold / before-threshold / clock-skew oracles for the generated
ranges (no overflow: activity < 10^6, idle window < 10^5).

### creator_announcements_audit_193025_proptest

(`pkgs/id/crates/id-worlds/tests/creator_announcements_audit_193025_proptest.rs`)

Error class: 3 compile errors. (1) `invalid format string: expected '}',
found 'a'` at :287 — same `prop_assert!(matches!(...))` struct-pattern
hazard as above (`AnnouncementState::Skipped { at_ms, .. }` guard); bound
to `skipped_at_eval` bool first. (2) `E0507: cannot move out of
entry.state` at :206 — `entry` is borrowed from `log.get(&id)` and
`AnnouncementState` is not `Copy`; compare by reference
(`&entry.state` vs `&AnnouncementState::Fired { .. }`), same exact-state
oracle. (3) `E0382: borrow of partially moved value: sink` at :233 —
`prop_assert_eq!(sink.delivered_ids, ...)` moved the `Vec` out of `sink`,
which is borrowed again for the post-delivery no-op evaluation; compare
`&sink.delivered_ids` against `&vec![id.clone()]`, same exact-contents
oracle, no clone of the recorded ids.

Clippy hardening from the hand audit: the second-cancel assertion cloned
`id` for the expected `NotScheduled` while `id` had no later use
(`clippy::redundant_clone` risk under nursery warn); the cancel result is
now bound first and `id` moved into the expectation. All other `.clone()`s
are load-bearing. No `unwrap`/`expect`/`panic` (fallible calls map to
`TestCaseError::fail` or propagate via `?` in the `Result`-returning
boundary tests), no casts, no `to_string()` (`str_to_string` warn).

Oracle alignment re-checked against current production (all in
`pkgs/id/crates/id-worlds/src/creator_announcements.rs`, unchanged as
authored): `Announcement::id` is BLAKE3 over a domain separator + JSON,
lowercase hex, hence 64 chars of `[0-9a-f]` (:144-152); `schedule`
validates bounds, then publication, then returns the existing id without
appending on an identical re-schedule (:538-571), so idempotence and the
second-schedule ordering oracle hold even if the generated second
announcement coincides with the first (`entries` sorts by
`(due_at_ms, id)`, :507-513); `evaluate` fires only `Scheduled` entries
with `due_at_ms <= now_ms`, records `late_by_ms = now - due`, skips
unpublished subjects, and re-offers fired-undelivered entries to the
delivery channel (:605-686), matching the early/fire/retry/no-op and
unpublish-skip sequences; `AnnouncementState::name`/`is_late` give
"fired, delivery pending" and late iff `late_by_ms > ON_TIME_GRACE_MS`
(:376-395, grace constant :79), matching the grace-boundary test;
cancelling a non-scheduled entry yields `NotScheduled` with the state's
`name()` via `transition` (:728-821), and an unknown id yields `Unknown`;
`check_announcement`/`check_world_id` enforce world id 1..=256 bytes,
non-blank message ≤2000 bytes, and `due_at_ms >= scheduled_at_ms`
(:823-855, limits :72-75), matching the exact-limit and validation
oracles; `load` treats a missing file as empty, rejects duplicate JSON
keys via `id_core::json_unique` (:476-479), enforces sequence 1,2,3…
(:480-486), and replays every event through `transition`, which rejects
tampered content-address ids and wrong `late_by_ms` (:728-821) — matching
the corruption-rejection and JSONL replay-equivalence oracles (duplicate
generated items schedule idempotently to one entry/line, so replay
equality still holds).

Residual risk: neither suite has executed yet (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 39 fix-forward lane B — set fix12b39-id-worlds-2 (PR #36442)

Verify-1 run 53114968943: stem
`world_owner_report_audit_235306_proptest` (package id-worlds)
TEST_RC=101 — one compile error, E0382 use of partially moved value
`enriched` at
`pkgs/id/crates/id-worlds/tests/world_owner_report_audit_235306_proptest.rs:277`.
Clippy in the same run stopped at the id-grants baseline (#35382,
untouched); own-path clippy for this test file was not reached.

### world_owner_report_audit_235306_proptest

Error class: 1 compile error (E0382). `prop_assert_eq!` compared
`enriched.members.sessions` by value, partially moving it out of
`enriched`, which is then consumed whole by
`enriched.with_live(None)` two assertions later. Production citation:
`Measured<T>` derives only `Clone, Debug, PartialEq, Eq` — not `Copy` —
at `pkgs/id/crates/id-worlds/src/world_owner_report.rs:365-366`, and
`OwnerReport::with_live` takes `mut self` by value at
`pkgs/id/crates/id-worlds/src/world_owner_report.rs:1030`. Fix
(test side only): compare by reference —
`&enriched.members.sessions` vs `&Measured::Known(sessions)` — same
exact-value oracle, no move. The two sibling by-value `Measured`
comparisons in the same block (`members.active_count`,
`program_runs.count`) are the same partial-move hazard against the
same `with_live(None)` consumption and were likewise switched to
reference comparison; `as_of_unix_ms` (`Option<u64>`, `Copy`) and
`program_runs.scope` (`ProgramRunScope` derives `Copy`,
`world_owner_report.rs:565-567`) stay by value.

Clippy hardening from the hand audit (own-path clippy unobserved, see
above): the first proptest cloned `world_id` into the `ReportRequest`
with no later use (`clippy::redundant_clone` risk under nursery warn);
`world_id` is now moved. All other `.clone()`s are load-bearing
(`world_id` for the header line, `subj`, `base`, `req`). No
`unwrap`/`expect`/`panic` (fallible calls map to
`TestCaseError::fail` or propagate via `?`), no casts, no
`to_string()`.

Oracle alignment re-checked against current production (all in
`pkgs/id/crates/id-worlds/src/world_owner_report.rs`, unchanged):
duplicate `Issued` ids are skipped before any counting
(:849-851), admission stops at `max_participants` setting
`over_limit` (:852-855), subjects/delegated/recent record only on
first admission (:856-875, `recent` capped at `sample_limit` and
reversed newest-first at :898-911), revocation flags only an
already-admitted participant (:878-885) — matching the
count/delegated/host-issued/revoked/subjects/recent-length oracles
and the bounds test's admitted/`complete`/newest-first oracles;
`complete` is `!over_limit && !torn_tail` (:968); an unterminated
final line sets `torn_tail` and stops (:810-814); header refusals are
`MissingHeader`/`WrongWorld`/`UnsupportedJournalVersion` (version
outside `1..=MAX_JOURNAL_VERSION`) at :823-833, a second `Created`
is `Malformed { line }` (:841), and an over-limit line is
`OversizedLine { line }` (:764) — matching the error-mode test;
`timed_since` resets to `None` on an untimed join (:865), yielding
`JoinTimeNotRecorded` for `available_since`/`in_window` (:937-944) —
matching the untimed-join test; `members_section`/`program_runs_section`
(:989-1023) map a live snapshot to `Known(connected)`/`Known(sessions)`/
`Some(as_of)` and `Known(update)` with scope
`ProgramInstanceInProcess`, `complete: false`, and `None` back to the
unavailable defaults `project` installs (:978-985), with `with_live`
touching only those two sections (:1030-1034) — matching the
durable-preservation and cleared-equals-base oracles. No assertions
weakened.

Residual risk: the suite has not executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline; compile/runtime/clippy proof is the
parent's verify dispatch.

## Round 39 fix-forward lane B — set fix12b39-id-worlds-1 (PR #36441)

Verify-1 run 53114914259: all 7 stems `TEST_RC=101` (5 compile errors, 2
runtime failures), `CLIPPY_RC_id-worlds=101` stopped in dependency
`id-grants` (lib) on the pre-existing baseline (#35382, untouched) before
reaching any own test file, so own-path clippy was audited by hand against
the crate lint table (`pkgs/id/crates/id-worlds/Cargo.toml`
`[lints.clippy]`: pedantic+nursery warn under `-D warnings`,
`unwrap_used`/`expect_used`/`panic` deny). Test-side fixes only; no
production or API change, no assertion weakened, no local cargo run.

### creator_endpoint_invariants_20270101_001131_proptest

Error class: 1 compile error, E0382 borrow of moved `valid_author` at
test :43 — `prop_assert_eq!(list.author, valid_author)` moved the `String`
before the uppercase/non-hex rejection checks. Compare by reference
(`&list.author` vs `&valid_author`), same exact-author oracle, no clone.
Oracle alignment: schema versions are both 1
(`pkgs/id/crates/id-worlds/src/creator_endpoint.rs:58,62`);
`OptOutList::new` accepts only 32-byte lower-case hex via `parse_hex::<32>`
(`creator_endpoint.rs:137-146`, exact-length/lowercase enforcement at
`pkgs/id/crates/id-worlds/src/program_bundle.rs:1167-1170`), so short,
uppercase, and non-hex keys reject; `opt_out` dedups and sorts, `opt_in`
retains non-matches, `is_opted_out` is membership
(`creator_endpoint.rs:149-166`); `to_json`/`from_json` round-trip with a
schema-version gate returning `None` on mismatch
(`creator_endpoint.rs:172-188`); `CallerAuth`/`EndpointRole` are
snake_case + `deny_unknown_fields` (`creator_endpoint.rs:69-91`).

### instance_persistence_edge_proptest

Error class: 3 compile errors, unknown character escapes — the host regex
strategy `"[a-z][a-z0-9-]{1,12}\.[a-z]{2,6}"` (test :74, :98) and the
backslash URL `format!("https://{host}\backup")` (test :107) are not valid
Rust string literals; all three are now raw strings, same regex/URL values.
Oracle alignment (all in
`pkgs/id/crates/id-worlds/src/instance_persistence/mod.rs`):
`policy_durability_ownership_scope` maps Ephemeral to `WorldSession` and
AutoSaved/PinnedPermanent to `LocalOwner` (:55-63), and
`assert_policy_ownership_invariant` holds for every default policy
(:72-106); `policy_to_pool_class` floors the AutoSaved interval at 1s and
synthesizes `permanent:{instance_id}` with no lease for PinnedPermanent
(:111-130), inverse to `pool_class_to_default_policy`'s
`max(1).saturating_mul(1000)` interval (:135-171), so kind/pinned/interval
round-trips hold including interval 0; `validate_hosted_backup_url` trims
whitespace and trailing slashes, accepts https and loopback-only http
(localhost/127.0.0.1/[::1]), and rejects credentials, query, fragment,
backslash, empty, and non-http(s) schemes (:482-542).

### sandbox_edge_proptest

Error class: 1 compile error, E0432 unresolved import
`id_worlds::sandbox` — the module is gated behind the `sandbox-exec`
feature (`pkgs/id/crates/id-worlds/src/lib.rs:190-191`, feature defined at
`pkgs/id/crates/id-worlds/Cargo.toml:42-47`), which the verify command
does not enable. Added the sibling-suite gate
`#![cfg(feature = "sandbox-exec")]` + `#![allow(missing_docs)]` (cf.
`tests/sandbox_proptest.rs:3-4`); the suite still runs in full wherever
the feature is enabled, and compiles empty under default features like
every other sandbox suite. Oracle alignment (all in
`pkgs/id/crates/id-worlds/src/sandbox.rs`): `GuestCall::ALL` is the 8
variants in metrics order with unique lowercase names (:110-161) and
serde round-trips by variant name; `CallMetrics::default`/`CallStats`
are all-zero and `get`/`iter` report `ALL` order (:175-207);
`RuntimeProfile::default` is `LegacyV1`, ids are
legacy-v1/pooled-hub-v1/strict-v1, and only `StrictV1` carries
`StrictPins { nan_canonicalization: true, relaxed_simd: false,
memory_init_cow: false, wasm_threads: false }` (:250-300).

### world_native_graph_pages_edge_proptest

Error class: runtime failure (2 passed, 1 failed) —
`snapshot_pin_valid_queries_are_deterministic_and_reject_duplicates_or_over_budget`
asserted `snap_a.reference().starts_with("sha256:")` at test :76, minimal
input `kind_idx=0, term="_", items=[]`. Oracle error, not production:
`Snapshot::pin` sets `reference: cid(&encoded)`
(`pkgs/id/crates/id-worlds/src/world_native/graph_pages.rs:31-66`), and
`cid` is the raw BLAKE3 content ID
`content/raw-blake3-256.<64 lower-hex>`
(`pkgs/id/crates/id-core/src/portable_graph.rs:33,59-61`), never a
`sha256:` prefix. Replaced the prefix check with the stronger canonical
form check `digest(reference).is_ok()` (`portable_graph.rs:64-70`:
exact prefix + 64 lower-hex). Remaining oracles re-checked: pin rejects
control bytes / >512-byte queries / missing colon / unknown kind /
blank names-search term / non-digest links term, duplicates, and
over-budget projections (`graph_pages.rs:31-58`); `Session::open`
enforces token/build-sha/visibility/reference match, max_page 1..=250,
effects 1..=256, and replay-receipt equality, and a clean `finish`
yields the empty journal (`graph_pages.rs:161-173,188-229,364-373`).
Clippy hardening: `valid_limits` is now `const fn`
(`missing_const_for_fn`).

### world_native_graph_reads_scalar_edge_proptest

Error class: 1 compile error, E0716 temporary dropped while borrowed at
test :128 — `Some(cid(&payload).as_str())` borrowed a temporary `String`
inside `prop_assert_eq!`. Bound `expected_ref = cid(&payload)` first,
same exact-ref oracle. Clippy hardening: `valid_limits` is now
`const fn`; the oversize test's fetch closure now moves `payload`
instead of cloning it (counter captured by explicit reference).
Oracle alignment (all in
`pkgs/id/crates/id-worlds/src/world_native/graph_reads/scalar.rs`):
`read` delivers `ok:true` with `value.ref` = pinned content cid and
records exact bandwidth, observing one pull (:182-224); the event shape
is `{"cap":"result","id":…,"ok":…,"value":…}` (:112-145);
`Ok(None)`/hash-mismatch/transport-error journal as replayable
`not_found`/`bad_content`/`unavailable` with bandwidth 0/payload/payload
(:203-217); over-output-limit size refuses as `result_too_large`
without invoking fetch (:196-202); inactive grant or malformed
build_sha256 abort in `Binding::checked` (:31-47); `Journal::reference`
is deterministic and `replay` reproduces the exact event bytes
(:99-110,148-174).

### world_session_preflight_edge_proptest

Error class: 6 compile errors, E0308 — `manifest_digest_hex()` returns
`&str` (`pkgs/id/crates/id-caps/src/session_synth/manifest.rs:472-474`)
but the tuple type declared `String`; all six sites now `.to_owned()`
(`str_to_string` is warn in this crate). One >100-col line rewrapped.
Oracle alignment: `WorldService::preflight_manifest` builds the manifest
from live caps/policy/module state for the given world_id
(`pkgs/id/crates/id-worlds/src/world_session/preflight/mod.rs:56-138`),
so same-id calls are deterministic and distinct ids give distinct
digests (world_id is in the canonical body,
`manifest.rs:400-401`); the digest is 64-char lower hex and `etag()` is
the quoted digest (`manifest.rs:471-474,886-888`);
`from_canonical_json` strictly parses and validates
(`manifest.rs:866-883`), so the serde round-trip preserves digest/etag;
the schema contains no `"seed"` key (`manifest.rs:255`) and the admin
secret is never embedded in the manifest.

### world_telnet_invariants_20270101_001131_proptest

Error class: runtime failure (2 passed, 1 failed) —
`parse_iac_stream_handles_naws_ttype_and_escaped_iac` asserted
`state.height == height` at test :74, minimal input `width=1,
height=101` giving left 100. Oracle error, not production: NAWS
handling clamps width to 240 and height to 100
(`pkgs/id/crates/id-worlds/src/world_telnet.rs:204-215`). The oracle now
asserts the exact clamped values `width.min(240)` / `height.min(100)`,
keeping the generated ranges (width ≤500, height ≤200) so the clamp
stays exercised. Remaining oracles re-checked: `check_peer` permits
loopback or overlay-opt-in only (`world_telnet.rs:61-69`);
`parse_iac_stream` extracts NAWS/TTYPE (trimmed, control-filtered,
non-empty) and unescapes `IAC IAC` without leaking subnegotiation bytes
(`world_telnet.rs:200-238`); greetings match line/full mode exactly and
line-mode `format_telnet_view` emits no ESC (`world_telnet.rs:97-105,303`).
One >100-col line rewrapped.

Residual risk: the five compile-blocked suites have not executed yet and
own-path clippy remains unobserved until a verify run gets past the
id-grants baseline (#35382); compile/runtime/clippy proof is the
parent's verify dispatch. The sandbox suite compiles empty under the
verify command's default features (feature-gated, as with all sibling
sandbox suites); its assertions run only under `sandbox-exec`.

## Round 39 fix-forward lane B — set fix12b39-id-store-1 (PR #36439)

Verify-1 run 53114810487: all 6 stems `TEST_RC=101` (compile errors only;
no stem executed); clippy own-paths empty (only id-core/id-grants baseline
#35382, untouched). All fixes test-side only; no assertion weakened.

### audit_014351_blob_object_store_pass5_proptest

4 errors: `invalid format string` at :227 (`prop_assert!(matches!(...,
Err(BlobPinned { .. })))` — struct-pattern braces read as format string) and
`no argument named err` at :232/:243/:256 (`prop_assert!(expr.map_err(|err|
... format!("{err}"))?)` — the `?`-inside-`prop_assert!` capture hazard).
Fix: bind `delete_pinned` / `unpinned` / `payload_after_a` /
`payload_after_b` bools first, then `prop_assert!(bool)`. Production:
`BlobPinned` variant `pkgs/id/crates/id-store/src/blob_object_store.rs:148-155`,
`pin_content` reason validation (blank/>256/`migration:` →
`InvalidPinReason`) :500-514, `unpin_content -> Result<bool>` :529-554,
`has_payload -> Result<bool>` :652, `delete_unpinned_blob` pinned-refusal +
shared-payload preservation + exact reclaimed bytes :734-812.

### audit_014351_fork_recovery_pass5_proptest

1 error: E0382 borrow of partially moved `rec` at :119 —
`prop_assert_eq!(rec.reenrolment, Some(...))` moved the `Option<Reenrolment>`
field (not `Copy`), then `rec.chain_state()` borrowed `rec`. Fix: compare
`&rec.reenrolment` vs `&Some(...)`, same exact oracle. Production:
`reenrolment: Option<Reenrolment>` `pkgs/id/crates/id-store/src/fork_recovery.rs:166`,
`chain_state()` :183-188, `event_decision` freeze oracle (`seq <= fork_seq`
applies) :86-98, `record_reenrolment` verdict order
AlreadyRecovered → NotRemoved → ForkedKey :210-228,
`#[serde(deny_unknown_fields)]` on `ForkProof` :36 and `ForkRecovery` :155.

### audit_014351_sidecar_snapshot_pass5_proptest

2 errors: `invalid format string: expected '}', found 'f'` at :258/:263 —
same struct-pattern hazard (`SidecarError::Field { field: "...", .. }`
inside `prop_assert!(matches!(...))`). Fix: bind `empty_ns_rejected` /
`oversized_scope_rejected` bools first. Production:
`SidecarBodyV1::to_value` checks `namespace_id` then `tenant_scope` via
`check_label` `pkgs/id/crates/id-store/src/sidecar_snapshot.rs:503-507`,
`check_label` empty/>`MAX_LABEL_BYTES` (256, :62) → `Field { field, .. }`
:227-243; `advance` CAS verdict order StaleHead → SubjectMismatch →
ScopeMismatch → GenerationMismatch → ParentMismatch :878-921;
`snapshot_file_name` = `HEAD_FILE_NAME` + `.` + 64 hex :58-73;
`verify` payload-digest then signature (`BadSignature`) :728-749.

### audit_025551_instance_persistence_pass5_proptest

6 errors: E0061 `put_autosave` takes 8 args, 7 supplied (:56/:61/:64/:98),
plus `invalid format string` at :157/:184 (struct patterns
`PinnedPermanent { .. }` / `Ephemeral { .. }` inside `prop_assert!`).
Fix: pass `expected_seq: None` at all four call sites (auto-seq:
`None => latest_seq + 1`, preserving the authored monotonic-write oracle)
and bind `promoted_pinned` / `demoted_ephemeral` bools first. Production:
`put_autosave(..., expected_seq: Option<u64>)`
`pkgs/id/crates/id-store/src/instance_persistence/store.rs:536-546`,
stale-epoch fencing :558-565, `None` seq assignment :575-587,
`transition_policy` :457-507, `policy_history` :521-527,
`export_snapshot`/`import_snapshot` :1023-1087.

### audit_025551_name_candidates_pass5_proptest

1 error: E0382 borrow of moved `comps` at :54 —
`prop_assert_eq!(exact.comparison_key(), comps)` moved `comps`, then
`comps.iter()` built the upper-cased variant. Fix: compare against
`comps.clone()` (load-bearing; `comps` is used immediately after), same
exact-key oracle. Production: `NamePath::new` non-empty/no-control
validation + spelling preservation
`pkgs/id/crates/id-store/src/name_candidates.rs:54-75`, `components()`
:78-80, `comparison_key()` Exact = clone / NfkcCaseFold = folded :90-98,
`NameCandidate::sign` label bounds (`MAX_LABEL_BYTES` :22, checked :158-171),
`query` authorized-signer filter + candidate-id ordering :275-300.

### audit_025551_numeric_registry_pass5_proptest

2 errors: E0599 no `BigInt::from_u128` at :82/:83. Fix: build the authored
`1..=u128::MAX` magnitude via
`BigInt::from_be_magnitude(false, &nonzero_mag.to_be_bytes())` (leading
zero bytes ignored), cloned for the integer and borrowed for the decimal —
full authored range preserved, no narrowing. Production: `BigInt`
constructors `from_i128`/`from_i64`/`from_u64`/`from_be_magnitude`
`pkgs/id/crates/id-core/src/numeric_value.rs:122-152` (no `from_u128`
exists); `admit` kind-check before budget
`pkgs/id/crates/id-store/src/numeric_registry.rs:159-167`, `ALL_KINDS`
mask :24-26, `ordered()` policy :46-54; zero-byte budget rejects any
non-zero magnitude via `check_budget`
`pkgs/id/crates/id-core/src/numeric_order.rs:100-118`.

Residual risk: no stem has executed yet (compile-blocked at verify-1) and
own-path clippy is unobserved until a verify run clears the baseline;
runtime/clippy proof is the parent's verify dispatch. Oracles were
re-checked against the production citations above while fixing.

## Round 39 fix round 2 — set fix12b39-id-store-1 (PR #36439)

Verify-2 run 53120381645: 5/6 stems green; red stem
`audit_025551_instance_persistence_pass5_proptest` `TEST_RC=101`, single
compile error E0382 borrow of moved `inst_id` (test :53 → :56). Clippy
stopped on the id-grants baseline (#35382, untouched) before reaching this
file, so own-path clippy was audited by hand. Test-side fix only; no
production change, no assertion weakened, no local cargo run.

Root cause: `prop_assert_eq!(created.instance_id, inst_id)` moved the
non-`Copy` `String` `inst_id`, which the following stale-epoch
`put_autosave(&inst_id, ...)` then borrowed. Fix: compare by reference,
`prop_assert_eq!(&created.instance_id, &inst_id)` — same exact oracle, no
clone, `inst_id` stays live for the autosave/latest assertions.
Production: `InstanceRecord.instance_id: String`
`pkgs/id/crates/id-store/src/instance_persistence/store.rs:50-52`;
`create_instance` stores `instance_id.clone()` in the returned record and
keys the row by the original (store.rs:318-368, record built :345-355), so
the created record's id is exactly the presented id;
`put_autosave(&self, instance_id: &str, ...)` borrows the id
(store.rs:536-546) and fences `write_lease_epoch < inst.write_lease_epoch`
with `StaleWriteEpoch` (store.rs:558-565), matching the stale-write oracle
the move had masked.

Latent/clippy hand audit of the whole file (pedantic+nursery warn,
`-D warnings`, crates/id-store/Cargo.toml `[lints.clippy]`): rustc reported
only the one error and type-checked the rest; remaining moves are last
uses (`p2` into `Some(p2)`, `payload`, `snap`, `reason_pin`), `actor:
[u8; 32]` is `Copy`, no struct-pattern `prop_assert!` format hazard
remains (round-39 bool bindings), no `unwrap`/`expect`/`panic`, casts, or

> 100-col lines. Hardening while here: `ephemeral_policy` and `permanent_policy` are now
> `const fn` (pure variant construction; nursery `missing_const_for_fn`,
> the lint firing in the id-grants baseline; const-fn moving a `String`
> has in-tree precedent, e.g. `pkgs/id/crates/id-store/src/tags.rs:76`
> `pub const fn from_string(s: String)`).

Residual risk: this stem has still never executed (compile-blocked at
verify-1 and verify-2) and own-path clippy remains unobserved until a
verify run clears the id-grants baseline; runtime/clippy proof is the
parent's verify dispatch.

## Round 39 fix round 3 — set fix12b39-id-store-1 (PR #36439)

Verify-3 run 53128402377: 5/6 stems green; red stem
`audit_025551_instance_persistence_pass5_proptest` `TEST_RC=101` on its
first execution (compile fixed in round 2). All 3 tests failed in
`create_instance` with `invalid field ...: invalid identifier` —
minimal inputs `app_id = ".."`, `world_id = ".."`, `inst_id = ".."`.
Clippy own-paths empty (id-grants baseline #35382 untouched).
Test-side fix only; no production change, no assertion weakened,
no local cargo run.

Root cause: generator/oracle error, not production. `arb_id()` drew
from `"[a-z0-9._-]{1,24}"`, which includes `"."` and strings containing
`".."`, but production `validate_identifier`
(`pkgs/id/crates/id-core/src/game_persistence.rs:159-171`) requires
`1..=MAX_IDENTIFIER_BYTES` (128, :21), ASCII `[A-Za-z0-9._:-]`, not
`"."`, and no `".."` substring; its own unit test pins `"."`/`".."`/
`"a..b"` as rejects (:1362-1390). `create_instance` validates all
three ids up front
(`pkgs/id/crates/id-store/src/instance_persistence/store.rs:330-332`),
so any such draw failed before the asserted behaviour ran. Fix:
`arb_id()` now `prop_filter`s exactly `id != "." && !id.contains("..")`
— every other string over the authored alphabet/length already
satisfies production validation, so the valid-input domain is
preserved in full (including `"-"`, dotted ids without `".."`,, and
single characters, all production-valid per :159-171).

Latent same-class hardening while here: `actor in any::<[u8; 32]>()`
could draw the all-zero key, which production rejects —
`PinnedPermanent` validation requires non-zero `pinned_by`
(`game_persistence.rs:364-372`) and `PolicyTransitionRecord::new`
requires non-zero `actor` (:432-434), both exercised by the snapshot
and policy tests. New `arb_actor()` filters exactly the zero key.
The `reason_pin`/`reason_demote` draws from `arb_id()` remain valid
audit reasons under `validate_reason` (:174-182: non-empty after
trim, <=256 bytes, control-free — the filtered alphabet guarantees
all three).

Residual risk: own-path clippy remains as observed in verify-3
(empty); runtime proof beyond the generator fix is the parent's
verify dispatch. Remaining oracles (stale-epoch fencing, snapshot
round-trip, demotion gating/history) were re-checked against
production in round 39 / fix round 2 and are unchanged.

## Round 39 fix-forward lane B — set fix12b39-id-store-2 (PR #36440)

Verify-1 run 53114859462: all 13 stems `TEST_RC=101` (12 compile-blocked,
identity compiled and failed 2 of 7 at runtime), `CLIPPY_RC_id-store=101`
stopped in dependency `id-grants` (lib) on the pre-existing baseline
(#35382: redundant `test-support` feature name, `missing_const_for_fn`,
`nonminimal_bool`) — clippy never reached the 12 own test files, so
own-path clippy was audited by hand against the crate lint table
(`pkgs/id/crates/id-store/Cargo.toml` `[lints.clippy]`: pedantic+nursery
warn under `-D warnings`, `unwrap_used`/`expect_used`/`panic` deny,
`unused_qualifications` warn). Test-side fixes only; no production or API
change, no assertion weakened, no local cargo run (CI-first). The common
compile class: `prop_assert!` stringifies its condition into a format
string, so struct-pattern braces (and format captures / closure braces)
inside the condition fail to parse; each such `matches!` (or expression)
is now bound to a named bool first, then `prop_assert!(bool)`, assertions
unchanged in strength. Compile/runtime/clippy proof is the parent's
verify dispatch.

### audit_034222_port_adapter_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_034222_port_adapter_pass5_proptest.rs`)

2 format-string errors (`PortError::Conditional { .. }`,
`PortError::UnenforceableWritePolicy { .. }` inside `prop_assert!`);
bound to bools first. Oracle re-checked: `required_capability` maps
SingleRecord/SingleNamespace/WholeDatabase to
None/`TXN_MULTI_RECORD`/`TXN_WHOLE_DATABASE`
(`pkgs/id/crates/id-store/src/port_adapter.rs:75`); `declares_scope` /
`check_commit` refuse an unmet conditional scope with `Conditional`
naming the required capability (`port_adapter.rs:224`,
`port_adapter.rs:236`); `with_enforced_write_policies` deduplicates on
insert (`port_adapter.rs:163`) and `check_write_policy` refuses only
local adapters that have not declared the policy
(`port_adapter.rs:196`), so hosted turso never refuses locally;
`resolve_outcome` is identity for definitive redb and readback-gated for
turso (`port_adapter.rs:264`); profile declarations at
`port_adapter.rs:295` (redb) and `port_adapter.rs:329` (turso).

### audit_034222_session_replay_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_034222_session_replay_pass5_proptest.rs`)

1 format-string error (`ReplayError::Fork { segment_seq: 1, .. }`);
bound to a bool first. Oracle: `replay_session` deduplicates an exact
duplicate event, rejects a second distinct checkpoint for one segment
as `Fork`, and walks segments in seq order checking header, signer,
gap, prev-link, and start-not-before-previous-end, summing frames and
collecting audit blobs in segment order
(`pkgs/id/crates/id-store/src/session_replay.rs:144`); the generated
chain starts at `started_ms`, links each segment to the previous event
id, and never overlaps, so permutation+duplicate invariance and the
Gap/BrokenLink/SignerChanged/OutOfOrder oracles hold as authored.

### audit_034222_vfs_manifest_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_034222_vfs_manifest_pass5_proptest.rs`)

5 errors: 2 format-string (`ManifestError::Field { field: "epoch", .. }`,
bound to bools), `ProjectionSummary` has no `row_count` (field is
`rows: usize`, `pkgs/id/crates/id-store/src/vfs_rows.rs:692` — strategies
changed to `usize`, field renamed), and `Manifest` has no `manifest_id`
(the id field is `id`, `pkgs/id/crates/id-store/src/vfs_manifest.rs:625`;
`PreviousManifest.manifest_id` takes `m0.id.clone()`, matching
`verify_chain`'s `previous.manifest_id != before.id` check at
`vfs_manifest.rs:789`). Oracle: `EpochKey::to_text` is 20-digit
generation, rank, 20-digit sequence (43 chars, lexicographic = fold
order) and `parse` rejects rank 2 and truncated text with
`Field { field: "epoch", .. }` (`vfs_manifest.rs:87`,
`vfs_manifest.rs:99`); `path_segment` percent-encodes `/`
(`vfs_manifest.rs:167`) and both manifest and snapshot-object keys sit
under `manifests_prefix` (`vfs_manifest.rs:198`,
`vfs_manifest.rs:204`, `vfs_manifest.rs:216`); `Manifest::read` refuses
non-canonical (trailing-space) bytes before signature/order checks
(`vfs_manifest.rs:644`) and `verify_chain` accepts the genesis +
previous-linked pair (`vfs_manifest.rs:759`).

### audit_043602_lens_catalog_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_043602_lens_catalog_pass5_proptest.rs`)

3 errors + 1 warning: `RenameError`/`SchemaPlanError` have no `Display`
(only `Debug`, `pkgs/id/crates/id-core/src/schema_lens.rs:18`,
`schema_lens.rs:451`) — error messages now use `{err:?}`;
`Result<LensGraph, CatalogError>` has no `PartialEq` — the tampered
`load_graph` assertion compares `.err()` against
`Some(CatalogError::BackendMismatch)` (same exact-error oracle);
`std::future::Future` was an unnecessary qualification (warning) —
bare `Future`. Clippy hardening: `f1`/`f3`/`payload_val` clones that
were last uses are now moves (one `payload_val.clone()` remains, it is
read twice). Oracle: `publish` admits on a clone before writing, so a
refused self-loop/reverse/conflicting publish stores no blob, and an
identical re-publish is idempotent
(`pkgs/id/crates/id-store/src/lens_catalog.rs:136`); `encode` is
BTreeMap-order canonical (`lens_catalog.rs:169`); `decode` refuses a
wrong version as `Malformed("version")` and unsorted entries as
`Malformed("not canonical")` (`lens_catalog.rs:196`); `load_graph`
reports `Missing` for an absent blob and `BackendMismatch` when read
bytes do not hash to the recorded blob (`lens_catalog.rs:257`).

### audit_043602_note_checkpoints_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_043602_note_checkpoints_pass5_proptest.rs`)

6 format-string errors (struct patterns `ExplicitMergeRequired`,
`NotConcurrent` ×2, `NotAuthorized` ×3 inside `prop_assert!`); bound to
bools first. Clippy hardening: `e.to_string()` → `format!("{e}")` (×4).
Oracle: `checkpoint_on_heads` refuses multi-head notes with
`ExplicitMergeRequired` and unknown notes with `UnknownNote`
(`pkgs/id/crates/id-store/src/note_checkpoints.rs:763`); `merge`
refuses fewer than two heads with `NotConcurrent`
(`note_checkpoints.rs:788`), as does `merge_checked` before its
authorization check, so an unknown note merges to
`NotConcurrent { heads: [] }` (`note_checkpoints.rs:694`);
`checkpoint_on_heads_checked` authorizes appends at Write+
(`note_checkpoints.rs:667`, `note_checkpoints.rs:555`) and `set_access`
requires Admin, refusing a mere writer with `NotAuthorized`
(`note_checkpoints.rs:589`); a create with no policy records none and
reads Public (`note_checkpoints.rs:412`, `note_checkpoints.rs:484`),
while `create_with_access` records the scoped policy as an event that
survives `from_events` rebuild (`note_checkpoints.rs:444`,
`note_checkpoints.rs:224`, `note_checkpoints.rs:511`); group-grant
roles resolve through `effective_role` (`note_checkpoints.rs:535`).

### audit_043602_tags_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_043602_tags_pass5_proptest.rs`)

6 errors: unknown escape `\-` in the text strategy (hyphen moved to the
end of the character class, same generated alphabet), 3 format-string
struct patterns (`EmptyQuotedComponent` ×2, `UnterminatedQuote`; bound
to bools), and 2 format-capture/closure-brace hazards inside
`prop_assert!` (`is_internal_tag(&format!(".{key}"))` and the archive-tag
`any` closure) — the dotted key, archive key, and expected link are now
bound first (also dropping a per-call `hash_hex.clone()`). Oracle:
`TagValue::display_truncated` cuts at a char boundary and appends `...`
only when over `max` (`pkgs/id/crates/id-store/src/tags.rs:111`), and
binary values display as `<binary N bytes>` (`tags.rs:142`);
`parse_search_query` splits on any whitespace (NBSP included) and
parses `key:val`, `key:`, `:val`, bare, and quoted-literal terms,
refusing empty quoted components/literals and unterminated quotes
(`tags.rs:1596`, error shapes `tags.rs:1542`); `is_internal_tag` is a
leading-dot check (`tags.rs:1920`); `set_created` is set-once,
`set_modified` replaces, `add_archive_tag` writes
`archive.{reason}` with a hash link, and `transfer_tags` renames the
subject in place (`tags.rs:1960`, `tags.rs:1972`, `tags.rs:1990`,
`tags.rs:1981`).

### audit_054011_setup_journal_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_054011_setup_journal_pass5_proptest.rs`)

1 error: `GenesisArtefacts` is private to `setup_ceremony`'s imports —
it is defined in `id_core::setup_statement`
(`pkgs/id/crates/id-core/src/setup_statement.rs:463`); the import now
takes it from there (`GenesisPublisher` stays in `setup_ceremony`).
Hardening: disk/record byte comparison and both directory counts no
longer collapse errors to `None`/`0` via `.ok()`/`unwrap_or(0)` — a
failed read after a successful publish now fails the case. Oracle:
`DirGenesisPublisher::publish` verifies, writes
`<hex identity>.genesis` by hard link, is idempotent for the identical
record, and refuses a different genesis for the same identity without
clobbering (`pkgs/id/crates/id-store/src/setup_journal.rs:159`);
`published` re-verifies what it reads and reports absence as
`Ok(None)` (`setup_journal.rs:152`); `record_path`/`dir` at
`setup_journal.rs:58`/`setup_journal.rs:53`, extension constant
`setup_journal.rs:38`. The generated artefacts mirror the production
unit-test construction (`GenesisArtefacts::sign`, CustodyVariant::B,
day-granular `AdvisoryDay`, `setup_statement.rs:474`).

### audit_054011_turso_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_054011_turso_pass5_proptest.rs`)

4 format-string errors (`TursoError::WrongKind { .. }` ×4); bound to
bools first. Hardening: the generated token is prefixed `tok-` so it
can never occur as a substring of either debug URL (neither contains a
hyphen), closing a coincidental-substring false failure in the
redaction oracle. Oracle: `HttpTransport::new`/`with_limits` accept
`https`/`libsql` and loopback `http`, refuse plaintext-remote and other
schemes with `Transport`, and `Debug` redacts the token
(`pkgs/id/crates/id-store/src/turso.rs:503`, `turso.rs:482`);
`Connection` begin/commit/rollback enforce transaction state with
`Transaction` errors and refuse use after `close` with `Closed`
(`turso.rs:784`, `turso.rs:800`, `turso.rs:814`, `turso.rs:830`);
`TenantStore::open` checks the `tenant_meta` format row
(`turso.rs:861`, format constant `turso.rs:59`); table-kind checks
refuse unknown tables and single/multi mismatches before any statement
(`turso.rs:948`, `turso.rs:1013`, catalog `turso.rs:112` — `events`
Single, `groups` Multi).

### audit_063348_media_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_063348_media_pass5_proptest.rs`)

2 format-string errors (`MediaError::Size { .. }`,
`MediaError::Oversize { .. }`); bound to bools first. Hardening:
`prop_assert!(false, ..)` guards became explicit
`Err(TestCaseError::fail(..))` returns, and the size oracle's
`unwrap_or(0)` became `unwrap_or(u64::MAX)` so a conversion failure
cannot masquerade as size 0. Oracle: `MediaRef::check` refuses oversize
first, then sort-prefix/dimension/duration inconsistencies as
`BadArgs` (`pkgs/id/crates/id-store/src/media.rs:206`);
`verify_content` checks length (`Size`) before hash (`Hash`)
(`media.rs:263`); `MediaStream::with_ceiling` only tightens below
`MAX_MEDIA_BYTES` (`media.rs:417`), `push_frame` refuses over-frame
(`FrameTooLarge`), then ceiling, then zero credit (`Backpressure`)
(`media.rs:463`), and a second end is `AlreadyEnded` for both
`finish_artifact` and `finish_discarded` (`media.rs:520`,
`media.rs:544`); `gc_eligible` is `now >= zero_since + GC_GRACE_MS`
(`media.rs:324`); kind predicates are exact matches (`media.rs:153`,
`media.rs:160`).

### audit_063348_name_lens_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_063348_name_lens_pass5_proptest.rs`)

2 errors: `PresenceEvidence::StoredUnverified` was missing its
`observed_at` and `location` fields (now supplied; subject digest is
the candidate's own digest) and `NameLensError::UnknownGroup` is a unit
variant, not a tuple variant
(`pkgs/id/crates/id-store/src/name_lens.rs:151`,
`name_lens.rs:427`). Hardening: `prop_assert!(false, ..)` guards became
explicit failures. Oracle: `project` verifies every candidate, scores
LocalOverrides by local-signer membership, TotalPopularity and
InteractionCohort by saturating interaction sums (cohort-filtered for
the latter), StandingCohort by accepted-issuer membership, and
AuthorityGroup by declared curation rank for curated candidates only,
refusing an unregistered group with `UnknownGroup`; entries sort score
desc, signer asc, digest asc (`name_lens.rs:495`);
`StoredUnverified` never `proves_present` (`name_lens.rs:191`);
`GroupCuration::sign`/`verify`/`canonical_bytes` at `name_lens.rs:298`,
`name_lens.rs:329`, `name_lens.rs:375`.

### audit_063348_shared_blob_reachability_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_063348_shared_blob_reachability_pass5_proptest.rs`)

3 format-string errors (`GraceTooShort { .. }`, `SweepPlan::Ready { .. }`,
`StaleReport { .. }`); bound to bools first; the `prop_assert!(false)`
guard became an explicit failure. Oracle: `ReachabilityLedger::new`
refuses grace below `MIN_GRACE_SECS` (`pkgs/id/crates/id-store/src/shared_blob_reachability.rs:124`,
constant `shared_blob_reachability.rs:36`); `report` refuses unknown
namespaces and heads older than held, allows same-head replacement
(`shared_blob_reachability.rs:154`); `holders`/`is_reachable` read the
last reports (`shared_blob_reachability.rs:184`,
`shared_blob_reachability.rs:194`); `sweep` is `Incomplete` (missing
namespaces in sorted order) until every namespace reports, then starts
the grace clock on first unreachable sighting, clears it on
resurrection, and collects only at `now - since >= grace`
(`shared_blob_reachability.rs:203`); `tier2_key` is lowercase hex and
`verify_read` is BLAKE3 equality (`shared_blob_reachability.rs:242`,
`shared_blob_reachability.rs:248`).

### audit_grant_store_20270101_023238_proptest

(`pkgs/id/crates/id-store/tests/audit_grant_store_20270101_023238_proptest.rs`)

1 compile error: `Decision::Allow` is a tuple variant carrying the
allowing `GrantId` (`pkgs/id/crates/id-grants/src/lib.rs:408`). The
expected decision now names the exact grant: `authorize` returns the
lowest-id covering grant (`id-grants/src/lib.rs:597`), and `"child"`
sorts before `"once"`, so a live child wins, then an unconsumed
snapshot grant, else `Deny` — stronger than the authored
allow/deny oracle. Runtime trap found by audit and fixed test-side:
the round-trip generated `snapshot_once && may_delegate`, which
`Grant::validate` refuses (a snapshot-once grant may not delegate,
`id-grants/src/lib.rs:300`), so `insert_root` would have failed those
cases; the case now assumes `!snapshot_once || !may_delegate`. Oracle:
`GrantStore::save`/`update` refuse a foreign root with `ForeignRoot`
and leave the stored row unchanged, a refused `update` rolls back
(`pkgs/id/crates/id-store/src/grant_store.rs:166`,
`grant_store.rs:181`); `owners` returns identity keys in table (sorted)
order (`grant_store.rs:208`); delegation attenuation, revocation,
snapshot consumption, and `is_live` at `id-grants/src/lib.rs:344`,
`id-grants/src/lib.rs:478`, `id-grants/src/lib.rs:490`,
`id-grants/src/lib.rs:580`, all surviving reopen through the snapshot
round-trip.

### audit_identity_20270101_015644_proptest

(`pkgs/id/crates/id-store/tests/audit_identity_20270101_015644_proptest.rs`)

Compiled; 2 runtime failures, both `chain::sign failed: sequence N
needs a backlink` — the helper signed every sequence with
`backlink: None`, but `sign` requires a backlink for `seq > 0` and
refuses one at `seq == 0` (`pkgs/id/crates/id-store/src/chain.rs:586`).
The helper now supplies a fixed dummy backlink hash exactly when
`seq > 0` (signing checks presence only; the header carries it).
Oracle otherwise as authored and partly proven by the 5 passing tests:
`is_identity_kind` is exact equality with `IDENTITY_KIND`
(`pkgs/id/crates/id-store/src/identity.rs:31`,
`identity.rs:35`); `IdentityEvent::from_event` extracts iff the kind
matches (`identity.rs:53`); `resolve_subject` prefers the author's
lowest-seq identity event, else their lowest-seq event, ignoring
foreign authors — order-invariant for distinct seqs
(`identity.rs:91`); `pseudonym`/`display_identity`/`age_lower_bound_ms`
at `identity.rs:126`, `identity.rs:138`, `identity.rs:150`.

Residual risk: 12 of 13 suites have not executed yet (compile blocked
verify-1; identity's 2 failures are addressed above) and own-path
clippy remains unobserved until a verify run gets past the id-grants
baseline; the hand audit covered the known patterns (format captures,
move-then-borrow, redundant clones — all remaining clones feed later
assertions — constant assertions, `to_string`, unnecessary
qualifications; no `unwrap`/`expect`/`panic`). Compile/runtime/clippy
proof is the parent's verify dispatch.

## Round 39 fix round 2 — set fix12b39-id-store-2 (PR #36440)

Verify-2 run 53122345560: 11/13 stems green; red stems
`audit_054011_setup_journal_pass5_proptest` and
`audit_054011_turso_pass5_proptest`, both `TEST_RC=101`.
`CLIPPY_RC_id-store=101` again stopped in dependency `id-grants` (lib)
on the pre-existing baseline (#35382), untouched here; clippy never
reached the own test files, and the setup_journal compile error below
is also the own-path clippy blocker for that file. Test-side fixes
only; no production change, no assertion weakened, no local cargo run
(CI-first).

### audit_054011_setup_journal_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_054011_setup_journal_pass5_proptest.rs`)

1 compile error E0716 at line 126: `.ok().flatten().as_ref()` borrowed
from a temporary `Option<GenesisArtefacts>` freed at statement end.
The read-back is now bound to a named `stored` first, then compared by
reference — same oracle. Hardening in the same pass: all three
read-back sites (roundtrip, conflict, distinct-identities) no longer
collapse a `published` error to `None` via `.ok().flatten()`; a failed
read after a successful publish now fails the case with the error, and
the roundtrip comparison drops the `artefacts.clone()`. Oracle:
`published` returns `Result<Option<GenesisArtefacts>, PublishError>`,
re-verifying what it reads and reporting absence as `Ok(None)`
(`pkgs/id/crates/id-store/src/setup_journal.rs:152`, trait at
`pkgs/id/crates/id-core/src/setup_ceremony.rs:58`); `publish` is
idempotent for the identical record and refuses a different genesis
for the same identity without clobbering (`setup_journal.rs:159`).

### audit_054011_turso_pass5_proptest

(`pkgs/id/crates/id-store/tests/audit_054011_turso_pass5_proptest.rs`)

1 runtime failure (4 passed, 1 failed):
`tenant_store_enforces_table_names_and_kinds` failed on its first case
at `TenantStore::open should succeed with valid format row`. Root
cause is in the test mock, not production: the mock encoded the
`tenant_meta` format row as `{"type": "blob", "base64": ...}`, but the
pipeline codec reads blob payloads from the `"value"` key —
`SqlValue::from_json`'s blob arm takes `value.get("value")` and
refuses with `Protocol("blob has no value: ...")` otherwise
(`pkgs/id/crates/id-store/src/turso.rs:318`), mirroring
`SqlValue::to_json`'s blob encoding `{"type": "blob", "value": ...}`
(`turso.rs:286`) and production's own test fixtures
(`turso.rs:1447`). The mock now emits `"value"`. Oracle unchanged:
`TenantStore::open` runs the schema DDL, then checks the `tenant_meta`
format row, accepting exactly `TENANT_STORE_FORMAT` bytes
(`turso.rs:861`, `turso.rs:869`, format constant `turso.rs:59`,
`meta_get` at `turso.rs:1127`); unknown-table and wrong-kind refusals
happen in `checked_table` before any statement (`turso.rs:929`).
Hardening: the open assertion now prints the actual error
(`{opened:?}`) so a future open failure is diagnosable from the log.

Residual risk: setup_journal has still not executed (compile blocked
verify-2; the E0716 fix is mechanical) and own-path clippy remains
unobserved until a verify run gets past the id-grants baseline;
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 39 fix-forward lane B — set fix12b39-id-sync-3 (PR #36438)

Verify-1 run 53114760646: all 6 stems `TEST_RC=101` (compile errors);
clippy stopped in the id-grants baseline (#35382, untouched), so own-path
clippy in these 6 files is still unobserved — fixes below include a hand
audit for the pedantic/nursery lints that would fire next. Test-side only;
no production code, no weakened assertions.

### gemini_r227_admission_proptest

Failure: E0599 `event.to_bytes()` at :195 — `id_store::chain::Event` has no
such method. Root cause: the canonical encoded bytes are the public `bytes`
field ("The encoded header, signature included. This is what is stored and
sent", `pkgs/id/crates/id-store/src/chain.rs:566-573`; `sign` fills it from
`header.encode()` at :607-612), and admission decodes exactly that payload
via `chain::decode(&envelope.payload)`
(`pkgs/id/crates/id-sync/src/admission.rs:397`), matching production's own
carrier helper using `event.bytes` (`admission.rs:877-882`). Change:
`let payload = event.bytes;` (move; event unused after). Clippy hardening:
`payload.len() as u64` → `u64::try_from(payload.len()).unwrap_or(u64::MAX)`
in `make_envelope` (pedantic cast lints; same pattern as
xmod_022459:134). Oracle re-check: domain constants `SYNC_DOMAIN="id/sync"`
(admission.rs:122) vs `BRIDGE_ADMISSION_DOMAIN="id/bridge-batch"` (:440);
`BridgeBatchAdmission::new` seeds allowed topics exactly
`["ws","http/pull","http/log"]` (:546-549) and `allows_topic` is set
membership (:571-573), `binding_id()` echoes the constructor binding
(:565-567) — topic/binding oracles exact. Wrong-domain/malformed/revoked
cases assert only `is_err()` (fail-closed), unchanged.

### gemini_r227_b16_fanout_budget_proptest

Failure: E0382 partial move of `c1_grant` at :349 —
`prop_assert_eq!(c1_grant.vector, ...)` moved the `BTreeMap` out before the
idempotent-retry comparison `Ok(c1_grant)`. Change: compare by reference,
`prop_assert_eq!(&c1_grant.vector, &c1_vec)` (also drops a clone); same
exact-vector oracle. Production: `allocate` returns the existing child
grant verbatim on an identical retry and `ChildConflict` on a different
vector (`pkgs/id/crates/id-sync/src/federation/slices/b16_fanout_budget.rs:462-468`),
child grant carries request id/deadline/vector unchanged (:489-495).
Clippy hardening: dropped redundant `ReservationId` type annotation on
`unknown_id` (`redundant_type_annotations` is warn) and the now-unused
import. Oracle re-check vs production: reserve validation order
DuplicateScope→MissingNodeScope→Expired→NoLimit/OverCap with atomic refusal
(:175-235; OverCap scope is wildcarded in the test since either scope's
Bytes cap can trip first, dimension exact); record_use
OutsideReservation/OverReservation/Expired checks precede mutation
(:244-281); close refunds unused held and is idempotent (:284-300);
prune retains tombstones while `now < expires_at+grace` (:317-324),
matching the before/at-boundary oracles (grace ≥ 1 in that test);
ChildAllocator Expired/TooDeep/OutsideGrant(Hops on consume)/+1 PeerSlots
forward cost (:431-511) and `can_forward` = deadline ∧ hops>0 ∧ slots>0
(:530-538), matching the remaining/can_forward arithmetic for the
generated ranges (child slots capped at total-1, child/local work capped
at remaining).

### gemini_r229_discovery_client_proptest

Failure: E0382 partial moves of `hosted` (:46) and `configured` (:141) —
`prop_assert_eq!(x.subscribed_registries, ...)` moved the `Vec` out before
later `allows_direct_connections()` borrows. Change: compare references
(`&hosted.subscribed_registries` vs `&vec![curated_key]`,
`&configured.subscribed_registries` vs `&expected_regs`); same
exact-contents/order oracles. Production:
`pkgs/id/crates/id-sync/src/discovery_client.rs` — fresh = default (:55-57),
hosted subscribes exactly the curated key with both flags false (:61-67),
subscribe dedupes preserving first-seen order (:70-74), unsubscribe
retains non-matching in order (:77-79), builders set only their flag
(:109-121), `allows_direct_connections` = `!relay_required` (:103-105,
:157-159), disclosure iff relay_required (:124-130),
pkarr/registry visibility lattice (:138-155). All oracles match.

### xmod_022459_admission_proptest

Failure: invalid format string at :307 —
`prop_assert!(matches!(ingest, Ingest::Duplicate { .. }))`: proptest
stringifies the condition into a format string, so struct-pattern braces
are a compile error. Change: bind `let is_duplicate = matches!(...);`
then `prop_assert!(is_duplicate)` — same exact-variant oracle.
Production: `Ingest::Duplicate { id }` is the already-stored outcome
(`pkgs/id/crates/id-store/src/event_types.rs:264-269`); distinct
operation-id replay committing as Duplicate (not AlreadyCommitted) is the
operation-vs-content idempotency split under test. Oracle re-check:
revocation `effective_from` boundary and relayed-author vs healthy-peer
isolation assert stage `"gate"`/class `"policy"`, matching production's
own carrier tests (`pkgs/id/crates/id-sync/src/admission.rs:1068-1126`);
domain constants at admission.rs:122/:440; memory/durable
`BridgeBatchAdmission` Debug parity holds because the manual `Debug` impl
prints only `binding_id` + `allowed_topics` (:476-483), identical for both
constructors (:489-535); topic allowlist exact (:546-573).

### xmod_030713_meta_client_proptest

Failure: 12 format-string errors — 11 `prop_assert!(matches!(...,
MetaResponse::Variant { ... } if ...))` struct patterns (:91-130, :268)
plus `prop_assert!(format!("{err}").contains(...))` capture (:321), same
proptest stringification hazard. Change: bind each `matches!` to a named
`*_matches` bool and the error text to `err_text`, then assert the bool —
identical variant+field oracles (`MetaResponse` has no `PartialEq`,
`pkgs/id/crates/id-sync/src/protocol.rs:1130-1131`, so pattern matching
stays). Production: `expect_ok` passes every non-Error variant through
unchanged and bails with the Error message verbatim
(`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`);
`MAX_RESPONSE_BYTES`=64MiB (:31), `META_RESPONSE_TIMEOUT`=45s (:34),
`capped_response_error(TooLong)` wording (:58-64), `request_over` decodes
via `decode_meta_exact` with context `"decoding meta response"`
(:98-113) — trailing bytes therefore fail with that context, as asserted;
`read_capped_response` returns the stream bytes bounded by the cap
(:75-95), exact-payload oracle holds for ≤2048 generated bytes.

### xmod_042620_discovery_client_proptest

Failure: `there is no argument named hosted` at :210 —
`prop_assert!(format!("{hosted:?}").contains(...))`, same capture hazard.
Change: bind `hosted_debug` first, assert on it; same Debug-contains
oracle (`ClientDiscoveryConfig` derives Debug,
`pkgs/id/crates/id-sync/src/discovery_client.rs:36`). Oracle re-check:
builder commutativity/preservation (:109-121), ordered-set state machine
with double subscribe/unsubscribe idempotence (:70-79), unsubscribe
purging all duplicates from a directly-populated vec (retain, :77-79) and
re-subscribe appending one tail copy (:70-74), visibility lattice
(:138-155), disclosure text contains "Relay-required"/"expose your IP"
(:32-33), Clone/Eq sensitivity via derived `PartialEq` (:36) with flag
flips changing equality. All match production.

Residual risk: none of the 6 suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline (#35382); compile/runtime/clippy proof is the
parent's verify dispatch. Hand audit found no `unwrap`/`expect`/`panic`,
no remaining `prop_assert!(matches!{...})`/`format!` captures, and no
other partial-move `prop_assert_eq!` sites in the 6 files.

## Round 39 fix-forward lane B — set fix12b39-id-sync-1 (PR #36435)

Verify-1 run 53114663596: all three stems `TEST_RC=101` (compile only, no
test ran); `CLIPPY_RC_id-sync=101` stopped in dependency `id-grants` (lib)
on the pre-existing baseline (#35382: redundant `test-support` feature name,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623)
before clippy reached any of the three test files — no own-path clippy
diagnostic in the log; own paths audited by hand against the crate lint set
(pedantic+nursery warn, `-D warnings`, `crates/id-sync/Cargo.toml`
`[lints.clippy]`). Test-side fixes only; no production code, no public API
change, no assertion weakened or dropped, no local cargo run (CI-first;
rustfmt binary unavailable in this seat, >100-col lines rewrapped by hand).

### audit_023336_checked_json_proptest.rs (14 errors: 12× E0277, 2× E0507)

- Failure: `Just(Reply::Applied)` / `Just(Reply::Duplicate)` (test :31-32)
  — `Reply: Clone` not satisfied; and `prop_assert_eq!(parsed[&outer_a]
[&inner_key], …)` (test :101-102) — cannot move out of index of
  `serde_json::Value`.
- Root cause: production `Reply` derives only `Debug, Serialize,
Deserialize` (`pkgs/id/crates/id-sync/src/envelope_net.rs:40-42`, tagged
  `status` at :41) — deliberately not `Clone`, so proptest's
  `Just<T: Clone + Debug>` cannot hold it. Separately, `prop_assert_eq!`
  evaluates operands by value, unlike `assert_eq!`, so indexing into the
  parsed `Value` tried to move the nested value out.
- Change: unit variants now generated as `Just(()).prop_map(|()|
Reply::Applied)` (likewise `Duplicate`), same distribution over the four
  variants; sibling-scope assertions compare references
  (`&parsed[&outer_a][&inner_key]` vs `&serde_json::json!(v1)`), same exact
  oracle. No production `Clone` derive added.
- Oracle alignment re-checked: duplicate-key refusal names the key via
  `duplicate JSON object key {key:?}` in
  `pkgs/id/crates/id-core/src/json_unique.rs:163-166` (per-object `seen`
  set at :160, so sibling objects sharing a key name decode cleanly and
  array-nested duplicates refuse); trailing tokens rejected by
  `deserializer.end()?` (json_unique.rs:181); typed decode discards
  the validated `Value` and re-decodes the original bytes
  (json_unique.rs:197-205), preserving full-width `u128`/`i128` (cf. the
  in-crate boundary test at `pkgs/id/crates/id-sync/src/checked_json.rs:63`);
  invalid UTF-8 falls through to `serde_json::from_slice`, which refuses
  it (json_unique.rs:200-202). `checked_json::from_slice_unique` is the
  `pub(crate)` wrapper at checked_json.rs:20-22, so exercising the public
  `id_core::json_unique` functions is the correct test-side surface.

### audit_034016_transfer_proptest.rs (1 error: no argument named `base`)

- Failure: `prop_assert!(!format!("{base:?}").is_empty())` (test :138) —
  captured format arguments cannot expand inside `prop_assert!`'s macro
  re-expansion.
- Root cause / change: hoisted `let base_debug = format!("{base:?}");`
  above the assertion and asserted `!base_debug.is_empty()` — same exact
  oracle. `TransferReceipt` derives `Debug, Clone, PartialEq, Eq`
  (`pkgs/id/crates/id-sync/src/transfer.rs:72-73`), so the rendering is
  non-empty and the neighbouring clone-equality / per-field-sensitivity
  assertions are exact.
- Oracle alignment re-checked: `outcome()` precedence
  `already_present` > `replaced` > `Copied` (transfer.rs:93-101),
  `pushed_bytes()` is exactly `!already_present` (transfer.rs:105-107),
  `is_renamed()` is exact name inequality (transfer.rs:112-114), and
  `TransferOutcome::as_str` labels are `copied` / `already_present` /
  `replaced` (transfer.rs:62-68) — all as asserted.

### audit_042622_b16_fanout_budget_proptest.rs (3 errors: E0382 ×3)

- Failure: borrow/use of moved `vec` (test :83, moved at :76), moved
  `c1_vec` (test :283, moved at :280), partially moved `g1` (test :284).
- Root cause: `prop_assert_eq!` moves its operands; `Vector` is
  `BTreeMap<Dimension, u64>` (`pkgs/id/crates/id-sync/src/federation/
slices/b16_fanout_budget.rs:67`), not `Copy`, and `Grant.vector` is that
  map (b16_fanout_budget.rs:366-373, `Grant: PartialEq` at :365).
- Change: the four affected comparisons now compare references
  (`&reserved`/`&retry` vs `&vec`, `&g1.vector` vs `&c1_vec`,
  `&g1_retry` vs `&g1`) — identical exact oracles, no clones added, and
  `vec`/`c1_vec`/`g1` stay live for the idempotent-retry assertions that
  follow. `reserve` takes the vector by value and returns it
  (b16_fanout_budget.rs:168-175, returns `binding.vector` on exact retry
  at :195-203); `allocate` likewise (b16_fanout_budget.rs:456, exact
  retry returns the identical child grant at :460-464).
- Oracle alignment re-checked: refusal order DuplicateScope →
  MissingNodeScope → BindingConflict/Closed/Expired → NoLimit/OverCap
  with lazy `close_expired` reclaim before failing
  (b16_fanout_budget.rs:176-224); `record_use` OutsideReservation /
  OverReservation checks precede any mutation (:244-279); second `close`
  refunds an empty vector (:284-290); `prune` drops tombstones at
  `now >= expires_at.saturating_add(grace)` (:317-323); allocator
  TooDeep/NoHopsLeft/checked `PeerSlots + 1` overflow/ChildConflict at
  :456-493, `consume` Hops refusal at :498-504, and `can_forward`
  (deadline, hops, remaining slots) at :530-538 — all as asserted.

Residual risk: none of the three suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline (#35382, untouched per lane scope);
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 39 fix-forward lane B — set fix12b39-id-sync-2 (PR #36437)

Verify-1 run 53114712181: all four stems `TEST_RC=101`;
`CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors)
before clippy reached any id-sync test target — own-path clippy was
not observed in the log, so the three compile-failing suites plus
snapshot were hardened test-side (sibling
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
on all four; namespace_front had no allow line at all; pedantic
`as`-casts replaced with `try_from` in relay_gate/snapshot_serving).
No production code touched, no assertions weakened. No local cargo
per lane rules (rustfmt not on PATH either); proof is the parent's
verify dispatch.

- **thin_codec** (`audit_20270101_0224_thin_codec_proptest.rs`):
  compile error E0382 at :172 — `prop_assert_eq!(decoded, msg)` moved
  the non-`Copy` `ThinMessage` later borrowed for re-encoding.
  Production: `decode_thin_frame` returns the owned message
  (`pkgs/id/crates/id-sync/src/thin_codec.rs:90-92`) and
  `encode_thin_frame` takes `&ThinMessage` (:62-70), so the canonical
  re-encode oracle needs the value alive. Fix: compare
  `decoded.clone()`; also dropped the unused `msg_seed` strategy.
- **relay_gate** (`audit_20270101_0517_relay_gate_proptest.rs`):
  5 compile errors. (1) Invalid format string at :151 —
  `prop_assert!(matches!(unauth, GateDecision::Refuse(GateRefusal::NotAuthorized { .. })))`
  stringifies the struct-pattern braces; bound the `matches!` to a
  named bool first (variant shape `src/relay_gate.rs:153-158`).
  (2) E0382 partial moves at :128/:134 — `out.envelope` /
  `inbound.envelope` moved out of `RelayedMessage`
  (`src/chained_message.rs:385-391`) before `message_id()`/replay;
  compare by reference. (3) E0716 at :130 — `gate.relay_id()` returns
  an owned `String` (`src/relay_gate.rs:302-304`); bound it to a
  `let` before borrowing `as_str()`. (4) E0507 at :131 — cannot move
  `Option<String>` `previous_hop` (`src/chained_message.rs:270-276`)
  out of `Vec<HopRecord>` index; compare `&out.hops[0].previous_hop`
  against `&None`. Oracles re-checked against production: `forwarded()`
  is the retained dedupe length (`src/relay_gate.rs:306-310`), dedupe
  runs last so refusals never consume it (:388-401), and at-cap chains
  pass `check_hop_chain` (`src/chained_message.rs:517-519`, `>` only)
  then refuse `CapReached` via `relay_refusal` (:489-497,
  AlreadyInChain first).
- **snapshot_serving** (`audit_20270101_0517_snapshot_serving_proptest.rs`):
  ran, 4 passed / 1 failed — `effective_limits_clamps_owner_tuning_to_platform_ceilings`
  at :48, minimal `p_rpm=61, o_rpm=1`, left rpm 60 vs right 61.
  Oracle error, not production: untuned (`None`) limits do not equal
  the ceilings; `ShareServingLimits::effective`
  (`pkgs/id/crates/id-sync/src/serving_limits.rs:118-131`) falls back
  to `v1_defaults()` (:103-110; rpm default 60 at :78) and clamps
  field-by-field to the ceilings, reached via
  `SnapshotServing::effective_limits` (`src/snapshot_serving.rs:234-235`).
  Fix: assert the exact `min(defaults, ceilings)` struct for the
  untuned context; tuned-context `min(tuned, ceilings)` assertions
  unchanged.
- **namespace_front** (`audit_20270101_0623_namespace_front_proptest.rs`):
  5× E0382 — `prop_assert_eq!(done.answer, ...)` moved the non-`Copy`
  `Answer` before `is_current(&done.answer)`. Production:
  `complete` returns `Completion { answer, waiters }`
  (`pkgs/id/crates/id-sync/src/namespace_front.rs:183-202`) and
  `is_current` borrows `&Answer` (:232-238: Found/NotFound current,
  Offline current iff WithinLease, Unknown not). Fix: compare
  `&done.answer`/`&unknown.answer`/`&missed.answer` (and `found.answer`
  for consistency) against referenced expected answers; added the
  missing crate-level allow line.

Residual risk: thin_codec/relay_gate/namespace_front have not executed
yet (compile blocked verify-1) and own-path clippy remains unobserved
until a verify run gets past the id-grants baseline; compile/runtime/
clippy proof is the parent's verify dispatch.

## fix12b40-id-worlds-2 (PR #36611) — verify-1 run 53154273887 fix-forward

Both stems failed at compile (`TEST_RC=101`); clippy never reached the
own test paths (stopped in the `id-grants` baseline, #35382). Test-side
fixes only; no production change, no public API widening.

- **multi_node_router_audit_025246_proptest**: 2× "invalid format
  string: expected `}`, found `.`" at the `prop_assert!(matches!(...))`
  sites — `prop_assert!` stringifies its expression into a format
  string, so the `{ .. }` struct patterns for
  `CrossHostTrustError::ReplayNonce`
  (`pkgs/id/crates/id-worlds/src/multi_node_session/trust.rs:162`) and
  `CrossHostTrustError::CrossWorldWriteForbidden`
  (`pkgs/id/crates/id-worlds/src/multi_node_session/trust.rs:156`,
  returned by the trust store at `trust.rs:582`) are invalid inside it.
  Fix: bind each `matches!(&result, Err(MultiNodeSessionError::Trust(
... { .. })))` to a bool first, then `prop_assert!` the bool with the
  actual result in the message. Assertions unchanged. Also
  `https_policy` is now `const fn` (plain enum-field construction,
  `AsymmetricRoutePolicy` at
  `pkgs/id/crates/id-worlds/src/multi_transport.rs:94-101`) so own-path
  clippy (`missing_const_for_fn`) stays clean.
- **node_control_audit_065407_proptest**: E0432 unresolved import
  `id_worlds::host_opener::RootOpener` — production's `RootOpener` is
  `#[cfg(test)] pub(crate)`
  (`pkgs/id/crates/id-worlds/src/host_opener.rs:149-153`), crate-internal
  test support, not importable from an integration test. Fix: define the
  same plain data-root opener test-locally over the public
  `WorldOpener` trait (`pkgs/id/crates/id-worlds/src/world_hub.rs:82`),
  public `host::open_in_root`
  (`pkgs/id/crates/id-worlds/src/host/live.rs:207`, re-exported
  `pkgs/id/crates/id-worlds/src/host.rs:58-61`), and public
  `JOURNAL_FILE` (`pkgs/id/crates/id-worlds/src/world_storage.rs:36`),
  mirroring `tests/node_control_audit_103520_proptest.rs`; it is still
  wrapped in the production `HostedOpener`
  (`pkgs/id/crates/id-worlds/src/host_opener.rs:18`). Test intent and
  assertions unchanged.

Residual risk: neither stem has compiled or run yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline (#35382); compile/runtime/clippy proof
is the parent's verify dispatch.

## fix12b40-id-worlds-2 (PR #36611) — verify-2 run 53158331619 fix round 2

Verify-2: 1/2 stems green (`multi_node_router_audit_025246_proptest`
`TEST_RC=0`); `node_control_audit_065407_proptest` `TEST_RC=101`
(3 passed / 2 failed); clippy stopped in the `id-grants` baseline
(#35382, 6 errors) before any own test path. Test-side fix only; no
production change, no assertion weakened or dropped.

- **Root cause (both failures, same setup-order oracle error):**
  `prop_adopt_archive_restore_lifecycle_roundtrip` (minimal
  `world = "a"`, `actor = "a"`) and
  `boundary_export_not_live_and_stop_unstarted_fail_closed` both
  failed at Adopt with `world "..." is already in the host file`.
  The tests created the journal-bearing world directory in
  `TempRoot::new` BEFORE `build_node` opened the lifecycle, but
  `HostLifecycle::open` (`pkgs/id/crates/id-worlds/src/host.rs:1326`)
  rebuilds an absent host file from every journal-bearing directory
  already under the root (`HostFile::rebuild`, host.rs:735-741),
  recording each as `Asleep`; `HostFile::adopt` then refuses a name
  already recorded (host.rs:838-841, via `HostLifecycle::adopt`
  host.rs:1386 and the `Adopt` arm at
  `pkgs/id/crates/id-worlds/src/node_control.rs:122-125`). Adopt is
  the copy-in step for a directory that arrives AFTER the host
  opened the root — production's own test opens first, copies in
  afterwards, and asserts the world is unrecorded until adopted
  (host.rs:2847-2855); the sibling
  `tests/node_control_proptest.rs` adopt roundtrip does the same.
- **Change:** extracted `copy_in_world(root, name)` (the exact
  `modules/` + empty `journal.jsonl` creation `TempRoot::new`
  already did, now shared); both adopt tests now start from an
  empty root, `build_node` first, then copy the world in, then
  Adopt. The other three tests keep pre-created worlds (rebuild
  recording them is what they rely on, and they passed verify-2).
  Also guarded the one latent flake the roundtrip would hit next:
  generated `actor = "idle"` is the host's automated-transition
  actor (`IDLE_CLOSE`, host.rs:1163), and operator acts under it
  are refused (`check_operator_actor`, host.rs:1224-1231, enforced
  by `operator_transition` host.rs:1658-1665), so Archive/Restore
  could never succeed for it — `prop_assume!(actor != "idle")`
  (the other automated actors, `wake-on-connect`/`admin-create`,
  contain hyphens the `[a-z]{1,12}` strategy cannot generate).
- **Downstream oracles re-checked:** Adopt records `Asleep`
  (host.rs:838-867 insert; `state_body(Asleep)` node_control.rs:124);
  Archive is `operator_transition(Asleep -> Archived)`
  (node_control.rs:104-111) and Restore `Archived -> Asleep`
  (node_control.rs:113-120), both allowed transitions
  (`check_transition`, host.rs:908-929); Export of a never-opened
  world fails at `hub.open_service` with `is not live: start it
before exporting` (node_control.rs:160-163), matching the
  `not live` assertion; Stop is `operator_transition(Live ->
Asleep)` (`stop`, node_control.rs:311-317), refused from
  `Asleep` (`already asleep`, host.rs:909-911), leaving the record
  `Asleep` as asserted. Generated world names
  (`[a-z][a-z0-9-]{0,16}`) pass `validate_name` (host.rs:885-906;
  reserved names are dotted/`host.json`, ungeneratable here).

Residual risk: the two fixed tests have not yet executed past Adopt
(verify-2 failed there) and own-path clippy remains unobserved until
a verify run gets past the id-grants baseline (#35382); no local
cargo per lane rules (CI-first) — compile/runtime/clippy proof is
the parent's verify dispatch.

## Round 40 fix-forward lane B — set fix12b40-id-worlds-1 (PR #36610)

Verify-1 run 53154228390: all seven stems `TEST_RC=101` (six compile
failures, one runtime failure); `CLIPPY_RC_id-worlds=101` on the id-grants
baseline (#35382, 6 errors in `crates/id-grants/src/{lib,persist}.rs`)
before clippy reached any id-worlds test target — own-path clippy was not
observed in the log, so all seven files were hardened test-side (sibling
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`,
which none of them had; redundant-clone / `map(...).unwrap_or_default()`
cleanups below). No production code touched, no public API widened, no
assertion weakened. Local check: `rustfmt --edition 2024 --check` on the
seven files, clean; no local cargo build (heavy; CI verify is the parent
lane).

- **blob_gate** (`blob_gate_invariants_20270101_014911_proptest.rs`, 2
  compile errors): `p2panda_core::Hash::new` does not exist — the
  constructors are `Hash::digest` / `Hash::from_bytes` (compiler note,
  p2panda-core `hash.rs:36,41`); `world_key` just renders the hash
  (`pkgs/id/crates/id-worlds/src/blob_gate.rs:113-115`), so
  `Hash::digest(&key_input)` is the production-shaped input. `Worlds`
  has no `Default`; the empty fold is `Worlds::empty()`
  (`src/groups/worlds.rs:85-92`, "the fold of nothing"), paired via
  `FoldedWorlds::new` (`src/blob_gate.rs:49`). Oracles re-checked:
  `hashseq_children` returns empty on empty/non-multiple-of-32 input
  (`src/blob_gate.rs:168-176`); `build_reference_index` attributes
  children to the referencing worlds transitively (`src/blob_gate.rs:196-204`
  and the worklist below it), so the subset-closure and permutation
  oracles match.
- **host_drill_schedule**
  (`host_drill_schedule_invariants_20270101_031439_proptest.rs`, 4 compile
  errors): `DeletionTombstone` carries only `journal_head` /
  `journal_digest` (`src/host_drill.rs:140-147`) — the world and time live
  on the enclosing `DrillRecord` (`world`/`at_secs`, `src/host_drill.rs:204-207`;
  cf. the production test helper at `src/host_drill_schedule.rs:263-272`) —
  so the invented `world`/`at_secs` fields were dropped.
  `DrillRecord` also requires `export_entries` and `error`
  (`src/host_drill.rs:222-225`); both initializers now set them `None`.
  Oracles re-checked against `plan_drills`
  (`src/host_drill_schedule.rs:159-201`: dedup, deleted partition,
  alarm/due/world due ordering, `max_per_run` split, upcoming ordering)
  and `schedule_one` (`:203-234`: NeverDrilled due now, RetryAfterFailure
  at `failed_at + retry_delay`, alarm = not fresh); permutation
  invariance holds because `drill_freshness` reduces records by max
  pass/attempt time (`src/host_drill.rs:448-468`) and a same-instant
  pass/fail tie schedules as Cadence either way
  (`src/host_drill_schedule.rs:208-223`).
- **kitty_still** (`kitty_still_invariants_20270101_031439_proptest.rs`, 3
  compile errors): `blake3::Hash` is not `Ord`, so it cannot key the
  test's `BTreeMap`. The `StillSource` seam only needs lookup by content
  (`src/kitty_still.rs:379-383`, consumed by `lookup_still` at
  `:421-442`), so `MapStillSource` now keys a `HashMap` by the hash's raw
  `[u8; 32]` bytes. Latent-flake fix while here: the "garbage" asset
  strategy excluded `P6`/`BM`/PNG prefixes but not `P3`, which
  `read_header` also accepts as PNM (`src/kitty_still.rs:282-286`) — a
  `P3…` draw would have failed header decode instead of refusing
  `NotPng`; `P3` (and, belt-and-braces, `GIF`/`RIFF`) are now excluded.
  Oracles re-checked: `CellBudget::cell_size`/`pixel_box` fallback and
  saturating sizing (`src/kitty_still.rs:110-136`), closed-gate
  `Ok(None)` before budget/header checks, `EmptyBudget`, then
  `EmptyAsset`/`NotPng` (`src/kitty_still.rs:222-237,272-286`), PPM fit
  bounds and non-passthrough RGBA placement (`:237-268,329-332`).
- **program_registry_pkarr**
  (`program_registry_pkarr_invariants_20270101_041226_proptest.rs`, ran,
  1 passed / 1 failed): minimal input `author =
"11cda21a…"` refused with `Manifest("author is not a valid Ed25519
public key")`. Oracle error, not production: `GalleryPkarrPointer::encode`
  runs `check_identity` first (`src/program_registry_pkarr.rs:99-100`),
  which parses `author` as an Ed25519 `VerifyingKey`, not arbitrary hex
  (`src/program_bundle.rs:1176-1180`; field doc at
  `src/program_registry_pkarr.rs:57`). The strategy now derives the
  author from a generated `SigningKey` seed (as the passing
  sign/resolve test already does); `content_hash` stays arbitrary hex64,
  which is all `check_identity` requires of it
  (`src/program_bundle.rs:1193-1195`). Separator/unknown-field/
  duplicate-`v`/oversized refusals re-checked against
  `encode`/`decode` (`src/program_registry_pkarr.rs:99-125,127-228`;
  name bound `MAX_NAME_BYTES = 128`, `src/program_bundle.rs:74`, well
  above the generated names).
- **safety_review_queue**
  (`safety_review_queue_invariants_20270101_041226_proptest.rs`, 1 compile
  error): E0382 — `prop_assert_eq!(verified.report_id, report_id)` moved
  the `String` `report_id` later borrowed by the refusal checks
  (`Closure.report_id: String`, `src/safety_review_queue.rs:82-83`;
  `SignedClosure::sign` borrows it, `:135-141`). Compare by reference
  (`&verified.report_id` / `&verified.note`); same exact oracles, no
  clones. Also dropped a redundant `unknown_id.clone()` and replaced
  `verify().map(...).unwrap_or_default()` with an explicit
  verify-then-check (strengthens: the non-moderator closure must verify
  before its moderator is judged). Oracles re-checked: note bounds and
  control-character rule (`check_closure`,
  `src/safety_review_queue.rs:193-216`), tampered signature →
  `QueueError::Signature` (`verify`, `:163-186`), and `ClosureLog::close`
  refusal order NotModerator → UnknownReport → AlreadyClosed with
  1-based monotonic sequences (`:374-408`).
- **world_replication** (`world_replication_invariants_proptest.rs`, 7
  compile errors) and **world_replication_receiver**
  (`world_replication_receiver_invariants_proptest.rs`, 6 compile
  errors): both imported from `id_worlds::world::replication{,_receiver}`,
  but those modules are private (`src/world/mod.rs:52-53`). No API
  widening: both now import the public re-exports at `id_worlds::world`
  (`src/world/mod.rs:147-157`), the same surface the landed
  `world_replication_receiver_edge_proptest.rs` uses. Everything the
  replication test names is re-exported; the receiver test's
  `REPLICA_DIRECTORY_FILE` is not (`src/world/mod.rs:154-157` vs its
  definition at `src/world/replication_receiver.rs:87`), so that one
  constant-nonempty assertion was replaced with `SESSION_NONCE_BYTES > 0`
  (`src/world/replication.rs:123`) alongside the retained
  `REPLICA_JOURNAL_FILE` (`src/world/replication_receiver.rs:81`) and
  `MAX_STAGED_TRANSFER_BYTES` (`:115`) checks. Receiver temp dirs now use
  a counter+pid `TempDirGuard` (sibling pattern) that clears stale dirs
  before `open` and removes on drop, instead of a random-tag path removed
  immediately after opening. Oracles re-checked: cursor base/ahead
  (`src/world/replication.rs:129-151`), `chain_base_cursor` seeding
  (`:159-174`), `advance_cursor` ordinal+digest (`:176-190`),
  `frame_digest` (`:205-210`), `split_entry_payload` termination/chunk
  bounds (`:225-253`, `MAX_REPLICATION_PAYLOAD_BYTES` at `:116`), kind
  predicate partition (`:293-308`); receiver fresh-open state
  (`src/world/replication_receiver.rs:249-290`), accessors
  (`:292-328`), `begin_session`/`abort_session` toggling (`:337-413`),
  `begin_incremental_session` → `NoCommittedBase` without a committed
  cursor (`:365-373`), `accept_frame` → `NoSession` with no live session
  (`:415-418`).

Residual risk: six of the seven suites have not executed yet (compile
blocked verify-1; only pkarr ran) and own-path clippy remains unobserved
until a verify run gets past the id-grants baseline (#35382, untouched
per lane scope); compile/runtime/clippy proof is the parent's verify
dispatch.

## Round 40 fix round 2 — set fix12b40-id-worlds-1 (PR #36610)

Verify-2 run 53158260997: 5/7 green; `blob_gate_invariants_20270101_014911_proptest`
and `host_drill_schedule_invariants_20270101_031439_proptest` red
(`TEST_RC=101` each); `CLIPPY_RC_id-worlds=101` on the id-grants baseline
(#35382, 6 errors) before clippy reached the id-worlds test targets.
Test-side fixes only; no production code, no public API change, no
assertion weakened, no local cargo run.

- **blob_gate** (compile, E0716 at test :114): `prop_assert_eq!` borrows
  both sides past the statement, so `group_hash.to_string().as_str()`
  borrowed a temporary freed at statement end. Bound the expected key to
  a named `let` first and compare `wk.as_str()` against it — same exact
  oracle: `world_key` is exactly the group hash's hex rendering
  (`pkgs/id/crates/id-worlds/src/blob_gate.rs:113-115`). This was also
  the own-path compile blocker clippy would have hit had it got past
  the id-grants baseline; own-path clippy remains unobserved until a
  verify run does.
- **host_drill_schedule** (ran, 1 passed / 1 failed at test :217, left
  `0` right `21566`; minimal `failed_at_secs = 21565`, `retry_delay = 1`,
  `now_secs = 0`): oracle error, not production. The test assumed any
  single failed drill schedules `RetryAfterFailure` at
  `failed_at + retry_delay`, but `drill_freshness` ignores attempts
  after the plan clock — "Attempts after `now_secs` are ignored until
  the report clock reaches them" (`pkgs/id/crates/id-worlds/src/host_drill.rs:435-437`),
  implemented by the `record.at_secs <= now_secs` filter
  (`host_drill.rs:448-450`), so a future failure cannot defer a
  legitimate retry (`host_drill.rs:445-447`). With no counted attempt,
  `schedule_one` takes the `(None, _)` arm: due at `now_secs` with
  `DueReason::NeverDrilled` (`src/host_drill_schedule.rs:215`), alarm
  set because there is no fresh pass (`src/host_drill_schedule.rs:230-235`;
  `fresh` needs a counted pass, `host_drill.rs:457`). The test now
  branches on the production rule: `failed_at_secs <= now_secs` keeps
  the exact `RetryAfterFailure { failed_at_secs }` oracle at
  `failed_at + retry_delay` (`src/host_drill_schedule.rs:216-219`),
  strengthened with exact run_now/upcoming placement by due-vs-now and
  empty deferred/deleted; `failed_at_secs > now_secs` asserts the exact
  `NeverDrilled` due-now alarming schedule. The never-drilled half and
  the partition/permutation suite are unchanged.

Residual risk: blob_gate has still not executed (compile blocked
verify-1 and verify-2), and own-path clippy for both files remains
unobserved behind the id-grants baseline (#35382, untouched per lane
scope); compile/runtime/clippy proof is the parent's verify dispatch.

## Round 40 fix-forward lane B — set fix12b40-id-store-2 (PR #36609)

Verify-1 run 53154183065: all 7 stems `TEST_RC=101` (compile only; no suite
executed), `CLIPPY_RC_id-store=101` on the id-grants baseline (#35382, 6
errors) before clippy reached id-store test targets. Test-side fixes only; no
production changes, no public API widening, no assertion weakened.

Dominant root cause (11 of 21 errors): `prop_assert!` stringifies its
condition into a format string, so struct-pattern braces inside
`prop_assert!(matches!(…, Err(Variant { .. })))` are an "invalid format
string" compile error. Fix everywhere: bind the `matches!` to a named bool
first, then `prop_assert!(bool)` — identical variant/field/guard assertions.
A balanced-paren scan of all seven files confirms no remaining
`prop_assert!(…{…)` instance.

- **tag_claims** (`audit_084334_tag_claims_pass6_proptest.rs`): 1× format
  string at the `KindMismatch` check. Oracle: `check_op`
  (`pkgs/id/crates/id-store/src/tag_claims.rs:235`) returns
  `TagError::KindMismatch { .. }` for a kind/op disagreement (:262).
- **instance_persistence** (`audit_103602_instance_persistence_pass6_proptest.rs`):
  3× format string + E0609 `latest.seq`. Oracles:
  `GamePersistenceError::StaleWriteEpoch { presented, active }`
  (`pkgs/id/crates/id-core/src/game_persistence.rs:57-62`), wrapped as
  `GamePersistenceStoreError::Contract(..)`; `CorruptBlob { expected, actual }`
  (`pkgs/id/crates/id-store/src/instance_persistence/store.rs:135-140`);
  `latest_autosave` returns `Option<(AutoSaveCheckpoint, Vec<u8>)>`
  (store.rs:652-657), so the seq is `latest.0.seq`
  (`AutoSaveCheckpoint::seq`, game_persistence.rs:463-469).
- **thread_resolution** (`audit_103602_thread_resolution_pass6_proptest.rs`):
  1× format string. Oracle: `check_thread_event`
  (`pkgs/id/crates/id-store/src/thread_resolution.rs:297`) returns
  `ThreadEventError::KindMismatch { .. }` when kind != body kind (:298-299).
- **array_query** (`audit_array_query_20270101_133557_proptest.rs`): E0716
  temporary dropped — `snapshot.token()` returns `SnapshotToken` by value
  (`pkgs/id/crates/id-store/src/array_query.rs:169-171`) and `as_bytes(&self)`
  borrows it (:117-121), so the token is bound to a `let` before comparing
  `&decoded` against `token.as_bytes()`.
- **event_rows** (`audit_event_rows_20270101_104211_proptest.rs`): 3× "no
  argument named `err`" (the `{err}` capture inside `format!` nested in
  `prop_assert!` — same stringification trap; the three zero-limit
  `scan_page` calls are hoisted to `let` bindings, preserving the
  zero-limit-returns-empty-page oracle at
  `pkgs/id/crates/id-store/src/event_rows.rs:25-33`) + 5× E0599 `begin_read`
  (redb 5.0.1 puts it on the `ReadableDatabase` trait; added
  `use redb::{Database, ReadableDatabase as _};`, the production form at
  `pkgs/id/crates/id-store/src/collab_graph.rs:13`).
- **search** (`audit_search_20270101_114645_proptest.rs`): E0599
  `TagScope::Private` does not exist. Production `TagScope` has exactly two
  variants, `Shared` (default) and `Local` ("stays on this node only: never
  published, never replicated") at `tag_claims.rs:66-73`; the test's
  non-shared arm maps to `TagScope::Local`, preserving the shared/local
  split the generator intended. `search.rs` applies no scope filter, so no
  oracle change follows.
- **stream_subscribe** (`audit_stream_subscribe_20270101_092926_proptest.rs`):
  5× format string at the `CursorAhead { head }` (stream_subscribe.rs:920-923),
  `CursorExpired { retained_from }` (:914-917), and
  `CursorMismatch { sequence }` (:907-910) checks, guards unchanged. Also
  fixed the one own-path warning (`saw_terminal` initial `None` never read):
  the poll loop now yields the terminal outcome via `break page.terminal()`,
  same assertions after.

Local checks: balanced-paren `prop_assert!` brace scan clean across all 7
files; rustfmt (1.99.1, edition 2024) `--check` shows only 5 pre-existing
diffs in untouched regions (event_rows:28, search:17/56, stream:37/55), none
in the edited hunks — left as authored. No local cargo build (CI verify is
the parent lane; pinned nightly lacks rustfmt locally).

Residual risk: none of the seven suites has executed yet (compile blocked
verify-1), and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; oracles were left exactly as authored apart
from the adaptations above.

## Round 40 fix round 2 — set fix12b40-id-store-2 (PR #36609)

Verify-2 run 53158215169: 4/7 green (tag_claims, instance_persistence,
event_rows, search); red `audit_103602_thread_resolution_pass6_proptest`,
`audit_array_query_20270101_133557_proptest`,
`audit_stream_subscribe_20270101_092926_proptest` (`TEST_RC=101` each);
`CLIPPY_RC_id-store=101` on the id-grants baseline (#35382, 6 errors)
before clippy reached id-store test targets. Test-side fixes only; no
production changes, no public API widening, no assertion weakened.

- **thread_resolution**: `project_threads_is_order_independent_and_duplicate_idempotent`
  failed, minimal `ids=[36,36], authors=[1,1]`. Root cause is the test
  generator, not production: it built two _different_ events (a Proposal
  at idx 0, a Resolution at idx 1) sharing one id, then asserted order
  independence. Production `project_threads`
  (`pkgs/id/crates/id-store/src/thread_resolution.rs:614-616`) promises
  independence from order and _duplicate deliveries_ (identical records);
  dedup is first-wins by id (`by_id.entry(...).or_insert(record)`,
  :623-626), so a conflicting same-id pair legitimately resolves to
  whichever arrived first — forward kept the proposal, reversed kept the
  resolution. Fix: generate ids as `prop::collection::btree_set(1..=40,
1..12)` (distinct event ids); duplicate-delivery idempotence is still
  exercised by replaying the identical event/edit vecs, and all
  forward/backward/duplicated equality and sortedness assertions stand.
- **array_query**: `mac_authentication_precedes_context_and_snapshot_checks`
  failed with "expected continuation cursor", minimal one unique row
  (empty address/payload). Root cause: `unique_rows_strategy(2, 12)`
  generated 2..=12 _pairs_ then deduplicated by address, so the unique
  row count could shrink to 1; a 1-row first page at `max_items=1` is
  complete, not truncated, and carries no cursor — production
  `CursorPager::page` sets `truncated` only when a further matching row
  exists (`pkgs/id/crates/id-store/src/array_query.rs:447-450`) and
  issues `next_cursor` only for a non-terminal (truncated) page
  (:466-480). Fix in the helper: after dedup, pad with synthetic unique
  addresses (`ArrayAddress::new`, `pkgs/id/crates/id-core/src/array_address.rs:44-48`;
  uniqueness keyed on `encode()`, :118) until `min_len` unique rows
  exist, so `min_len` is a floor on unique rows for every caller. The
  MAC-precedence, tamper, context, expiry, and malformed-cursor
  assertions are unchanged.
- **stream_subscribe**: compile error `expected ';', found
'prop_assert_eq'` at :510 — the round-40 loop-yield rewrite
  (`let saw_terminal = loop { ... break page.terminal(); }`) omitted the
  terminating semicolon. Added it; assertions unchanged. Oracle:
  `StreamSubscription::poll`
  (`pkgs/id/crates/id-store/src/stream_subscribe.rs:593`) delivers chunks
  then the terminal outcome on the non-truncated page (:644-661), which
  is what the loop collects.

Clippy hardening (own paths unreached behind the #35382 baseline): added
the sibling audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
to the array_query and stream_subscribe files and `missing_docs` to
thread_resolution's existing allow. No local cargo run per lane rules;
compile/runtime/clippy proof is the parent's verify dispatch. Residual
risk: stream_subscribe has still never executed (compile blocked both
verifies), so a masked runtime oracle error there would surface next
verify; its oracles were re-checked against `stream_subscribe.rs`
(subscribe/resume :434-520, refresh :555-586, poll :593-677,
resolve_target :693-708) and align as authored.

## Round 40 fix-forward lane B — set fix12b40-id-store-1 (PR #36608)

Verify-1 run 53154138383: all four stems `TEST_RC=101`;
`CLIPPY_RC_id-store=101` on the id-grants baseline (#35382, 6 errors in
`crates/id-grants/{src/lib.rs,src/persist.rs}` + feature-name lint) before
clippy reached id-store test targets — no own-path clippy error observed.
Test-side fixes only; no production changes, no public API widening.

- **issuer_rotation pass5** (31 compile errors): the test imported
  `ed25519_dalek::SigningKey`, but production takes
  `p2panda_core::SigningKey` — `pkgs/id/crates/id-store/src/issuer_rotation.rs:62`
  (`use p2panda_core::{Hash, SeqNum, SigningKey}`), `:78` `issuer_id(&SigningKey)`,
  `:317` `IssuerRotation::prove_successor(&SigningKey)`. Switched the test import
  to `p2panda_core::{Hash, SigningKey}` (same `SigningKey::from_bytes(&[seed; 32])`
  constructor the identity pass6 test already compiles with).
  `Hash::new` does not exist on `p2panda_core::Hash`; constructors are
  `Hash::from_bytes([u8; 32])` and `Hash::digest(buf)` (compiler note:
  p2panda-core `hash.rs:36,41`; in-repo use `issuer_rotation.rs:148`
  `Hash::digest(recovery_key)`). 32-byte literals → `from_bytes`; the 3-byte
  event-id tuple → `Hash::digest([...])`.
  `prop_assert!(matches!(conflicted.status, ChainStatus::Conflicted { .. }))`
  fails format-string parsing on the pattern braces; bound the `matches!`
  (variant shape `issuer_rotation.rs:504-519`, `Conflicted { generation, candidates }`)
  to `is_conflicted` first, assertion strength unchanged.
- **search pass5** (4 compile errors): same `Hash::new` → `Hash::from_bytes`
  for `Claim { id, subject }` (`pkgs/id/crates/id-store/src/tag_claims.rs:133-145`,
  both fields `Hash`); oracle compared `got_ids` to `*exp_ids` (move out of
  shared ref, E0507) → `prop_assert_eq!(&got_ids, exp_ids)`. Also
  `s % 2 == 0` → `s.is_multiple_of(2)` (clippy pedantic hardening, own path
  unobserved). Search entry points: `search.rs:80` `search`, `:93` `search_terms`.
- **identity pass6** (1 runtime failure, `MissingBacklink(1)`, minimal
  `seq = 1`): the test signed `seq in 0..16` with `backlink = None`, but
  `chain::sign` rejects `seq > 0` without a backlink —
  `pkgs/id/crates/id-store/src/chain.rs:586-598` (`(seq, false) if seq > 0 =>
Err(ChainError::MissingBacklink(seq))`). Test now supplies a fixed backlink
  when `seq > 0`, preserving seq coverage; `is_identity_kind`/`from_event`
  oracle unchanged (`identity.rs:31` `IDENTITY_KIND`, `:35`, `:53`).
- **notes pass6** (1 compile error): same `prop_assert!` brace parsing on
  `Err(NoteError::KindMismatch { .. })`; bound to `is_kind_mismatch` first.
  Production: `notes.rs:298` `check_note_op`, fallthrough `:352`
  `Err(NoteError::KindMismatch { kind })`, variant `:274`.
- **Clippy hardening (own paths, unobserved past baseline):** all four files
  now carry the sibling audit-proptest allow line
  `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
  (cf. `tests/audit_004808_chain_proptest.rs:5`; deny lints in
  `crates/id-store/Cargo.toml:112-114`).

No local cargo/rustfmt on this seat; compile/runtime/clippy proof is the
parent lane's verify dispatch. Residual risk: issuer/search/notes stems have
not executed yet (compile-blocked in verify-1), so a runtime oracle error
behind the compile errors would surface only on re-verify.

## Round 40 fix round 2 — set fix12b40-id-store-1 (PR #36608)

Verify-2 run 53158164927: 3/4 stems green; `audit_075733_issuer_rotation_pass5_proptest`
`TEST_RC=101` (compile, 2× E0382), `CLIPPY_RC_id-store=101` stopped in dependency
`id-grants` on the pre-existing baseline (#35382: redundant `test-support` feature
name, `missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623)
before reaching the id-store test target — the only own-path diagnostic is the same
E0382 pair from the test compile. Test-side fix only; no production change, no
assertion weakened, no local cargo run.

Root cause: `prop_assert_eq!(chain_fwd.status, ChainStatus::Settled)` (test :69)
and `prop_assert_eq!(resolved.status, ChainStatus::Settled)` (test :151) moved
`status` out of the chain, and the following `active_generation()` calls (:71, :152)
then borrowed the partially moved value. `ChainStatus` derives only
`Clone, Debug, PartialEq, Eq` — not `Copy`, since the `Conflicted` variant carries
`Vec<Hash>` candidates (`pkgs/id/crates/id-store/src/issuer_rotation.rs:504-520`);
`status` is a field of `GenerationChain` (`issuer_rotation.rs:545`) and
`active_generation(&self)` borrows the whole chain (`issuer_rotation.rs:551-553`).
Fixed by comparing references on both sides
(`prop_assert_eq!(&chain_fwd.status, &ChainStatus::Settled)`, likewise `resolved`) —
the same exact `Settled` oracle, no clone, and both chains stay live for the
`active_generation` / `active_key` / `recoveries` / `voided_transitions` assertions
that follow. The neighbouring `matches!(conflicted.status, ChainStatus::Conflicted
{ generation: 1, ref candidates } …)` binds by reference and does not move, which is
why rustc reported exactly these two errors and type-checked the rest of the file.

Residual risk: this stem has still never executed (compile blocked verify-1 and
verify-2), and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime/clippy proof is the parent's verify dispatch.

## Round 40 fix-forward lane B — set fix12b40-id-sync-3 (PR #36607)

Verify-1 run 53154092309: all four stems `TEST_RC=101` (compile, no test
ran); clippy stopped in dependency `id-grants` (lib) on the pre-existing
baseline (#35382: redundant `test-support` feature name,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623)
before reaching the id-sync test targets, so own-path clippy was audited
by hand. Test-side fixes only; no production change, no public API
widening, no assertion weakened, no local cargo run (CI-first).

- **b24 topology probe** (`gemini_r234_b24_topology_probe_proptest.rs`,
  3× E0369): `assert_eq!(Prober::new(...), Err(ConfigError::...))` cannot
  compare because `Prober` derives only `Debug, Clone`
  (`pkgs/id/crates/id-sync/src/federation/slices/b24_topology_probe.rs:315-316`),
  so `Result<Prober, ConfigError>` has no `PartialEq`. `ConfigError`
  itself derives `PartialEq, Eq` (b24_topology_probe.rs:270-271) and
  `Prober::new` returns `Err(SelfProbe)` when peers contain self
  (:338-340) and `Err(ZeroDuration)` when timeout or ttl is zero
  (:341-343), so the assertions now compare `.err()` against
  `Some(ConfigError::...)` — the exact same verdicts. Also removed the
  dead `let _: VerifyingKey = ...` tail line and its import (clippy
  own-path hygiene; peer key already exercised via `make_prober`).
- **meta client** (`gemini_r234_meta_client_proptest.rs`, 1× E0599):
  `variant.clone()` — `MetaResponse` derives only
  `Debug, Serialize, Deserialize`, no `Clone`
  (`pkgs/id/crates/id-sync/src/protocol.rs:1130-1131`). The expected
  value is now captured as its `Debug` rendering before the move, and
  compared against the returned variant's rendering; `expect_ok`
  passes non-`Error` variants through unchanged
  (`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`), so the oracle
  (exact pass-through) is unchanged in strength.
- **discovery client** (`gemini_r235_discovery_client_proptest.rs`,
  1× E0382): `prop_assert_eq!(fresh, ClientDiscoveryConfig::default())`
  moved `fresh` before the predicate assertions.
  `ClientDiscoveryConfig` derives `Clone` but not `Copy`
  (`pkgs/id/crates/id-sync/src/discovery_client.rs:36-37`) and
  `fresh_self_host()` is `Self::default()` (discovery_client.rs:55-57),
  so the comparison now uses `fresh.clone()`, leaving `fresh` live for
  `is_invite_only` / `subscription_count` / builder assertions.
- **discovery client xmod** (`xmod_112325_discovery_client_proptest.rs`,
  1× "no argument named `hosted`"): captured-identifier
  `format!("{hosted:?}")` nested inside `prop_assert!` cannot capture
  through the macro expansion. Hoisted to
  `let hosted_debug = format!("{hosted:?}");` and asserted on the
  binding — same oracle (`ClientDiscoveryConfig` derives `Debug`,
  discovery_client.rs:36).

Residual risk: none of the four suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline; runtime oracles were re-checked by reading
production as cited above. Compile/runtime/clippy proof is the parent's
verify dispatch.

## Round 40 fix-forward lane B — set fix12b40-id-sync-2 (PR #36606)

Verify-1 run 53154047300: all eight stems `TEST_RC=101`;
`CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors)
before clippy reached any id-sync test target — own-path clippy was
not observed in the log, so all eight suites were hardened test-side
(sibling `#![allow(clippy::unwrap_used, clippy::expect_used,
clippy::panic, missing_docs)]` on all eight; single-pattern matches
converted to let-else). No production code touched, no public API
widened, no assertions weakened. No local cargo/rustfmt on PATH;
proof is the parent's verify dispatch.

- **old_bytes** (`audit_20270101_0718_old_bytes_proptest.rs`):
  compile error E0716 at :48 — `blake3::hash(&bytes).as_bytes()`
  borrowed a temporary inside `prop_assert_eq!`. Production:
  `VerifiedRecord::digest()` returns `&[u8; 32]`
  (`pkgs/id/crates/id-sync/src/old_bytes.rs:79-81`), set from
  `*blake3::hash(bytes).as_bytes()` (old_bytes.rs:167). Fix: compare
  the copied arrays (`*record.digest()` vs
  `*blake3::hash(&bytes).as_bytes()`) — identical exact oracle.
- **listing** (`audit_20270101_0816_listing_proptest.rs`): 2× E0382
  partial moves — `prop_assert_eq!(direct.facts, …)` /
  `listing.facts` moved the non-`Copy` `ListingFacts`
  (`pkgs/id/crates/id-sync/src/listing.rs:66-75`) before
  `operator()` borrowed the listing (listing.rs:98-103). Fix:
  compare `&direct.facts` / `&listing.facts` against
  `&ListingFacts::Unbound`.
- **world_facts_pkarr**
  (`audit_20270101_0816_world_facts_pkarr_proptest.rs`): ran 5/6;
  `resolve_facts_refuses_duplicate_records_and_malformed_body`
  failed on the minimal `malformed_body = []` — the test's packet
  construction itself refused it. Production design: an empty body
  never reaches the resolver, because `txt_packet_multi` ensures
  every TXT record is non-empty
  (`pkgs/id/crates/id-sync/src/announcement_pkarr.rs:198`,
  ensure at :216). Fix: generate malformed bodies of 1..48 bytes
  (still too short to decode as `SignedWorldFacts`, refused in
  `resolve_facts` at
  `pkgs/id/crates/id-sync/src/world_facts_pkarr.rs:69-74`; duplicate
  `_idf` records refused at world_facts_pkarr.rs:61-65) and assert
  the empty-body refusal at packet construction explicitly.
- **rich_profile** (`audit_20270101_0908_rich_profile_proptest.rs`):
  compile error at :500 — `prop_assert!(matches!(…, FeatureDisallowed
{ .. }))` stringifies the struct-pattern braces. Bound the
  `matches!` to a named bool first (variant shape
  `pkgs/id/crates/id-sync/src/profile_negotiation.rs:766-772`;
  raised by `encode_rich_frame` at
  `pkgs/id/crates/id-sync/src/rich_profile.rs:530-538`). Latent
  runtime oracle errors fixed in the same pass:
  `InterpolationCadence::validate` (rich_profile.rs:91-117) requires
  `jitter_buffer_frames` in `1..=MAX_JITTER_BUFFER_FRAMES` (:109)
  but bounds `tick_rate_hz` only from below (`== 0` refused, :98) —
  there is no tick ≤ target rule. The valid-cadence strategy
  generated jitter 0 and the invalid-bounds test expected a fast
  tick to refuse (it only refused via the incidental jitter 0).
  Fix: valid jitter is `1..=MAX_JITTER_BUFFER_FRAMES`; invalid cases
  isolate one violation each (jitter 1); fast tick asserted valid;
  zero jitter asserted `InvalidCadence`.
- **dht_directory** (`audit_20270101_1010_dht_directory_proptest.rs`):
  7 compile errors — captured format arguments
  (`format!("{bad_kind}:{valid_name}")` etc.) cannot expand inside
  `prop_assert!`. Hoisted the four selector strings into `let`
  bindings above the assertions; same oracles against `validate`
  (`pkgs/id/crates/id-sync/src/dht/directory.rs:34-53`: known kinds,
  name 1–64 lowercase/digit/`-`/`_`).
- **journal_gossip_exchange**
  (`audit_20270101_1010_journal_gossip_exchange_proptest.rs`):
  2× E0308 — `GossipLog::publish` returns `Admitted`, not a bare id
  (`pkgs/id/crates/id-core/src/graph/journal_gossip.rs:337-339`;
  `Admitted::New(RecordId)` at :202-211), and `GossipLog::get`
  takes `RecordId` (journal_gossip.rs:280). Fix: destructure
  `Admitted::New(id)` with let-else (also asserting the publish was
  genuinely new, not a duplicate/refusal) and pass `id` to `get`.
- **relay_ingest** (`audit_20270101_1123_relay_ingest_proptest.rs`):
  ran 4/5; `basis_point_rates_are_bounded_and_consistent` failed
  `acc + rej <= 10_000` on saturating counters. Oracle error, not
  production: `total_received`/`total_refused` saturate
  (`pkgs/id/crates/id-sync/src/relay_ingest.rs:107-119`) and each
  rate is the floor share of that saturating total
  (relay_ingest.rs:130-151), so under saturation both shares reach
  10_000 at once — as the suite's own max-values test already
  asserts. Fix: assert the exact floor-share formulas, the
  `acc + rej <= 20_000` bound, `<= 10_000` only when the true
  (u128) total fits in u64, and the pure cases keyed on the other
  counters actually being zero (forwarded == saturating total no
  longer implies refusal 0).
- **profile_negotiation**
  (`audit_20270101_1224_profile_negotiation_proptest.rs`): compile
  errors at :198-200 — struct-pattern braces inside `prop_assert!`
  plus a nonexistent `NegotiationError::BelowMinProfile` variant.
  Production: the variants are `NoCommonProfile`
  (profile_negotiation.rs:711) and `DowngradeRefused(String)`
  (:714); selection reports no-common before the floor check
  (profile_negotiation.rs:1253-1267). A Thin hello to a Rich-only
  responder is therefore exactly `NoCommonProfile`; the downgrade
  refusal proper needs a common profile below the floor, so the
  test now also offers `[Thin, Rich]` with a Rich floor and asserts
  `DowngradeRefused(_)`. Latent runtime oracle error fixed in the
  same pass: the handshake frame round-trip sent `interest: None`
  with any QoS on every profile, but Thin frames must carry a
  `SingleRoom` interest scope and may not use `BulkBackfill`
  (profile_negotiation.rs:1003-1019). Fix: Thin uses
  `SingleRoom("room-1")` and downgrades generated `BulkBackfill` to
  `StateReliable`, asserting the decoded metadata matches exactly.

Residual risk: old_bytes/listing/rich_profile/dht_directory/
journal_gossip_exchange/profile_negotiation have not executed yet
(compile blocked verify-1) and own-path clippy remains unobserved
until a verify run gets past the id-grants baseline (#35382,
untouched per lane scope); compile/runtime/clippy proof is the
parent's verify dispatch.

## Round 40 fix-forward lane B — set fix12b40-id-sync-1 (PR #36605)

Verify-1 run 53154001077: the single stem
`audit_073744_meta_client_proptest` returned `TEST_RC=101` on a compile
error, and `CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382,
6 errors in `crates/id-grants`) before clippy reached any id-sync test
target — own-path clippy was not observed in the log. Test-side fix
only; no production code touched, no public API widened, no assertion
weakened. No local cargo run (heavy build; CI verify is the parent
lane) and rustfmt is not on PATH in this seat; proof is the parent's
verify dispatch.

### audit_073744_meta_client_proptest.rs (1 compile error)

- Failure: `error: invalid format string: expected '}', found 's'` at
  test :237 —
  `prop_assert!(matches!(ok, MetaResponse::Put { success } if success == put_ok))`.
  Without an explicit message, `prop_assert!` stringifies its condition
  into the failure format string, so the struct-pattern braces are
  parsed as format placeholders. This is a test-macro artefact, not a
  production defect: production's own tests assert the same shape with
  an explicit message, which suppresses the stringification
  (`pkgs/id/crates/id-sync/src/meta_client.rs:349-352`,
  `prop_assert!(matches!(expect_ok(MetaResponse::Put { success: flag }).unwrap(),
MetaResponse::Put { success } if success == flag), "expected the matching
MetaResponse variant")`).
- Change: replaced the `matches!` assertion with the `match` shape the
  neighbouring List/Find arms in the same file already use —
  `MetaResponse::Put { success } => prop_assert_eq!(success, put_ok)`,
  other variants fail with the variant rendered. Identical exact
  oracle (variant plus `success == put_ok`), better failure output.
  Production citations: `MetaResponse::Put { success: bool }` is
  `pkgs/id/crates/id-sync/src/protocol.rs:1133-1136`; `expect_ok`
  passes every non-`Error` response through unchanged and turns only
  `MetaResponse::Error { message }` (protocol.rs:1211-1214) into
  `bail!("{message}")` (`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`,
  `expect_ok`), which is exactly what both branches of
  `meta_requester_trait_composes_with_expect_ok` assert.
- Clippy hardening (own path unobserved, see above): added
  `missing_docs` to the file's existing
  `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`,
  matching the sibling-suite allow line hardened in round 39;
  `missing_docs = "warn"` is set in
  `pkgs/id/crates/id-sync/Cargo.toml:93` (`[lints.rust]`), and the
  verify clippy run uses `-D warnings`.
- Oracle alignment re-checked against current production (the suite
  has never executed — compile blocked verify-1):
  `MAX_RESPONSE_BYTES = 64 * 1024 * 1024` (meta_client.rs:31) and
  `META_RESPONSE_TIMEOUT = Duration::from_secs(45)` (meta_client.rs:34)
  as asserted; `capped_response_error(ReadToEndError::TooLong)` renders
  exactly `response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit`
  (meta_client.rs:58-64, `capped_response_error`); `MetaRequester::request`
  returns `MetaResponse::Error` as `Ok`, conversion only via `expect_ok`
  (meta_client.rs:37-43, trait doc); `MetaRequest::Put { filename, hash }`
  shape at protocol.rs:789-793 as recorded by the mock; empty-collection
  pass-through variants `List` (protocol.rs:1143), `Find` (:1163),
  `GetTags` (:1180), `SearchTags` (:1185), `ListPeers` (:1195) and
  `AbuseCounters { rows, policy }` (:1216-1223) all fall into
  `expect_ok`'s pass-through arm (meta_client.rs:49); brace-containing
  error messages survive verbatim because `bail!("{message}")`
  (meta_client.rs:48) formats the message as an argument, never as the
  format string; `decode_meta_exact` rejects trailing bytes with
  `trailing bytes after meta-protocol value ({} bytes)`
  (protocol.rs:519-526, `decode_meta_exact`), matching the
  round-trip/trailing-byte assertions for `List`/`Find`.

Residual risk: the suite has not executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline (#35382, untouched per lane scope);
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 41 fix-forward lane B — set fix12b41-id-worlds-1 (PR #36710)

Verify-1 run 53183007741: all five stems `TEST_RC=101` (compile failures, no
test ran); `CLIPPY_RC_id-worlds=101` stopped in dependency `id-grants` (lib)
on the pre-existing baseline (#35382: `redundant_feature_names`,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) —
not fixed here per lane scope, and clippy never reached these test files, so
own-path clippy was audited by hand against the crate lint set
(pedantic/nursery warn, `-D warnings`, `crates/id-worlds/Cargo.toml:180-181`).
Test-side fixes only; no production or API change, no assertion weakened
(one strengthened, below), no local cargo run (rustfmt `--check` on the five
files: clean).

### creator_dashboard_invariants_proptest.rs (3 errors)

- `garbage in "[^\{\[]{1,48}"`: `\{` / `\[` are not Rust string escapes
  (unknown-character-escape ×2, plus the cascading E0277 `str` size error).
  Made it a raw string, `r"[^\{\[]{1,48}"`, so the regex still excludes `{`
  and `[`. Oracle unchanged and aligned: `AuthorDashboard::from_json`
  (`crates/id-worlds/src/creator_dashboard.rs:479-485`) parses JSON and
  requires a top-level `schema_version`, which no input without `{`/`[`
  can supply, so `None` is the production truth. Author validation oracle
  re-checked: `DashboardBuilder::new` (creator_dashboard.rs:235-242)
  refuses anything `parse_hex::<32>` rejects (non-64-char, non-hex, or
  uppercase), and `finish(None)` on an empty builder yields
  `DASHBOARD_SCHEMA_VERSION` with zeroed totals (creator_dashboard.rs:289,
  312-331), round-tripping through `to_json`/`from_json`
  (creator_dashboard.rs:470-514).
- Clippy hardening: `out.push_str(&format!("{byte:02x}"))` →
  `write!(out, "{byte:02x}")` (`format_push_string` is warn at
  Cargo.toml:198; same form as landed
  `creator_dashboard_audit_233803_proptest.rs:18`), and the uppercase test
  now binds `lower` once instead of recomputing `to_hex_lower(&bytes)`.

### groups_worlds_invariants_proptest.rs (3 errors)

- E0423 `Key(key_bytes)`: `Key` is a plain type alias,
  `pub type Key = [u8; 32]` (`crates/id-events/src/groups/mod.rs:71`),
  re-exported at `id_worlds::groups` (`crates/id-worlds/src/groups/mod.rs:16-19`)
  — there is no tuple constructor. The actor is now `key_bytes` directly,
  and the unused `Key` import is dropped.
- E0599 `Role::Member` ×2: `Role` has no `Member` variant; the scopes are
  `Pull < Read < Write < Manage < Admin`
  (`crates/id-events/src/groups/mod.rs:76-87`). Strengthened rather than
  renamed: the empty-worlds test now asserts `!may_act` and `!holds_here`
  for **every** scope, which is the fail-closed contract of
  `Worlds::empty` / `may_act` / `holds_here`
  (`crates/id-worlds/src/groups/worlds.rs:85-92,117-140`); `projection`
  is `None` (worlds.rs:110-112), `authority` empty (worlds.rs:169-184),
  and `markers` the isolated/no-cross-write default
  (worlds.rs:42-46,67-72,190-192) — all unchanged.

### host_live_invariants_proptest.rs (3× E0603)

- `id_worlds::host::live` is private (`mod live;`,
  `crates/id-worlds/src/host.rs:55`); `HOST_KEY_NAME`, `HostCeilings`, and
  `WorldRunLimits` are re-exported at `id_worlds::host`
  (host.rs:58-61). Import and doc link now use the public path. Oracles
  re-checked: `HOST_KEY_NAME = "host.key"`
  (`crates/id-worlds/src/host/live.rs:516`), `HostCeilings::host()`
  (live.rs:187-191) over `WorldLimits::default()`
  (`crates/id-worlds/src/world/mod.rs:258-278`, all asserted fields > 0)
  and `RuntimeLimits::default()` total memory
  (`crates/id-caps/src/world_limits.rs:519-532`), and
  `WorldRunLimits::resolve(None, hard)` (live.rs:126-147) carries the
  hard native/total bounds through unchanged.

### world_coordinator_invariants_proptest.rs (3× E0603 + 1 masked)

- `id_worlds::world::coordinator` is private (`mod coordinator;`,
  `crates/id-worlds/src/world/mod.rs:37`); `Coordinator`,
  `CoordinatorError`, and `STUCK_THRESHOLD_MS` are re-exported at
  `id_worlds::world` (world/mod.rs:85-89). Import and doc link now use
  the public path.
- Masked behind the import error: `coord.cancel(&handoff_id, reason)`
  was missing the third argument. Production signature is
  `cancel(&mut self, handoff_id, reason, source_export_exists: bool)`
  (`crates/id-worlds/src/world/coordinator.rs:899-904`), and cancellation
  is refused when `source_export_exists` is true (coordinator.rs:908-912);
  the test's handoff was only started, never dispatched, so it now passes
  `false` — the caller's proof that no export exists. Remaining oracles
  re-checked: fresh `Coordinator::new` is empty with the given epoch
  (coordinator.rs:390-405), `register_owner` records region/epoch and is
  refused with `InvalidTransition` while a handoff is active
  (coordinator.rs:601-622), `start_handoff` requires a known owner and a
  different target region (coordinator.rs:665-695), a just-started
  handoff `can_cancel()`s, has age 0 at `requested_at`, and is never
  stuck before export (coordinator.rs:185-216), and
  `STUCK_THRESHOLD_MS = 60_000` (coordinator.rs:30).

### world_profile_invariants_proptest.rs (1× E0432 + 1 masked)

- E0432 `id_worlds::world_rich` does not exist. Production itself imports
  these types from id-sync (`crates/id-worlds/src/world_profile.rs:7-12`):
  `SyncState` from `id_sync::profile_negotiation` (variant `Stale` at
  `crates/id-sync/src/profile_negotiation.rs:236-243`) and
  `InterpolationCadence` from `id_sync::rich_profile`
  (`crates/id-sync/src/rich_profile.rs:77-87`). The test now imports from
  the same paths production uses (id-sync is already a dev-dependency,
  `crates/id-worlds/Cargo.toml:155`; cf. landed
  `world_profile_audit_004653_proptest.rs:3-6`).
- Masked behind the import error: `InterpolationCadence::default()` does
  not exist — the struct derives no `Default` and has no manual impl
  (rich_profile.rs:77-87). Added a `valid_cadence()` helper (60/60 Hz,
  100 ms extrapolation, jitter 2) inside the validated ranges of
  `InterpolationCadence::validate` (rich_profile.rs:91-117: target
  30..=60, tick > 0, extrapolation ≤ 500, jitter 1..=16), the same form
  as the landed audit suite. Oracles re-checked:
  `RichReplicaTracker::new` starts stale/empty at epoch/seq 0 with a zero
  digest (world_profile.rs:143-170), `remaining_asset_slots` starts at
  `MAX_CACHED_ASSETS` (world_profile.rs:16,271-273), and
  `should_interpolate_step` is `elapsed >= frame_interval_ms`
  (world_profile.rs:451-453; interval at rich_profile.rs:120-122), so
  `interval + extra` (extra ≥ 0) is always true and `0.0` always false.

Residual risk: none of the five suites has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run gets
past the id-grants baseline (#35382, untouched per lane scope);
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 41 fix-forward lane B — set fix12b41-id-store-2 (PR #36709)

Verify-1 run 53182959832: both stems returned `TEST_RC=101` on compile
errors — `audit_migration_record_20270101_164158_proptest` (4 errors)
and `audit_related_links_20270101_143239_proptest` (2 errors) — and
`CLIPPY_RC_id-store=101` on the id-core/id-grants baseline (#35382)
before clippy reached any id-store test target, so own-path clippy was
not observed. Test-side fix only; no production code touched, no
public API widened, no assertion weakened. No local cargo run (CI-first;
proof is the parent's verify dispatch).

Root cause (5 of 6 errors): without an explicit message, `prop_assert!`
stringifies its condition into the failure format string, so any brace
inside the condition — a `match` block, a `format!(" {}", …)`
placeholder, or a struct-variant pattern `{ .. }` — is parsed as a
format placeholder (`invalid format string: expected '}', found …`).
Fix shape in every case: bind the exact same boolean/string to a local
first, then `prop_assert!` the brace-free local. Identical oracle.

### audit_migration_record_20270101_164158_proptest.rs (4 compile errors)

- Sorted-properties assertion (test :171): the `windows(2).all(|w|
match … { … })` condition is now bound to `properties_sorted` before
  `prop_assert!(properties_sorted)`. Production oracle unchanged:
  `MigrationRecord::new` sorts by name,
  `properties.sort_by(|a, b| a.name.cmp(&b.name))`
  (`pkgs/id/crates/id-store/src/migration_record.rs:223`), so adjacent
  names are strictly ascending for the unique-name strategy.
- Spaced-digest assertion (test :178): `format!(" {}", rec.result_digest)`
  is now bound to `spaced_digest` first. Production oracle unchanged:
  `traces_result` is exact string equality,
  `self.result_digest == result_digest` (migration_record.rs:295-297),
  so a leading-space digest never traces.
- Sorted-differences assertion (test :397): same binding shape
  (`differences_sorted`). Production oracle unchanged:
  `compare_normalized` sorts with
  `differences.sort_by(|a, b| a.property.cmp(&b.property))`
  (migration_record.rs:337), and property names are unique per record,
  so adjacent differences are strictly ascending.
- Partial move (test :137, `E0382`): `prop_assert_eq!(denied_view.title,
None)` moved the `Option<String>` out of `denied_view`, which is
  borrowed again for JSON serialisation at :140. Replaced with
  `prop_assert!(denied_view.title.is_none())` — same exact oracle,
  no move. Production: denied readers get `title: None`
  (`SourceReference::reader_view`, migration_record.rs:100-115, denied
  arm :108-112; `ReaderSourceView.title: Option<String>` at :89 with
  `skip_serializing_if = "Option::is_none"` at :88, which is also what
  the following JSON-redaction assertions check).

### audit_related_links_20270101_143239_proptest.rs (2 compile errors)

- Variant assertions (test :282, :285):
  `prop_assert!(matches!(res, LinkResolution::Resolved { .. }))` and
  the `Dangling` twin are now bound to `is_resolved` /
  `is_dangling_variant` locals first. Production oracle unchanged:
  `LinkResolution::Resolved { target }` / `Dangling { target }`
  (`pkgs/id/crates/id-store/src/related_links.rs:669-684`);
  `resolve_link` returns `Resolved` iff `exists(&link.target)`, else
  `Dangling` (related_links.rs:709-720), and the test predicate is
  `PathRef`-only, matching the branch split. The adjacent
  `is_dangling()` assertions (production related_links.rs:696-698)
  are untouched.

### Clippy hardening (both files, own path unobserved)

- Added `#![allow(clippy::unwrap_used, clippy::expect_used,
clippy::panic, missing_docs)]` to both suites, matching the hardened
  sibling-suite allow line in this crate; `missing_docs = "warn"` is
  set in `pkgs/id/crates/id-store/Cargo.toml:92` (`[lints.rust]`),
  `unwrap_used`/`expect_used`/`panic` are denied at :113-115, and the
  verify clippy run uses `-D warnings`.

Residual risk: neither suite has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-core/id-grants baseline (#35382, untouched per lane
scope); compile/runtime/clippy proof is the parent's verify dispatch.

## Round 41 fix-forward lane B — set fix12b41-id-sync-3 (PR #36708)

Verify-1 run 53182909925: all three stems `TEST_RC=101` (compile errors;
no suite executed), `CLIPPY_RC_id-sync=101` on the id-grants baseline
(#35382, 6 errors: `redundant_feature_names`, `missing_const_for_fn`
persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) — clippy stopped in
the dependency and never reached these test files, so there are no
own-path clippy diagnostics in the log; own paths were audited by hand.
Test-side fixes only; no production code, no public API change, no
assertion weakened, no local cargo run (CI-first).

- **checked_json** (`gemini_r238_checked_json_proptest.rs`): 3× E0308.
  `parse_json_without_duplicate_keys` takes `text: &str`
  (`pkgs/id/crates/id-core/src/json_unique.rs:62-64`), not bytes, so the
  sibling/nested-array cases now pass `&valid` / `&invalid` instead of
  `.as_bytes()`. The invalid-UTF-8 case cannot reach that `&str` API at
  all; it now goes through the byte-oriented typed gate
  `from_slice_without_duplicate_keys::<serde_json::Value>`
  (json_unique.rs:197-205), which falls back to `serde_json::from_slice`
  on non-UTF-8 input and must refuse it — same assertion, correct door.
  Oracle alignment re-checked: duplicate keys are refused at every depth
  with the repeated key named (`duplicate JSON object key {key:?}`,
  json_unique.rs:163-167, per-object `seen` set at :160, so array
  siblings may share keys while a nested repeat fails; the
  unicode-escaped `"status"` collides after unescaping because keys are
  compared as decoded `String`s, :162); trailing tokens fail via
  `deserializer.end()?` (json_unique.rs:179-182); full-width
  `u128`/`i128` survive because validation discards its `Value` and the
  typed decode runs over the original text (json_unique.rs:197-205,
  contract at :19-25); `Reply` is `#[serde(tag = "status",
rename_all = "snake_case")]` (`pkgs/id/crates/id-sync/src/envelope_net.rs:40-57`),
  so the injected duplicate `"status"` key is exactly the tag key.
  Two >100-col lines rewrapped.
- **meta_client** (`gemini_r238_meta_client_edges_proptest.rs`): invalid
  format string at the `Put` assertion (`prop_assert!` stringifies its
  condition, so the struct-pattern braces break the format string) —
  bound the `matches!` to `is_put` first, same exact variant/flag
  assertion; `MetaResponse::Put { success }` shape at
  `pkgs/id/crates/id-sync/src/protocol.rs:1132-1136`. E0283 at the
  `DelTag` truncation check: `decode_meta_exact<T: DeserializeOwned>`
  (protocol.rs:519) cannot infer `T` from `.is_err()`, so it now reads
  `decode_meta_exact::<MetaResponse>(...)`; the same latent inference
  failure on the trailing-bytes check (masked in verify-1) got the same
  turbofish — trailing bytes are refused by the `rest.is_empty()`
  ensure at protocol.rs:520-526. The test doc already claimed `Delete`
  coverage the body never exercised; added the `Delete { success }`
  expect_ok + postcard round-trip (variant at protocol.rs:1147-1151,
  pass-through arm of `expect_ok` at
  `pkgs/id/crates/id-sync/src/meta_client.rs:46-51`). Oracles re-checked:
  `MAX_RESPONSE_BYTES = 64 * 1024 * 1024` (meta_client.rs:31),
  `META_RESPONSE_TIMEOUT = Duration::from_secs(45)` (meta_client.rs:34),
  `capped_response_error(TooLong)` renders `response too large: exceeds
the {MAX_RESPONSE_BYTES}-byte limit` (meta_client.rs:58-65), `Error`
  message preserved verbatim via `bail!("{message}")`
  (meta_client.rs:47-48), `List`/`Find`/`DelTag` shapes at
  protocol.rs:1142-1146, :1162-1166, :1172-1178 with `ListEntry` /
  `FindMatch` / `MatchKind` at protocol.rs:1117-1127, :642-656,
  :563-577; any proper prefix of a `DelTag` frame is a truncated
  postcard value and must error.
- **transfer** (`gemini_r240_transfer_edges_proptest.rs`): 1× E0382 —
  `prop_assert_eq!(fwd.clone(), fwd)` moved `fwd` before the `Debug`
  format. `TransferReceipt` derives `Debug, Clone, PartialEq, Eq` but
  not `Copy` (`pkgs/id/crates/id-sync/src/transfer.rs:71-88`); now
  binds `cloned = fwd.clone()` and asserts `&cloned == &fwd`, leaving
  `fwd` live. Oracles re-checked against transfer.rs:93-114:
  `outcome()` gives `already_present` precedence over `replaced`
  (:93-101, matching all four flag combinations as asserted),
  `pushed_bytes()` is `!already_present` (:105-107), `is_renamed()` is
  `source_name != dest_name` (:112-114, symmetric under swap).

Clippy hardening (own paths, unobserved in verify-1): added
`missing_docs` to each file's crate-level allow, matching sibling audit
suites (`missing_docs = "warn"` at
`pkgs/id/crates/id-sync/Cargo.toml:93`, verify clippy runs
`-D warnings`). Residual risk: no suite has executed yet (compile
blocked verify-1) and own-path clippy remains unobserved until a verify
run gets past the id-grants baseline (#35382, untouched per lane scope);
compile/runtime/clippy proof is the parent's verify dispatch.

## Round 41 fix-forward lane B — set fix12b41-id-sync-2 (PR #36707)

Verify-1 run 53182860971: all three stems `TEST_RC=101` (compile errors,
tests never ran), `CLIPPY_RC_id-sync=101` on the id-grants baseline
(#35382, 6 errors: `redundant_feature_names`, `missing_const_for_fn`
persist.rs:57,63, `nonminimal_bool` lib.rs:540,623) — clippy stopped in
the dependency and never reached the three id-sync test files, so there
are no own-path clippy diagnostics in the job log; own-path clippy was
audited by hand. Test-side fixes only; no production code, no public API
change, no assertion weakened or dropped, no local cargo run (CI-first).

- **fanout_answer** (`audit_20270101_1412_fanout_answer_proptest.rs`):
  2× E0507 cannot-move-out-of-index (test :149-150).
  `ProvenanceEntry::responder_signature` / `receipt_digest` are
  `Option<String>` — not `Copy`
  (`pkgs/id/crates/id-sync/src/fanout_answer.rs:112,115`) — so
  `prop_assert_eq!(answer.provenance[1].responder_signature, None)` tried
  to move out of the `Vec<ProvenanceEntry>` index. Fixed by comparing
  references (`&answer.provenance[1].responder_signature` vs `&None`,
  likewise `receipt_digest`), leaving `answer` live for the
  `generated_at` check. Oracle alignment: `record_answer` at or after
  the deadline records `HopStatus::Timeout` with empty results and both
  signature fields `None` at the deadline
  (fanout_answer.rs:304-311), exactly as asserted; classification,
  local-only, duplicate/unknown-peer, `finish` / `finish_at_limit`
  oracles re-checked against `is_answer` / `is_policy_exclusion` /
  `leaves_partial` (fanout_answer.rs:66-82) and `build`
  (fanout_answer.rs:371-448) — aligned, unchanged.
- **envelope_net** (`audit_20270101_1730_envelope_net_proptest.rs`):
  1× invalid format string (test :28). `prop_assert!` with no message
  stringifies its condition into the failure format string, so the
  braces of the `if is_applied { ... } else { ... }` condition broke it.
  Bound the verdict to a named bool first —
  `matches!((is_applied, &decoded), (true, Reply::Applied) | (false, Reply::Duplicate))`
  — then `prop_assert!(decoded_is_expected)`; same exact variant oracle.
  Production: `Reply` is internally tagged `status` with snake_case
  variant names (`pkgs/id/crates/id-sync/src/envelope_net.rs:41-57`:
  `Applied` :44, `Duplicate` :46, `Refused { message }` :48,
  `Retry { message }` :53), and `ENVELOPE_ALPN = b"/id-envelope/1"`
  (envelope_net.rs:35), matching the tag/round-trip/unknown-tag and
  ALPN assertions, which are unchanged.
- **meta_client** (`audit_20270101_1730_meta_client_proptest.rs`):
  4× invalid format string (test :39,42,45,49), same `prop_assert!`
  stringification artefact: the struct-pattern braces in
  `matches!(put, Ok(MetaResponse::Put { success: s }) if s == success)`
  (and the Delete/Rename/Get twins) were parsed as format placeholders.
  Bound each `matches!` to a named bool (`put_ok` / `del_ok` / `ren_ok`
  / `get_ok`) and asserted the bool; variant-plus-field oracles
  identical. Production: `MetaResponse::Put { success: bool }`
  (`pkgs/id/crates/id-sync/src/protocol.rs:1133-1136`),
  `Get { hash: Option<Hash> }` (protocol.rs:1138-1141),
  `Delete { success: bool }` (protocol.rs:1148-1151),
  `Rename { success: bool }` (protocol.rs:1153-1156); `expect_ok`
  passes every non-`Error` response through unchanged and turns only
  `MetaResponse::Error { message }` into `bail!("{message}")`
  (`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`), matching both
  proptests. Constants re-checked: `MAX_RESPONSE_BYTES = 64 * 1024 * 1024`
  (meta_client.rs:31), `META_RESPONSE_TIMEOUT = Duration::from_secs(45)`
  (meta_client.rs:34, so `as_secs() >= 1`), and
  `capped_response_error(ReadToEndError::TooLong)` renders
  `response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit`
  (meta_client.rs:58-64) — all as asserted, unchanged.

Clippy hardening (own paths unobserved, see above): added the
sibling-suite crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`
to all three files (the crate denies unwrap/expect/panic and warns
`missing_docs` / pedantic / nursery, `pkgs/id/crates/id-sync/Cargo.toml`
`[lints.clippy]` / `[lints.rust]`, and verify clippy uses
`-D warnings`), and rewrapped the >100-column lines in the fanout and
envelope suites. No other own-path lint pattern found by hand audit
(constant assertions and `prop_assert!(false, ...)` match landed
sibling suites, e.g. `audit_004813_envelope_net_proptest.rs:113`,
`audit_013253_meta_client_proptest.rs:261-264`).

Residual risk: none of the three suites has executed yet (compile
blocked verify-1) and own-path clippy remains unobserved until a verify
run gets past the id-grants baseline (#35382, untouched per lane scope);
oracles were re-checked by reading production as cited above but not
executed locally per lane rules. Compile/runtime/clippy proof is the
parent's verify dispatch.

## Round 42 fix-forward — set fix12b42-id-worlds-1 (PR #36747)

Verify-1: `TEST_RC_id-worlds_world_memo_shared_invariants_proptest=101`
(3 compile errors, tests never ran), `CLIPPY_RC_id-worlds=101` on
dependency baselines (`id-grants` 6 errors, `id-core` 42 errors; clippy
never reached the id-worlds test target, so no own-path clippy
diagnostics). Test-side fixes only; no production code, no public API
change, no assertion weakened or dropped, no local cargo run (CI-first).

Root cause, all in
`pkgs/id/crates/id-worlds/tests/world_memo_shared_invariants_proptest.rs`:

- 2× E0599 `VerificationPosture::default()` (test :89, :112): the enum
  has no `Default` impl — its variants are `AlwaysReconstruct`,
  `TrustedBuilder { .. }`, and `Quorum { .. }`
  (`pkgs/id/crates/id-core/src/memo_trust.rs:155-175`). Replaced with
  `VerificationPosture::AlwaysReconstruct` (trust no receipt,
  memo_trust.rs:156-157; `validate()` returns `Ok` for it,
  memo_trust.rs:187). Semantics preserved: both call sites assert
  refusal precedence that runs before posture is consulted —
  `admit_offer` returns `Refuse(Ineligible)` first and
  `Refuse(BadKey)` on an unparseable key second, only then calling
  `decide(posture, ..)`
  (`pkgs/id/crates/id-worlds/src/world_memo_shared.rs:135-147`).
- 1× invalid format argument (test :51): `prop_assert!` stringifies its
  condition into the failure format string, so the captured
  `format!("{valid}0")` inside the condition could not capture `valid`.
  Bound `let too_long = format!("{valid}0");` first, then asserted on
  `&too_long`; same 65-char-key rejection oracle (`parse_key` requires
  exactly 64 lowercase hex chars, world_memo_shared.rs:68-82).

Clippy hardening (own path unobserved, see above): replaced the four
`.expect(..)` extractions with the sibling-suite
`let Some(..) = .. else { return Err(TestCaseError::fail(..)) }`
pattern (cf. `world_memo_shared_key_bounds_proptest.rs`), since the
crate denies `expect_used`
(`pkgs/id/crates/id-worlds/Cargo.toml:184`, `[lints.clippy]`) and
verify clippy runs `-D warnings`. Oracle alignment re-checked:
`value_result` hashes output/next_snapshot with BLAKE3 and parses the
key via `parse_key` (world_memo_shared.rs:97-103); `shared_key`
partitions via `partition_key` and hex-encodes 32 bytes to 64
lowercase chars (world_memo_shared.rs:108-114); `sign_value` signs
`value_result` (world_memo_shared.rs:118-120); `audit_offer` returns
`None` only on a bad key (world_memo_shared.rs:162-169) — all as
asserted, unchanged.

Residual risk: the suite has not executed yet (compile-blocked in
verify-1) and own-path clippy remains unobserved until a verify run
gets past the `id-grants`/`id-core` baselines (untouched per lane
scope). Compile/runtime/clippy proof is the parent's verify dispatch.

## Round 42 fix-forward lane — set fix12b42-id-sync-1 (PR #36744)

Verify-1: both stems `TEST_RC=101` (compile errors, tests never ran),
`CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors:
`redundant_feature_names`, `missing_const_for_fn` persist.rs:57,63,
`nonminimal_bool` lib.rs:540,623) — clippy stopped in the dependency and
never reached the two id-sync test files, so there are no own-path
clippy diagnostics in the job log; own-path clippy was audited by hand.
Test-side fixes only; no production code, no public API change, no
assertion weakened or dropped, no local cargo run (CI-first).

- **b24_topology_probe** (`audit_164650_b24_topology_probe_proptest.rs`):
  1× E0277 (test :94). `let prober = res?;` inside `proptest!` requires
  `TestCaseError: From<ConfigError>`, but `ConfigError` is a plain
  `#[derive(Debug, Clone, Copy, PartialEq, Eq)]` enum with no
  `std::error::Error` impl
  (`pkgs/id/crates/id-sync/src/federation/slices/b24_topology_probe.rs:270-276`;
  `SelfProbe` :273, `ZeroDuration` :275). Fixed the same way every other
  fallible call in the suite already does:
  `res.map_err(|e| TestCaseError::fail(e.as_str()))?`, using the stable
  label from `ConfigError::as_str`
  (b24_topology_probe.rs:278-287). Oracle unchanged: self-probe and
  zero timeout/TTL still assert the exact `ConfigError` variants, and
  the success arm still asserts enabled / one peer / none in flight.
- **announcement_relay** (`audit_182509_announcement_relay_proptest.rs`):
  2× compile errors. (1) Invalid format string (test :223):
  `prop_assert!` with no message stringifies its condition into the
  failure format string, so the struct-pattern braces in
  `matches!(outcome, SinkOutcome::Unreachable { .. })` were parsed as
  format placeholders. Bound the verdict to a named bool
  (`is_unreachable`) and asserted the bool; same exact variant oracle.
  Production: `SinkOutcome::Unreachable { error: String }`
  (`pkgs/id/crates/id-sync/src/announcement_relay.rs:40-43`), produced
  only on transport error in `publish`
  (announcement_relay.rs:178-180), with 2xx → `Accepted`
  (announcement_relay.rs:172), 409 → `Stale`
  (announcement_relay.rs:173), other statuses → `Refused`
  (announcement_relay.rs:174-177) — exactly the status oracle asserted.
  (2) E0716 temporary dropped while borrowed (test :256):
  `format!(...).as_str()` passed straight into `prop_assert_eq!` in the
  `fetch_payloads` URL check. Bound `expected_url` to a `let` first and
  compared `expected_url.as_str()`; applied the identical fix to the
  twin temporary in the `publish` URL check, which the compiler had not
  yet reported. Production builds both URLs as
  `format!("{base}/{}", z32_encode(world_key))`
  (announcement_relay.rs:148-150, used at :164 and :200), and
  `fetch_payloads` gates on exact HTTP 200
  (announcement_relay.rs:191-213) — matching the asserted oracles,
  unchanged.

Clippy hardening (own paths unobserved, see above): added
`missing_docs` to the crate-level allow in both files (sibling-suite
form `#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`)
and rewrapped the >100-column lines in both suites. No other own-path
lint pattern found by hand audit.

Residual risk: neither suite has executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline (#35382, untouched per lane scope);
oracles were re-checked by reading production as cited above but not
executed locally per lane rules. Compile/runtime/clippy proof is the
parent's verify dispatch.

## Round 42 fix-forward lane — set fix12b42-id-sync-2 (PR #36745)

Verify-1: `TEST_RC_id-sync_audit_20270101_1829_registry_query_proptest=101`
(7 compile errors, tests never ran), `CLIPPY_RC_id-sync=101` on the
id-grants baseline (6 errors: `redundant_feature_names`,
`missing_const_for_fn` persist.rs:57,63, `nonminimal_bool`
lib.rs:540,623 — untouched by this branch, whose diff vs main is only
the test file; clippy stopped in the dependency and never reached this
suite, so own-path clippy was audited by hand). Test-side fixes only;
no production code, no public API change, no assertion weakened or
dropped, no local cargo run (CI-first).

- **registry_query** (`audit_20270101_1829_registry_query_proptest.rs`):
  4× "there is no argument named `seq`/`published_at`/`copy_age`/`bound`"
  (test :24-27): captured format args (`format!("seq {seq}")`) cannot be
  resolved when the format string is expanded from the `prop_assert!`
  macro. Bound each `rendered.contains(...)` verdict to a named bool
  first, then asserted the bool; needles identical. Oracle alignment:
  `StaleList` Display renders `registry list seq {} published at {} is
{}s old, older than the {}s announcement lifetime it contains; ...`
  from `list.seq`/`list.published_at`/`list.copy_age`/`bound`
  (`pkgs/id/crates/id-sync/src/registry_query.rs:184-192`), with
  `StaleList { list: ListFreshness, bound: u64 }`
  (registry_query.rs:176-182) and `ListFreshness` `Clone, Copy`
  (registry_query.rs:158-159) — exactly the four substrings asserted.
  3× E0382 borrow of moved value `listed`/`delisted`/`silent`
  (test :71-72): `Standing` derives `Clone, Debug, PartialEq, Eq` but
  not `Copy` (registry_query.rs:53-54), because `Delisted.reason` is a
  `String` (registry_query.rs:65-69), so
  `prop_assert_eq!(listed.clone(), listed)` moved each value before the
  distinctness checks. Fixed by cloning both sides of the reflexivity
  assertions (and `listed` in the `Listed != Silent` check), keeping
  every value live; variant-distinctness oracle unchanged (`Listed`
  registry_query.rs:56, `Delisted` :65, `Silent` :75). The
  `RowFreshness`/`ListFreshness` equality proptest was already aligned:
  both derive `Clone, Copy, Debug, PartialEq, Eq`
  (registry_query.rs:90-91 and :158-159), unchanged.

Clippy hardening (own path unobserved, see above): added the
sibling-suite crate-level allow (`clippy::unwrap_used`,
`clippy::expect_used`, `clippy::panic`, `missing_docs` — the crate
denies unwrap/expect/panic and warns `missing_docs` / pedantic /
nursery, `pkgs/id/crates/id-sync/Cargo.toml` `[lints.clippy]` /
`[lints.rust]`, and verify clippy uses `-D warnings`), plus
`clippy::clone_on_copy` for the deliberate `row.clone()` /
`list.clone()` on the `Copy` freshness types above. No other own-path
lint pattern found by hand audit.

Residual risk: the suite has not executed yet (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants baseline (untouched per lane scope); oracles
were re-checked by reading production as cited above but not executed
locally per lane rules. Compile/runtime/clippy proof is the parent's
verify dispatch.

## Round 42 fix-forward lane — set fix12b42-id-worlds-2 (PR #36748)

Verify-1: `TEST_RC_id-worlds_journal_io_audit_123035_proptest=101` (single
compile error, no test ran), `CLIPPY_RC_id-worlds=101` stopped in
dependencies — `id-grants` (lib) 6 errors, `id-core` (lib) 42 errors, no
diagnostic on this set's test path — so own-path clippy was audited by
hand. Test-side fix only; no production code, no public API change, no
assertion weakened, no local cargo run.

Root cause: `prop_assert!` with no message stringifies its condition
into the failure format string, so the struct-pattern braces in
`prop_assert!(matches!(entries.first(), Some(JournalEntry::Created {
world_id: w, .. }) if w == &world_id))` (test :92) failed with "invalid
format string: expected `}`, found `w`". Bound the `matches!` to a named
bool (`created_for_world`) first, then asserted the bool — the sibling
convention. The oracle is production truth: `Created { world_id, version
}` is the first-entry variant (`pkgs/id/crates/id-worlds/src/world/journal.rs:216-222`)
and a fresh journal gets exactly that header for the opened `world_id`
pushed as its first entry (`pkgs/id/crates/id-worlds/src/world_store/journal_io.rs:493-499`).

Oracle alignment re-checked for the whole suite (it has never executed):

- Exact binding: `world_bound_to_partition` requires plain journal +
  sidecar files and `version == 1 && world_id && jurisdiction` exact
  equality (journal_io.rs:301-319), so a different world or jurisdiction
  is unbound, as asserted.
- Invalid labels: `open_in_partition` rejects empty / >63-byte /
  non-`[a-z0-9-]` labels with "world partition unavailable" before
  `open_impl` runs (journal_io.rs:392-405), so no `journal.jsonl` is
  created — covering the empty, 64-72-byte, uppercase, underscore,
  slash, whitespace, and dot generators.
- Mismatched reopen: the stored sidecar must match version/world/
  jurisdiction exactly (journal_io.rs:249-266); a legacy journal (no
  sidecar, journal file present) is refused under a jurisdiction
  (journal_io.rs:268-270) and reads as unbound (journal_io.rs:307-309).
- Malformed sidecar: `JournalPartition` is `deny_unknown_fields`
  (journal_io.rs:194-199) and parse failure / `version != 1` both yield
  unbound (journal_io.rs:311-318), covering not-JSON, version 2,
  unknown-field, and empty payloads.
- Lock and cap: a second concurrent open fails the sibling-file
  `try_lock` with "already open" (journal_io.rs:162-186);
  `JOURNAL_ACK_BATCH_SIZE = 64` (journal_io.rs:28); a journal already
  over the cap still opens with history readable
  (journal_io.rs:341-346), so `open_with_max_bytes(.., 0)` returns the
  single `Created` entry.

Clippy hardening (own path unobserved, see above): added the
sibling-suite crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`,
derived `Debug` on `TempRoot` (`missing_debug_implementations`,
crates/id-worlds/Cargo.toml `[lints.rust]`), dropped the two identity
`.prop_map(|s| s)` closures in `invalid_label` (`redundant_closure`;
`prop_oneof!` boxes mixed `Just`/regex branches, cf. landed
`crates/id-caps/tests/xmod_cap_notice_props_145906z.rs`), and rewrapped
the one remaining >100-column line. No other own-path lint pattern
found by hand audit (no unwrap/expect/panic, casts, or constant
assertions; remaining `prop_assert!` conditions contain no braces).

Residual risk: the suite has never executed (compile blocked
verify-1) and own-path clippy remains unobserved until a verify run
gets past the id-grants/id-core baseline; compile/runtime/clippy proof
is the parent's verify dispatch.

## Round 42 fix-forward child fix lane — set fix12b42-id-sync-3 (PR #36746)

Series: `id-sync-r241-b31-peer-invariants-proptest-v1`. Verify-1 markers:
`TEST_RC_id-sync_gemini_r241_b31_peer_invariants_proptest=101` (3 passed,
1 failed: `absent_policy_is_always_denied`, minimal failing input
`op = CompletenessAuthority, dir = Outbound, now = 0`, left
`Deny(WrongDirection)` vs right `Deny(UnknownPeer)` at test :57) and
`CLIPPY_RC_id-sync=101`. Test-side fix only; no production code, no
public API change, no assertion weakened or dropped, no local cargo
run (CI-first).

- **absent-policy oracle** (`gemini_r241_b31_peer_invariants_proptest.rs`):
  the test asserted absent policy always denies as `UnknownPeer` for
  every operation/direction pair, but production `decide` checks
  direction before policy absence:
  `if direction != operation.direction()` returns
  `Decision::Deny(DenyReason::WrongDirection)`
  (`pkgs/id/crates/id-sync/src/federation/slices/b31_peer_classes.rs:297-299`),
  and only then does the absent/expired-policy branch return
  `Decision::Deny(DenyReason::UnknownPeer)` (b31_peer_classes.rs:300-302).
  Operation directions are fixed by `Operation::direction`
  (b31_peer_classes.rs:115-122): `AcceptData`,
  `CompletenessAuthority`, and `CrossTenantAccess` are `Inbound`
  (:117, :119); `SendData` and `QueryRelay` are `Outbound` (:118) —
  so e.g. `CompletenessAuthority`/`Outbound` is a wrong-direction
  denial even with no policy. Adapted the oracle to the exact
  production precedence: expected reason is `WrongDirection` when
  `dir != op.direction()`, else `UnknownPeer`, and asserted that exact
  reason via both the `Decision` equality and `deny_reason()` (plus
  `!is_allowed()` unchanged). This keeps the default-deny invariant
  for all pairs and pins the reason per pair rather than loosening to
  "any deny". The other three tests passed verify-1 unchanged
  (`gate_evidence_all_pass_has_zero_failures`,
  `unbounded_policy_in_force_at_all_timestamps`,
  `decision_helpers_are_mutually_exclusive`).

Clippy: `CLIPPY_RC_id-sync=101` is the pre-existing `id-grants`
dependency baseline, not this test file — clippy stopped compiling
`id-grants` (lib) with 6 errors (`redundant_feature_names` for
`test-support`; `missing_const_for_fn` at
`crates/id-grants/src/persist.rs:57,63`; `nonminimal_bool` at
`crates/id-grants/src/lib.rs:540,623`) and never reached the id-sync
test target, so there are no own-path clippy diagnostics in the log.
Per lane scope (test-side only, no production/API widening) the
id-grants baseline is untouched; own-path clippy for the edited test
was audited by hand (no new lint pattern: plain `if`/`else` reason
selection, existing crate-level allow for unwrap/expect/panic at
test :8 retained).

Residual risk: the fixed proptest has not been re-executed in this
lane (no local cargo, no verify dispatch per lane rules); the oracle
was re-derived by reading production as cited above. Compile/runtime/
clippy proof is the parent's verify dispatch, and clippy will remain
red until the id-grants baseline is fixed in its own lane.

## Round 43 fix-forward child fix lane — set fix12b43-id-worlds-1 (PR #36795)

Verify-1 run 53207702948: stem `world_spill_gate_invariants_proptest`
`TEST_RC=101` (compile, no test ran); `CLIPPY_RC_id-worlds=101` on the
id-grants baseline (#35382, ignored per lane scope) before clippy reached
this test target, so there are no own-path clippy diagnostics in the log.
Test-side fix only; no production change, no API widening, no assertion
weakened, no local cargo run (CI-first).

Root cause: single E0382 borrow-of-moved-value at test :60 —
`prop_assert_eq!(received, payload)` (test :49) moved the `Vec<u8>`
payload, which the deny-path `dispatch_spill(..., &payload, ...)` then
borrowed. Fixed by comparing slices, no clone and no allocation:
`prop_assert_eq!(received.as_slice(), payload.as_slice())` — the same
exact oracle (bytes received on Allow are exactly the payload), and
`payload` stays alive for the deny dispatch.

Oracle alignment (production citations,
`pkgs/id/crates/id-worlds/src/world/spill_gate.rs`):

- `dispatch_spill` (:243-255) takes `journal_copy: &[u8]`; on `Allow` it
  calls `send(journal_copy)` exactly once and returns `Ok(())`, on
  `Deny(reasons)` it never calls `send` and returns `Err(reasons.clone())`
  — exactly the allow-once / deny-never / reasons-preserved assertions.
- `SpillDeny::replay_lag` (:100-109) is
  `Some(required_position.saturating_sub(replayed_position))` for
  `ReplayPending` and `None` for `Residency`/`Lease`; the variant
  predicates are plain `matches!` (:82-95), so an empty
  `Residency(Vec::new())` is still residency.
- `SpillDecision::denial_reasons` (:126-131) is `&[]` on `Allow` and the
  reasons slice on `Deny`; `has_*_denial`/`has_replay_pending`
  (:134-152) are `any(...)` over that slice, matching the flag
  assertions in all three tests.

Clippy hand audit of the whole file (clippy never reached the target):
no other moved-then-borrowed values (`deny_reasons.clone()` feeds the
later exact `Err(deny_reasons)` assertion), no casts, no unwrap/expect/
panic, no constant assertions, no struct-pattern `prop_assert!` format
hazard; the slice comparison adds no clone for clippy to flag.

Residual risk: the suite has never executed (compile blocked verify-1)
and own-path clippy remains unobserved until a verify run gets past the
id-grants baseline; compile/runtime proof is the parent's verify
dispatch.

## Round 44 fix-forward lane B — set fix12b44-id-worlds-1 (PR #36831)

Verify-1 run 53216186578: 19 stems, 1 green (`sandbox_world_audit_proptest`),
18 `TEST_RC=101`. 16 stems were compile errors (tests never ran); 2 were
runtime proptest failures (`world_coordinator_edge`, `world_native_handoff_edge`).
`CLIPPY_RC_id-worlds=101` on the id-grants baseline (#35382: 6 errors in
`crates/id-grants/src/{lib,persist}.rs`); clippy died there and never reached
the own test files. Test-side fixes only; no production code, no API change,
no assertion weakened (two oracles corrected to production semantics, below).

Dominant compile class: `prop_assert!` stringifies its condition into a format
string, so struct-pattern braces / JSON braces inside the condition are
"invalid format string" errors. Fix per site: add an explicit
`"assertion failed"` message argument (the established sibling pattern, e.g.
`capacity_honesty_proptest.rs:254`), which stops the stringification. Sites:
account_charge_quota_resolution (JSON literals; production
`account_charge.rs:109` `from_json_str`), android_gestures_timing_refusal
(`TouchInput::Move { .. }` + `Refused { .. }` patterns; refusal strings at
`world_session/gesture.rs:1093`), capacity_honesty_audit_074828
(`Trend::Rising/Falling { .. }`, `capacity_honesty.rs:177`),
capacity_honesty_invariants (`ForecastStatus::Unavailable { .. }`,
`capacity_honesty.rs:231`), creator_endpoint_auth_optout
(`EndpointError::WrongRole { role }`, `creator_endpoint.rs:105,256`),
creator_growth_invariants (`GrowthError::MissingHeader/WrongWorld/
UnsupportedJournalVersion { .. }`, `creator_growth.rs:81,299`),
instance_pool_scaling_routing (`PoolError::PoolSaturated { .. }`,
`instance_pool/scaling.rs:134,327`), safety_transparency_invariants
(`TransparencyError::WrongWorld/UnsupportedJournalVersion { .. }`,
`safety_transparency.rs:256,397`), world_profile_asset_prefetch
(`WorldProfileError::RoomMismatch/EpochRegression { .. }`,
`world_profile.rs:29,303`).

Other compile fixes, per stem:

- account_charge_quota_resolution: pattern modifier placement
  `{ ref world: w }` -> `{ world: ref w }` (`ChargeResolutionError` at
  `account_charge.rs:463`, `resolve_charge_account` :488).
- creator_endpoint_auth_optout: E0716 `res.ok().as_ref()` temporary ->
  `res.ok()` compared directly; E0502 serialize-while-mutably-borrowed ->
  close each `as_object_mut` scope before `serde_json::to_string(&val)`.
- creator_growth_invariants / safety_transparency_invariants /
  safety_appeal_audit: E0382 partial move of a `String` field in
  `prop_assert_eq!` (`view.author`, `view.world_id`, `verified.{appellant,
action_hash,detail}`) -> compare by reference; the value is used afterwards
  (`view.world(..)`, `view.entries()`, `fact.appeal() == Ok(verified)`;
  `safety_appeal.rs:143` `verify`).
- kitty_graphics_gate_chunking: captured format args inside `prop_assert!`
  (`format!("i={qid};")` etc., 9 sites) -> positional args
  (`format!("i={};", qid)`); E0382 `parsed` moved by `prop_assert_eq!` then
  matched -> re-parse for the `fits_within` check (`encode_query` at
  `kitty_graphics.rs:375`).
- program_publish_state_key_fact: E0716 `version.to_string().as_str()`
  temporary -> bind `version_str` first (`record_key` at
  `program_publish_state.rs:163`).
- world_overload_edge: broken quoting `format!(""{}"", ..)` -> bind
  `expected_json = format!("\"{}\"", level.as_str())`
  (`world/overload.rs:123` `as_str`).
- world_overload_shedding_hysteresis: E0382 `report` moved by
  `prop_assert_eq!(controller.report(), report)` then borrowed -> compare
  `report_ref()` first and `&controller.report()` by reference.
- world_profile_roundtrip_bounds: E0382 `err`/`conflict` moved by
  `prop_assert_eq!` then matched -> compare `&err`/`&conflict` and match by
  reference (`world_profile.rs:29` `RoomMismatch`).
- world_session_hex_edge: unknown escape `\-` in the bad-char strategy string
  -> `\\-`; E0277 ambiguous `Some(Vec::new())` -> `Some(Vec::<u8>::new())`
  (`world_session/hex.rs:11` `decode_hex`).

Runtime oracle corrections (production semantics, assertion strengthened):

- world_coordinator_edge: `is_stuck` is `idle_ms > STUCK_THRESHOLD_MS`
  (`world/coordinator.rs:185-186`), strictly greater — at exactly
  `t1 + STUCK_THRESHOLD_MS` the handoff is NOT stuck (production's own test
  `coordinator.rs:2800-2801` pins this boundary). Test asserted stuck at the
  boundary; now asserts not-stuck at the boundary and stuck at boundary+1.
- world_native_handoff_edge: `HandoffFrame` is internally tagged
  (`#[serde(tag = "frame")]`, `deny_unknown_fields`,
  `world/native_handoff.rs:60-62`); serde does not enforce
  `deny_unknown_fields` for the unit variant `Ping`, so
  `{"frame":"ping","unexpected":true}` parses. The unknown-field rejection is
  now asserted on the struct variant `Complete` (same deny-unknown-fields
  oracle, on a variant where serde enforces it).

Verify-2 run 53217569789: 14/19 green, clippy-segment own paths 0 (only the
id-grants baseline). Remaining 5, fixed test-side:

- account_charge_quota_resolution: E0716 `res.ok().as_deref()` temporaries
  (masked in verify-1) -> bind `let ok = res.ok();` first.
- creator_endpoint_auth_optout: `serve_world` returns an owned
  `WorldDashboard`, so compare `Some(world.clone())`.
- kitty_graphics_gate_chunking: positional `format!` args inside
  `prop_assert!` are still stringified into the assertion format string ->
  add the explicit `"assertion failed"` message to those 8 sites.
- world_overload_edge: `json` moved by `prop_assert_eq!` then borrowed by
  `from_str(&json)` -> compare `&json`.
- capacity_honesty_audit_074828 (runtime): with `now < window_secs`
  (30 days, `capacity_honesty.rs:109`) both `window_start` and the test's
  `expired_ts` saturate to 0, so the "expired" sample is in-window
  (filter `capacity_honesty.rs:388-392`) and `samples_used` is 3, not 2.
  Constrain `now` above the window so the expired sample is genuinely
  out-of-window; oracle unchanged.

## Drive fix-forward lane B round 44 — set fix12b44-id-sync-2 (PR #36827)

Verify-1 run 53215959151 POISON: stripped-escape gate (#31894) failed on
`xmod_r125_b05_signer_binding_proptest.rs:144`, zero markers. That series
(`id-sync-audit-r125-b05-signer-binding-proptest-v3`) is carved/blocked in
set-results.json, its commit reverted off the branch, and it returns to the
fix-forward pool. Verify-1b run 53217489144 then gave real markers for the
remaining 6 stems: all `TEST_RC=101` (compile errors, tests never ran);
`CLIPPY_RC_id-sync=101` on the id-grants baseline (#35382, 6 errors in
`crates/id-grants/src/{lib,persist}.rs`) — clippy died there and never
reached the own test files, so own-path clippy cleanliness is by audit
against the crate lint set (pedantic/nursery warn, `-D warnings`) plus the
sibling-suite allow header added to each file. Test-side fixes only; no
production code, no API change, no assertion weakened.

- **old_bytes** (`audit_20261227_2117_old_bytes_proptest.rs`): 1x E0716 —
  `blake3::hash(&bytes).as_bytes()` temporary dropped while borrowed inside
  `prop_assert_eq!`. Fix: bind `let digest = blake3::hash(&bytes);` first.
  Oracle unchanged: production stores `digest: *blake3::hash(bytes)
.as_bytes()` and `digest()` returns `&[u8; 32]`
  (`pkgs/id/crates/id-sync/src/old_bytes.rs:79-81,165-169`); `verify_record`
  rejects oversize with `TooLarge` before profile dispatch (:135-143) and
  maps legacy verify failure to `Unverified` (:146-150).
- **fed_record_store** (`audit_20261230_2231_fed_record_store_proptest.rs`):
  7x unknown escape `\-` in proptest regex strategies (plus 3 cascade
  E0277/E0308 on the payload binding). Fix: raw strings `r"[a-z0-9_\-]..."`
  preserving the exact regex character classes. Oracles unchanged:
  `encode_envelope`/`decode_envelope` (:368/:394), `VersionRecord`
  codec (:444), `encode_stored_report`/`decode_stored_report` (:480/:503)
  and the report domain prefix `id-sync/record-store-report/v1` (:121) in
  `pkgs/id/crates/id-sync/src/federation/record_store.rs`.
- **bridge_http** (`audit_20261230_2327_bridge_http_proptest.rs`): 7x
  unknown escape `\-` (plus cascade E0277/E0599/E0658). Fix: raw regex
  strings, same character classes. Two oracle guards added, no assertion
  weakened: header name assumed != `x-other` (the planted first header, so
  first-match expectation is exact; `HttpResponse::header`
  `pkgs/id/crates/id-sync/src/bridge_http.rs:88`), and record ids assumed
  distinct because `b02_snapshot_wire` sorts stably by `record_id` only
  (:440-441), so reversal invariance is exact only for distinct ids.
  Bounds oracles re-checked: `B02_SNAPSHOT_MAX_TTL_MS` (:387),
  `B02_SNAPSHOT_MAX_BYTES` (:397), `MAX_LOG_POLL`/`log_poll_max`
  (:1425/:1433), `PullPosition::from(&Head)` (:304). Long lines wrapped.
- **announcement_relay** (`audit_232358_announcement_relay_proptest.rs`):
  1x unknown escape `\.` in the host regex (raw string fix, same class)
  and 14x "no argument named scheme/host/path" — captured format args
  inside `prop_assert!` cannot capture (verify-2 run 53218787870 proved
  positional placeholders inside `prop_assert!` fail the same way, since
  it stringifies its condition into a format string; the other 5 stems
  went `TEST_RC=0` there). Fix: bind each malformed URL to a `let` first,
  identical URLs and assertions.
  Oracles unchanged: `RelaySinks::new` trims trailing `/`, requires
  http/https, rejects query/fragment/userinfo/dot-segments and
  case-insensitive authority duplicates
  (`pkgs/id/crates/id-sync/src/announcement_relay.rs:85-140`);
  `succeeded`/`contested` truth table (:56-70); publish/fetch
  (:153/:222).
- **admission** (`xmod_r168_admission_proptest.rs`): 1x "no argument named
  `admission`" — captured `{admission:?}` inside `prop_assert!`. Fix: bind
  the Debug string first, same assertion. Oracles unchanged:
  `SYNC_DOMAIN = "id/sync"` (`pkgs/id/crates/id-sync/src/admission.rs:122`,
  carrier refusal :389), `BRIDGE_ADMISSION_DOMAIN = "id/bridge-batch"`
  (:440), `binding_id`/`allows_topic` (:565/:571).
- **b28_takeover_response** (`xmod_r168_b28_takeover_response_proptest.rs`):
  1x invalid format string — struct-pattern braces in
  `prop_assert!(matches!(exposure.status, RecordStatus::Quarantined
{ .. }))`. Fix: bind `matches!` to a named bool first, same exact
  variant assertion. Oracles unchanged: `Cause::server_hostile`
  (`pkgs/id/crates/id-sync/src/federation/slices/b28_takeover_response.rs:92`),
  `enroll_server` (:333), `decision` (:368), `declare` (:412),
  `revalidate` (:556). Long lines wrapped.

## Round 44 fix-forward lane B — set fix12b44-id-sync-1 (PR #36826)

Verify-1 run 53215904738: 1 stem `audit_123916_pio_proptest`
`TEST_RC=101` (compile error, tests never ran); clippy `CLIPPY_RC=101`
on the id-grants baseline (#35382) plus the same test compile error as
the only own path. Test-side fix only; no production change, no
assertion weakened.

- **audit_123916_pio_proptest.rs:17**: 2x "unknown character escape:
  `-`" — the proptest regex strategies `"[a-z0-9_\-/]{0,24}"` used a
  backslash escape Rust string literals do not allow. Fix: move the
  hyphen to the end of the character class, `"[a-z0-9_/-]{0,24}"`,
  where it is literal — identical generated alphabet (lowercase,
  digits, `_`, `/`, `-`, length 0..=24) for both `Interest` fields
  (`pkgs/id/crates/id-sync/src/pio.rs:56-61`).
- Oracle audit against production (`pio.rs`), unchanged: `read_cap_hash`
  length-prefixes capability bytes under a domain separator (:72-78);
  `bind_hash` length-prefixes namespace/topic and mixes the cap hash
  (:84-93), so distinct field splits / cap hashes do not collide;
  `overlap` filters announcements to the queried epoch, then sorts and
  dedups (:124-141), matching the sorted/symmetric/intersection and
  stale-epoch assertions; `reconcile` counts the root fingerprint
  round, prunes equal-fingerprint ranges, lists ranges at/below
  `leaf_size`, and caps prefix depth at 256 bits (:233-268), matching
  exact symmetric difference, one round for identical sets, leaf-size
  monotonicity, and the 255-bit shared-prefix case;
  `Fingerprint::EMPTY` is count 0 / zero xor (:158-162).

## Round 45 fix-forward lane B — set fix12b45-id-worlds-2 (PR #36907)

Verify run 53235312156: both stems `TEST_RC=101` (compile errors, tests
never ran); clippy `CLIPPY_RC=101` on the pre-existing baseline paths
(id-caps/id-store etc.), with no clippy finding in either stem file
beyond the same compile errors. Test-side fixes only; no production
change, no assertion weakened.

- **graph_pages_audit_144458_proptest.rs**: 2x "no argument named
  `term`" — captured `format!("unknown:{term}")` /
  `format!("names:{term}\n")` inside `prop_assert!`, which stringifies
  its condition into a format string and cannot capture. Fix: bind each
  malformed query to a `let` first, identical queries and assertions.
  1x E0382 borrow of moved `receipt`: `prop_assert_eq!(replay_ref,
receipt)` moved the `String` later borrowed for the early-finish
  replay. Fix: compare by reference, `prop_assert_eq!(&replay_ref,
&receipt)`, same equality oracle.
  Production citations (`pkgs/id/crates/id-worlds/src/world_native/
graph_pages.rs`): `Snapshot::pin` (:31) rejects control bytes and
  queries over 512 bytes (:32-35), unknown query kinds (:37-46),
  over-`max_rows` projections (:47) and duplicate IDs (:48-53), and
  content-addresses the ordered items (:54-61); `Journal::reference`
  (:161) is the replay receipt checked in `Session::open` (:188,
  receipt equality and grant/limit bounds :189-215); `Session::answer`
  (:236) binds cursors by context CID (:263-274), enforces item
  visibility (:283-288), exact recorded-page replay (:300-308) and the
  live-only `FRAME` (44 KiB, :15) bandwidth charge (:309-314), so
  replay bandwidth is zero; `Session::finish` (:364) rejects an
  unconsumed replay suffix or a failed session (:366-372).
- **spill_gate_audit_085102_proptest.rs**: 1x E0308 at `apply_renew` —
  the test passed `Some(expires_ms + 60_000)` but production takes a
  bare `u64` expiry. Fix: drop the `Some(..)`, same expiry value.
  Latent runtime failure fixed in the same pass (compile error masked
  it): the setup revoked `"primary"` from `WriteLease::bootstrap()`,
  whose holder is `DO_WRITE_LEASE_HOLDER` (`"do"`), so every case
  would have failed at `apply_revoke`. Fix: revoke
  `DO_WRITE_LEASE_HOLDER`, same epoch/position sequence.
  Production citations (`pkgs/id/crates/id-worlds/src/world/mod.rs`):
  `DO_WRITE_LEASE_HOLDER = "do"` (:846); `bootstrap()` holder/epoch 0
  (:1112-1119); `apply_revoke` requires the current holder and epoch
  `current + 1` (:1343-1356); `apply_grant` takes `Option<u64>` expiry
  (:1224-1229) while `apply_renew` takes bare `u64` and never moves
  expiry backwards (:1260-1287); `check_writer`/`is_expired`
  (:1168-1205) deny foreign holder, stale epoch, and
  `now_ms >= expiry`. Replay barrier
  (`pkgs/id/crates/id-worlds/src/world/spill_gate.rs`):
  `check_spill_admission` (:203) derives `required_position` from the
  last current-epoch Granted/HandedOff transition only (:213-223), so
  renewals do not move it; `SpillDeny::replay_lag` (:100-106) is
  `required - replayed`; `dispatch_spill` (:243-255) sends exactly
  once on Allow and never on Deny.

## Drive fix-forward lane B round 45 — set fix12b45-id-sync-3 (PR #36904)

Verify-1 POISON: the stripped-escape gate (#31894) failed on the carved
`id-sync-xmod-132856-envelope-proptest-v2` series, which was removed from
the set; the remaining stem `gemini_r246_meta_client_edges_proptest` has no
verify result yet. Audited that stem against production; two provable
compile mismatches fixed test-side only, no production code, no assertion
weakened:

- **Struct-pattern braces inside `prop_assert!`** (error round-trip):
  `prop_assert!` stringifies its condition into a format string, so
  `MetaResponse::Error { message: m }` in the condition is an "invalid
  format string" compile error (the round-44 dominant class). Fix: add the
  explicit `"assertion failed"` message argument, which stops the
  stringification; the exact variant + message oracle is unchanged.
  Production: `MetaResponse::Error { message }`
  (`pkgs/id/crates/id-sync/src/protocol.rs:1211`), `expect_ok` bails with
  exactly that message and passes other variants through
  (`pkgs/id/crates/id-sync/src/meta_client.rs:46-51`), so
  `err.to_string() == message` is exact, empty message included.
- **Uninferred generic in the truncation check**:
  `decode_meta_exact(&encoded[..cut]).is_err()` leaves the type parameter
  of `decode_meta_exact<T: DeserializeOwned>`
  (`pkgs/id/crates/id-sync/src/protocol.rs:519`) unconstrained — `is_err()`
  does not pin `T`, so this does not compile. Fix:
  `decode_meta_exact::<MetaResponse>(...)`, the sibling-suite pattern
  (e.g. `audit_20261229_0621_meta_client_proptest.rs:80`). Oracle
  unchanged: `decode_meta_exact` is `postcard::take_from_bytes` plus a
  trailing-bytes rejection (protocol.rs:519-528), and every proper prefix
  of an encoded `Error` frame (variant tag, length prefix, message bytes)
  is incomplete, so it must error.

Doc-only corrections, same file: the module doc claimed truncated `List`
frames and the list test doc claimed an empty-vs-single comparison; only
truncated `Error` frames and a single-entry `List` are exercised, so the
docs now say exactly that.

Remaining oracles audited unchanged against production:
`capped_response_error(ReadToEndError::TooLong)` is exactly
`"response too large: exceeds the {MAX_RESPONSE_BYTES}-byte limit"`
(meta_client.rs:58-64, cap at :31), matching both substring assertions;
`ListEntry { hash, name, origin, uploaded_at }` (protocol.rs:1118-1128)
inside `MetaResponse::List { items }` (protocol.rs:1143-1146) round-trips
through postcard/`decode_meta_exact`, including `uploaded_at` `None` /
`Some(0)` / `Some(u64::MAX)`, and `expect_ok` passes `List` through
(meta_client.rs:46-51). Own-path clippy audited against the crate lint set
(pedantic/nursery warn, `-D warnings` in verify) plus the sibling-suite
allow header already on the file; compile/runtime proof is the parent's
verify dispatch (this stem has never executed).

## Round 46 fix-forward lane — set fix12b46-id-store-1 (PR #36990)

Verify-1 run 53248270708: all three stems `TEST_RC=101` (compile errors
only; no test ran), clippy `101`. Test-side fixes only; no production
code changed, no public API widened, no assertion weakened. Verify not
dispatched by this lane; not merged; no local cargo run.

### audit_note_navigation_20270102_024812_proptest (1 compile error)

Failure: E0369 at line 371 — `prop_assert_eq!(result, Err(..))` where
`result: Result<NavGraph, NoteGraphError>`; `NavGraph` derives only
`Debug, Clone, Default`, no `PartialEq`
(`pkgs/id/crates/id-core/src/graph/navigation.rs:352-353`).

Fix: compare the error side, `result.err()` against
`Some(NoteGraphError::MissingReceiptTime(missing_hash))` —
`NoteGraphError` does derive `PartialEq`
(`pkgs/id/crates/id-store/src/note_navigation.rs:45-49`), and `Some(..)`
still proves the projection failed closed with exactly that event.
Premise unchanged: receipt times are resolved fail-closed for visible
notes/revisions (`note_navigation.rs:122-127`), visible-endpoint links
(`note_navigation.rs:128-132`), and visible talk posts
(`note_navigation.rs:149-151`), via `MissingReceiptTime(event)` at
`note_navigation.rs:435`.

Remaining oracles re-audited against production, unchanged: fork nodes
only for single-parent branch starts whose source has ≥2 children,
merge/create excluded, `EditedAs` stops before a merge
(`note_navigation.rs:272-340`); orphan/cyclic talk parents yield
`thread_root == None` and promote to `NodeKind::Post`
(`note_navigation.rs:356-366`, `:411-424`), threads ordered by
`(created_at, id)` (`navigation.rs:1068-1141`); duplicate active links
collapse to one `References` edge at the earliest receipt
(`note_navigation.rs:235-262`); actor `created_at` is the min over
visible revisions and visible talk posts only
(`note_navigation.rs:154-203`).

### audit_oidc_http_20270102_034111_proptest (1 compile error)

Failure: invalid format string at line 213 — message-less
`prop_assert!(ProviderEndpoints::parse("{\"issuer\":", ..).is_err())`;
proptest stringifies the condition into a format string and the JSON
brace breaks it (same cause as earlier rounds).

Fix: bind `let truncated_rejected = ..is_err();` first, then
`prop_assert!(truncated_rejected)`. Assertion unchanged: malformed JSON
is refused at `pkgs/id/crates/id-store/src/oidc_http.rs:65-68`.
Also converted five `format!("{}", value)` sites to `value.to_string()`
(identical `Display` output; `clippy::useless_format` under
`-D warnings`, own-path clippy still unobserved — see below).

Remaining oracles re-audited, unchanged: extra discovery keys ignored,
endpoints preserved verbatim (`oidc_http.rs:65-95`); exact issuer
equality, mismatch error "another issuer" (`oidc_http.rs:76-78`);
missing/non-string required field error names the field
(`oidc_http.rs:69-75`, fields read in issuer/authorization/token/jwks
order at `:76-85`); insecure token/JWKS refused with "https URL"
(`oidc_http.rs:86-93`), loopback `http` (127.0.0.1/localhost/[::1])
accepted by `secure_url`
(`pkgs/id/crates/id-store/src/oidc_relying_party.rs:117-134`);
`discovery_url` trims trailing slashes (`oidc_http.rs:98-103`);
insecure issuer refused before network I/O (`oidc_http.rs:141-143`);
`Debug` redacts the secret to `".."` (`oidc_http.rs:114-122`); `jwks()`
serves the second call from cache within `JWKS_CACHE_TTL`
(`oidc_http.rs:36`, `:200-214`). The loopback stub mirrors production's
own stub test (`oidc_http.rs:415-472`).

### audit_tags_20261230_143317_proptest (2 compile errors)

Failure: 2× E0382 use of moved `s` at lines 67-68 —
`prop_assert_eq!` takes operands by value, so `s` moved into the
`format!("{tv}")` comparison, then again into `display_lossy()`,
leaving nothing for `s.into_bytes()`.

Fix: `s.clone()` in the first two comparisons; the final
`tv.into_bytes() == s.into_bytes()` keeps the move. Oracles unchanged:
UTF-8 `TagValue` displays as itself (`pkgs/id/crates/id-store/src/tags.rs:142-149`),
`display_lossy` is the lossy UTF-8 rendering (`tags.rs:106-108`),
`into_bytes` returns the stored bytes (`tags.rs:101-103`).

Latent flake fixed in the same pass: `meta_doc_multi_subject_isolation_and_transfer`
generated its key from `safe_token()`, which can produce the literal
`created`/`modified`; the singleton-count assertions would then count
the generated tag too. Added
`prop_assume!(key != "created" && key != "modified")`. Production:
`set_created` adds `created` only if absent (`tags.rs:1960-1969`),
`set_modified` retains-out then re-adds `modified` (`tags.rs:1972-1979`)
— the singleton premise holds only for a non-reserved generated key.

Remaining oracles re-audited, unchanged: truncation walks back to a
char boundary (≤3 bytes for a 4-byte char) and appends `...`
(`tags.rs:111-124`); continuation-byte values are binary, display
`<binary N bytes>`, truncate to `"..."` (`tags.rs:142-149`, `:111-124`);
`TagEvent` is internally tagged with `None` values omitted
(`tags.rs:350-401`); search-query composition/errors per
`parse_search_query`/`parse_single_term` (`tags.rs:1596-1700`);
`MetaDoc`/`MetaTag` optional-field omission and round-trip
(`tags.rs:1854-1888`); transfer/archive/internal-tag helpers
(`tags.rs:1920-1922`, `:1981-2002`).

### Clippy

`CLIPPY_RC_id-store=101` on pre-existing dependency lints only, before
any own-path file was checked: `id-grants` redundant feature name
`test-support`, `id-core` `qr.rs:108` ifs-as-logical-ops and
`qr.rs:810`/`:1045` chunks-exact-to-as-chunks. No diagnostic named any
of the three test files; own-path clippy remains unobserved until a
verify run gets past that baseline. The `useless_format` conversions
above are the one own-path lint found by eye.

Residual risk: none of the three suites has executed yet (compile
blocked verify-1); compile/runtime/clippy proof is the parent's verify
dispatch.

Fix commit: this commit (SHA in the set-directory copy of this file).

## Drive fix-forward lane B round 46 — set fix12b46-id-sync-2 (PR #36989)

Verify-1 run 53248255853: stem
`audit_20270102_0212_b19_signed_receipt_proptest` `TEST_RC=101`
(2 passed, 1 failed), clippy 101. Test-side fixes only; no production
code changed, no public API widened. Verify not dispatched by this
lane; not merged.

- **Presence test generated an unrelated payload digest**:
  `presence_response_matches_check_presence_and_rejects_mismatch`
  panicked on `check_presence(&body, &content).is_ok()` (minimal input
  `content = []`, `payload_digest = [0; 32]`). Production
  `check_presence` requires both
  `payload_digest(content) == body.payload_digest` and
  `presence_response(&challenge, content) == response`
  (`pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs:359-373`,
  conjuncts at `:367-368`), and `Issuer::verify_present` issues exactly
  that pairing (`b19_signed_receipt.rs:504-515`, digest at `:515`).
  Fix: drop the independent `payload_digest` generator and set
  `payload_digest: payload_digest(&content)` using the already-public
  helper (`pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs:90`,
  sibling-suite pattern in `audit_0109_b19_signed_receipt_proptest.rs`).
  Kept the wrong-response rejection and added the symmetric
  wrong-digest rejection (one flipped byte off the correct digest) so
  both conjuncts stay covered; `bad_body` spreads `..body.clone()`
  (`ReceiptBody` derives `Clone`, `b19_signed_receipt.rs:146`) so
  `body` remains for the second case. The other two tests passed in
  verify-1 and are unchanged.

Clippy in the same run failed on a pre-existing dependency lint, not
this test file: `clippy::redundant_feature_names` on the
`test-support` feature, `could not compile id-grants (lib)` under
`-D warnings`. This set's only change off main is the one test file,
so the lint is not introduced here; renaming a production crate
feature is out of scope for this test-side lane. The clippy run
stopped at `id-grants`, so this test file was not itself
clippy-checked in verify-1; audited by inspection instead. No local
cargo run (CI-first; verify dispatch is the parent lane's).

## Drive fix-forward child fix lane — set fix12b46-id-sync-1 (PR #36987)

Verify-1 run 53248241006: stem `audit_033038_transfer_proptest`
`TEST_RC=101` (1 compile error, no test ran); `CLIPPY_RC_id-sync=101`
stopped in dependency `id-grants` (lib) on the pre-existing baseline
`clippy::redundant_feature_names` ("test-support" feature) before clippy
reached the id-sync test target — not fixed here per lane scope.
Test-side fix only; no production code changed, no public API widened,
no assertion weakened. Verify not dispatched by this lane; not merged.
No local cargo run (CI verifies).

- **audit_033038_transfer_proptest** (test :162): `error: there is no
argument named base` from `prop_assert!(!format!("{base:?}").is_empty())`
  — `prop_assert!` stringifies its condition into a format string, and
  `format_args!` cannot capture variables when the format string is
  expanded from a macro. Fix: bind `let rendered = format!("{base:?}")`
  first, then `prop_assert!(!rendered.is_empty(), "…")` — same assertion.
  Production premise unchanged: `TransferReceipt` derives `Debug`
  (`pkgs/id/crates/id-sync/src/transfer.rs:72-73`), so the rendering is
  non-empty.

Oracle re-check against production (all unchanged, aligned):
`outcome()` prioritizes `already_present` over `replaced`
(`transfer.rs:93-101`); `pushed_bytes()` is `!already_present`
(`transfer.rs:105-107`); `is_renamed()` is `source_name != dest_name`
(`transfer.rs:112-114`); `TransferOutcome::as_str` labels are
`copied` / `already_present` / `replaced` (`transfer.rs:62-69`);
`TransferOutcome` derives `Hash` (`transfer.rs:49`) and
`TransferReceipt` derives `Clone, PartialEq, Eq` over all six fields
(`transfer.rs:72-88`), matching the clone/field-sensitivity properties.
Own-path clippy audited by hand (clippy never reached the file): no
`unwrap`/`expect`/`panic`, no casts, no redundant clones (each clone
feeds a later assertion), no other `prop_assert!` format-string hazard.

## Drive fix-forward lane B — set fix12b47-id-sync-2 (PR #37060)

Verify run 53260254010 (tag r47sync2v1): stem
`audit_20270102_0521_b01_key_lifecycle_proptest` `TEST_RC=101`
(6 compile errors, no test ran); `CLIPPY_RC_id-sync=101`, own-path
clippy error path was this test file, and clippy also stopped in
dependency `id-grants` (lib) on the pre-existing baseline
`clippy::redundant_feature_names` ("test-support" feature, baseline
#35382) — not fixed here per lane scope. Test-side fix only; no
production code changed, no public API widened, no assertion weakened.
No local cargo run (CI verifies).

- **audit_20270102_0521_b01_key_lifecycle_proptest** (test :16, :25-32):
  `error: expected identifier, found reserved keyword gen` (plus five
  `expected expression` uses) — `gen` is a reserved keyword in the
  current Rust edition, so `let gen = KeyGeneration { … }` does not
  parse. Fix: rename the binding `gen` to `generation` at the
  definition and all five uses; assertions unchanged. Production
  premise unchanged: `KeyGeneration::covers` is the half-open window
  `at >= valid_from && valid_until.is_none_or(|until| at < until)`
  (`pkgs/id/crates/id-sync/src/federation/slices/b01_key_lifecycle.rs:73-75`),
  `is_current` is `valid_until.is_none()` (`b01_key_lifecycle.rs:291-293`),
  `is_expired_at` / `remaining_validity_at` match the asserted forms
  (`b01_key_lifecycle.rs:297-306`), `enroll` pushes generation 1 with
  `valid_from: at, valid_until: None` and rejects a second enroll with
  `LifecycleError::AlreadyEnrolled` (`b01_key_lifecycle.rs:175-192`),
  and `active_generations_at` collects generations whose window covers
  `at` (`b01_key_lifecycle.rs:331-337`), so `[1]` at the enroll time.

## Drive fix-forward lane B — set fix12b48-id-store-1 (PR #37202)

Verify run 53282016126 (tag r48store1v1): both stems `TEST_RC=101`
(1 compile error each, no test ran); `CLIPPY_RC_id-store=101` stopped
in dependencies — `id-grants` (lib) `clippy::redundant_feature_names`
("test-support" feature, baseline #35382) and `id-core` (lib) 8 errors
in `cbor_date.rs` / `qr.rs` — pre-existing baseline, not fixed here per
lane scope, and clippy never reached these test files. Test-side fix
only; no production code changed, no public API widened, no assertion
weakened. No local cargo run (CI verifies).

- **audit_grant_store_20270102_074942_proptest** (test :263):
  `error: invalid format string: expected \`}\`, found \`.\``—`prop_assert!`stringifies its expression into a format string, so the struct-pattern
rest`ForeignRoot { .. }`inside it does not parse. Fix: hoist the`matches!`into`let update_is_foreign_root = …;`(same pattern as the`save_matches`/`is_duplicate_refusal`hoists already in this file)
and`prop_assert!(update_is_foreign_root)`. Production premise
unchanged: `ForeignRoot { owner, grant }`
(`pkgs/id/crates/id-store/src/grant_store.rs:64-70`, Display
grant_store.rs:85-88 naming owner and grant); `save`writes via`write_set`in one transaction (grant_store.rs:166-171) and`update`applies the change then`write_set`before commit, early return
dropping the transaction uncommitted (grant_store.rs:181-201);`check_roots` refuses a root (`parent.is_none()`) whose issuer is not
the owner with exactly that variant (grant_store.rs:224-236), so a
foreign root inserted through `update` is refused and the stored row
  is left as it was.
- **audit_removal_visibility_20270102_064752_proptest** (test :97):
  `error[E0382]: borrow of partially moved value: rec` —
  `prop_assert_eq!(rec.content_id, content_id)` moves the `String`
  field out of `rec`, then `rec.visibility()` at :102 borrows the
  partially moved record. Fix: borrow both sides,
  `prop_assert_eq!(&rec.content_id, &content_id)`; assertion unchanged.
  Production premise unchanged: `content_id: String`
  (`pkgs/id/crates/id-store/src/removal_visibility.rs:68-70`), `kept`
  sets `concurrent_with_removal: true` and `hide: None`
  (removal_visibility.rs:89-101), so `visibility()` — `Hidden` exactly
  when concurrent and a hide directive is present
  (removal_visibility.rs:109-115) — is `Visible` and `is_visible()`
  (removal_visibility.rs:118-120) is true, as asserted.

Own-path clippy audited by hand for both files (clippy never reached
them): no `unwrap`/`expect`/`panic`, no `as` casts, no other
`prop_assert!` brace/format hazards (the remaining struct-pattern
`matches!` uses are already hoisted into bindings), and no other
move-then-borrow sites (other `prop_assert_eq!` moves are last uses or
already borrowed).

Round 2 (cascade verify run 53286775437, tag cascade-r48store1):
removal_visibility green; grant_store 5/6, the one failure
`save_load_and_disk_reopen_preserve_roots_revocations_and_consumed_snapshots`
at test :145, left `true` right `false`, minimal
`revoke_standing=false, consume_once=true`. Test oracle error, not
production: the test asserted
`is_live(&once_id, AUDIT_NOW) == !consume_once`, but `is_live` is
lineage-only — present, unrevoked, unexpired — and its doc states
whether a `snapshot_once` grant's snapshot was served "is a separate
question ([`GrantSet::authorize`] answers it per access)"
(`pkgs/id/crates/id-grants/src/lib.rs:575-584`; `lineage_valid` /
`valid_root` check only revocation and expiry, lib.rs:586-590 and
:550-573, and `SnapshotOnce` never expires, lib.rs:310-315).
Consumption is recorded by `consume_snapshot` into the `consumed` set
(lib.rs:490-499) and enforced by `authorize_where` (lib.rs:615-637,
consumed check :626-627, lowest-id allowing grant named) and counted
by `live_count` (lib.rs:536-548, "unrevoked lineage, unexpired, and
unconsumed") / `consumed_count` (lib.rs:530-532) / `revoked_count`
(lib.rs:524-526). Fix, test-side only, no assertion weakened: the
never-revoked once grant now asserts `is_live == true` unconditionally,
plus exact `revoked_count` / `consumed_count` / `live_count`
(`!revoke + !consume`) oracles, and the previously
both-flags-only `authorize == Deny` check is now the exact decision
for every flag combination — `Allow(once)` while unconsumed
(`-once` sorts before `-stand`), else `Allow(standing)` while
unrevoked, else `Deny`. No production code, no API change, no local
cargo run (CI-first; proof is the parent's verify).

## Round 49 fix-forward lane — set fix12b49-id-worlds-1 (PR #37301)

Verify-1 run 53295056479: all four stems `TEST_RC=101`,
`CLIPPY_RC_id-worlds=101` (clippy stopped on the id-grants baseline
`test-support` feature-name error before reaching id-worlds test
targets, so own-path clippy was unobserved; hardening below is static).
Test-side fixes only; no production code, no public API change, no
local cargo (CI-first; proof is the parent's verify dispatch).

- **graph_reads_scalar** (`graph_reads_scalar_invariants_20270102_024917_proptest.rs`):
  all 5 tests failed at "descriptor construction failed" on the first
  case. Test bug: `make_descriptor` swapped the `label`/`format`
  arguments to `id_core::portable_graph::file(hash, size, label,
  sources, format)` (`pkgs/id/crates/id-core/src/portable_graph.rs:155`),
  passing `"payload"` as the format, but `check_file` only accepts
  `"bytes" | "text" | "json" | "record"` (portable_graph.rs:95), so
  `file()`'s internal `validate` always errored. Fix:
  `file(&content, size_u64, "payload", &[], "bytes")`. Remaining oracles
  re-checked statically against
  `pkgs/id/crates/id-worlds/src/world_native/graph_reads/scalar.rs`:
  descriptor-or-content grant object (:60), utf8/base64 encoding choice
  (:128-131, payloads here ≤512 B so the 61,000-byte JSON cap never
  binds), negative outcomes `not_found`/`bad_content`/`unavailable`
  with bandwidth 0/size/size (:202-214), oversize
  output/in_flight/object refusing as `result_too_large` before fetch
  (:191-196), bad-SHA/revoked/effects-out-of-1..=256 grant refusal in
  `Binding::checked` (:32-56), and replay binding equality refusing
  policy drift / inactive grants (:148-152).
- **instance_persistence** (`instance_persistence_invariants_20270102_040551_proptest.rs`):
  compile-blocked, 17 errors. (1) 16× "there is no argument named
  `host`/`port`/`seg`/`bad_scheme`" at :267-273 — `prop_assert!`
  stringifies its condition into a format string, so captured
  identifiers inside a nested `format!` do not resolve. Fix: bind each
  of the seven rejection URLs to a named `let` first, then assert;
  assertions unchanged. The rejection set itself matches
  `validate_hosted_backup_url`
  (`pkgs/id/crates/id-worlds/src/instance_persistence/mod.rs:482-542`:
  backslash/control rejection :484-494, scheme gate :500-510, userinfo
  :510-515, query/fragment :516-522, non-loopback cleartext :528-540;
  loopback incl. upper-case `LOCALHOST` via lower-casing :529-531;
  trim + trailing-slash normalization :483). (2) E0382 borrow of moved
  `preserved` at :172 — the `match preserved` consumed the non-`Copy`
  policy before `policy_to_pool_class(&preserved, ..)`; fix computes
  `back` before the match. Oracle matches production:
  `pool_class_to_default_policy` blank-reason/zero-actor fallbacks
  (mod.rs:155-172) and `policy_to_pool_class` pinned
  `permanent:{instance_id}` (mod.rs:124-129). Remaining never-executed
  oracles re-checked statically: ownership scope mapping (mod.rs:54-63,
  :72-108), interval floor/saturate conversions (mod.rs:118-122,
  :142-151), scheduler epoch fencing incl. zero-epoch
  `StaleWriteEpoch{0,1}` and per-instance isolation (mod.rs:238-258,
  unseen-instance `is_due` :272-274), receipt `deny_unknown_fields`
  round-trip (mod.rs:561-577).
- **world_fixture** (`world_fixture_invariants_20270102_050708_proptest.rs`):
  compile-blocked, 1 error: E0382 borrow of partially moved `d` at
  :323 — `prop_assert_eq!(d.second, ...)` moves the `Option<Value>`
  field (`Divergence.first`/`second: Option<Value>`,
  `pkgs/id/crates/id-worlds/src/world_fixture.rs:185-188`) before
  `d.to_string()`. Fix: borrow both sides for `first` and `second`
  (`&d.first` vs `&Some(...)`); assertions unchanged, and the rendered
  form is `Display for Divergence` (world_fixture.rs:190-203).
  Never-executed oracles re-checked statically: encode/decode
  round-trip and window rules (world_fixture.rs:305-337, `check_window`
  :847-886 — complete starts at 1 and reaches head, partial may end
  early, host `System` events skipped), blank-line/unknown-version/
  duplicate-key rejection (world_fixture.rs:717-733, :765-767),
  `sequence()` host-zero (world_fixture.rs:93-100), `check_module`
  missing/mismatched hash (world_fixture.rs:360-371; bogus hash is
  non-hex `[g-z]{8,24}` so it can never equal a module digest),
  `first_divergence` smallest-differing-key and extra-step
  `<records>` (world_fixture.rs:236-302), `is_deterministic` iff no
  divergence (world_fixture.rs:221-226), constants
  (world_fixture.rs:25-36).
- **world_line** (`world_line_invariants_20270102_040551_proptest.rs`):
  7/8 passed; `resolve_splits_into_clause_and_rejects_missing_sides`
  oracle error, minimal `thread="0"`: the test expected
  `/resolve 0 into   ` to be the usage error, but production trims the
  argument before splitting on `" into "`
  (`pkgs/id/crates/id-worlds/src/world_line.rs:236-238`), so a trailing
  bare `into` has no target side to split on and falls through to the
  space-bearing thread name (world_line.rs:251-256):
  `Resolve { thread: "0 into", into: None }`. Fix adapts the oracle to
  that design and adds the actual blank-argument usage case
  (`/resolve   ` → usage, world_line.rs:257-260); the split-with-both-
  sides and bare-thread assertions are unchanged.

Clippy hardening (own paths, since clippy never reached them): all
four files now carry the sibling audit-proptest crate-level
`#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`.
Residual risk: instance_persistence and world_fixture suites have
never executed (compile-blocked in verify-1), the scalar suite never
got past descriptor construction, and own-path clippy remains
unobserved until a verify run gets past the id-grants baseline; proof
is the parent's verify dispatch.
## Drive fix-forward R49 — set fix12b49-id-store-1 (PR #37299)

Verify-1 run 53295013283: all 6 stems `TEST_RC=101`, every one a test-file
compile error (no test ran); `CLIPPY_RC_id-store=101` stopped in
dependencies — `id-grants` (lib) `clippy::redundant_feature_names`
("test-support" feature) and `id-core` (lib) 8 errors in `cbor_date.rs` /
`qr.rs` — pre-existing baseline, not fixed here per lane scope, and clippy
never reached these test files. Test-side fix only; no production code
changed, no public API widened, no assertion weakened. No local cargo run
(CI-first; proof is the parent's verify). Own-path clippy audited by hand
for all six files: no `unwrap`/`expect`/`panic`, no `as` casts, and no
remaining `prop_assert!` brace/format-capture hazards or move-then-borrow
sites beyond the ones fixed below.

- **audit_095132_app_graph_sync_pass7_proptest** (8 errors): six
  `invalid format string: expected }` at test :94/:100/:106/:112/:118/:125
  — `prop_assert!` stringifies its expression into a format string, so the
  struct-variant patterns `BadFieldCount { line: 1 }`, `EmptyField { .. }`,
  `ControlChar { .. }`, `NamespaceMismatch { .. }`, `InvalidJson { .. }`,
  `LineTooLong { .. }` inside it do not parse — plus two
  `there is no argument named tag_a/tag_b` at :193/:198, because
  `format!("\"{tag_a}\"")` capture cannot work inside the `prop_assert!`
  macro expansion. Fix: hoist each `matches!` into a named bool binding and
  `prop_assert!` the binding; hoist the two tag JSON strings into
  `tag_a_json` / `tag_b_json` bindings before the assertions. Production
  premise unchanged: the six variants are exactly as patterned
  (`pkgs/id/crates/id-store/src/app_graph_sync.rs:90-144`), and
  `parse_app_graph_records` checks line length, field count, empty fields,
  control chars, subject prefix, then JSON, in that order
  (app_graph_sync.rs:228-289), so each malformed input yields the asserted
  variant at line 1. `tagged` is a multi-value predicate
  (app_graph_sync.rs:30) merged add-wins, and distinct scalar `title`
  values emit one conflict record plus a `CONFLICT_PREDICATE` triple
  (app_graph_sync.rs:28, reconcile at :307-397), as asserted.
- **audit_095132_documents_pass7_proptest** (test :47):
  `error[E0716]: temporary value dropped while borrowed` —
  `doc.blob_hash().as_bytes()` borrows from the temporary `iroh_blobs::Hash`
  that `prop_assert_eq!` keeps alive past the statement. Fix: bind
  `let blob_hash = doc.blob_hash();` first, then compare
  `blob_hash.as_bytes()` with `doc.content.as_bytes()`; assertion
  unchanged. Production premise unchanged: `blob_hash` is
  `iroh_blobs::Hash::from_bytes(*self.content.as_bytes())`
  (`pkgs/id/crates/id-store/src/documents.rs:144-148`), so the two byte
  arrays are identical by construction; `for_bytes` hashes the bytes into
  `content` and runs `check` (documents.rs:92-100).
- **audit_095132_thread_text_pass7_proptest** (3 errors):
  `there is no argument named short_hex` at test :132 and
  `bad_verb` / `ha` at :149 — `format!("accept {short_hex}")` and
  `format!("{bad_verb} {ha}")` captures cannot work inside the
  `prop_assert!` macro expansion. Fix: hoist both formatted lines into
  `short_accept` / `bad_line` bindings before the assertions. Production
  premise unchanged: `parse_command` splits on whitespace and dispatches
  on the verb, returning `ThreadTextError::Syntax` for an unknown verb and
  for a hash token that is not 64 hex characters
  (`pkgs/id/crates/id-store/src/thread_text.rs:103-185`, hash parsing at
  :378-391), so a 1-62 char hex token and a non-verb first token are both
  `Syntax`, as asserted.
- **audit_104755_default_home_store_pass7_proptest** (test :87):
  `error[E0382]: use of partially moved value: first` —
  `prop_assert_eq!(first.route_states, routes)` (and the `tofu_pins` /
  `revoked_caps` comparisons above it) move the non-`Copy` fields out of
  `first`, which is then compared whole against `second`. Fix: borrow both
  sides of all three field comparisons
  (`&first.tofu_pins` / `&pins`, etc.); assertions unchanged. Production
  premise unchanged: the three fields are `BTreeMap` / `BTreeSet` /
  `BTreeMap` (`pkgs/id/crates/id-store/src/default_home_store.rs:198-205`),
  and `load_or_seed` on an initialized store returns the persisted
  snapshot and ignores the new seed (default_home_store.rs:499-528), so
  `second == first` holds.
- **audit_104755_shared_blob_reachability_pass7_proptest** (test :91):
  `invalid format string: expected }, found .` — the struct-pattern rest
  `SweepPlan::Ready { .. }` inside `prop_assert!` does not parse in its
  format string. Fix: hoist the `matches!` into `ready_is_ready` and
  `prop_assert!` the binding. Production premise unchanged: `sweep`
  returns `Incomplete` only while a namespace has not reported, otherwise
  `Ready` (`pkgs/id/crates/id-store/src/shared_blob_reachability.rs:203-236`),
  and the test reports the final namespace immediately before this sweep,
  so the plan is `Ready`, as asserted.
- **audit_namespace_snapshot_20270102_102757_proptest** (test :252):
  `error[E0382]: borrow of moved value: snap.digest` —
  `prop_assert_ne!(actual, snap.digest)` moves the `String` digest out of
  `snap`, which the wrong-namespace `verify_rebuild` below then borrows.
  Fix: borrow both sides, `prop_assert_ne!(&actual, &snap.digest)`;
  assertion unchanged. Production premise unchanged: `verify_rebuild`
  hashes the snapshot bytes and returns `DigestMismatch { actual, expected }`
  before any rebuild comparison when they differ from the recorded digest
  (`pkgs/id/crates/id-store/src/namespace_snapshot.rs:330-356`), so a
  flipped byte yields `actual != snap.digest` with `expected` the recorded
  digest, and the intact bytes under a wrong namespace yield
  `RebuildMismatch`, as asserted.
