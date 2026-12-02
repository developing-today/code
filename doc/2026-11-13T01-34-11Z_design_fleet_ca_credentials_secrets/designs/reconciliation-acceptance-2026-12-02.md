# Reconciliation acceptance contract — dispatch-26810 / #9159

**Status:** scoped, agent-preliminary design completion; implementation remains open.
**Authority:** current explicit Summit continuation of #18358 in existing draft #9245;
#9155's 2026-11-23 coordinator accepted the eight recommended defaults as reversible
working rulings, not expert approval. This record adds precision to
[reconciliation.md](reconciliation.md), without superseding its reviewed invariants.
It is not a final programme manifest, implementation receipt, or production approval.

**Safety:** local design and synthetic metadata only. No vault calls/writes/exports,
including test material; no credential handling, CA activity, rotation, live inventory,
DNS, trust, deployment or actual schedule changes. Broader historical programme
permissions do not expand this dispatch. Root custody stays with #9163; cache
freshness/revocation stays PERF-02 / #9160; typed provider semantics stay #9158.

## Source witnesses and precedence

Read the immutable intake, not shifting formatted line numbers:
`source-snapshots/intake-34faffbff2/sources/fleet_architecture_spec_v0_3.md`,
§§20.1–20.7 (pairing/merge/history), §§21.1–21.7 (journal/backup/index/CLI),
§§36.2–36.4 (update/recovery), §48 V3-S03–S10/S25 (acceptance gates).
The formatted source view is `sources/fleet_architecture_spec_v0_3.md`;
§21 starts around line 1168 there. The addendum's §1 and reconciliation/performance
paragraphs refine, not remove, recoverability. Existing REC-01…08 in
`proposals/secrets-reconciliation.json` are proposal IDs, not published receipts.
This scoped contract/plan does not regenerate traceability or label global partial
outcomes complete. In particular ADD-A-023 / FUT-10 is still a proposed mapping.

## Shared interfaces and merge truth table

- `Observation<T> = Known(T) | Absent | Inaccessible | Unknown | Unsupported`.
  Known includes typed null and empty values; those are not `Absent`. An inaccessible
  field is not a missing/deleted field. Reversible mapping versions must match.
- `VerifiedItemBase` binds logical ID, both native ID/revision evidence, scope epoch,
  mapping/policy versions, encrypted payload reference, durable event prefix and both
  peer readback proofs. `ScopeWatermark` is a separate completeness object.
- `Plan` binds exact effects, source/target revisions, field catalog IDs, required
  history destinations, counts/bounds, expiry, authority, mapping/policy and scope.
  Approval digest drift refuses apply. No timestamp is a truth-selection input.
- Guard levels are exactly `atomic-precondition | serialized-by-contract | unguarded`.
  The old REC-03 proposal's `CAS|preflight_then_verify|unsupported` is descriptive
  legacy vocabulary, **not** permission to treat preflight/readback as serialization.
  Until documentation plus isolated evidence says otherwise BWS/op/bw are unguarded.

For a fully observed, strongly paired field under the same mapping/scope:

| Predicate (evaluate in order) | Decision | Preserved evidence |
|---|---|---|
| any required observation inaccessible/unknown/unsupported | hold | base + both observation envelopes |
| `L = R` | unchanged if `B=L`, else converged | equality proof and revisions on both peers |
| `L = B` and `R != B` | plan R→L | old target + source + native bindings |
| `R = B` and `L != B` | plan L→R | old target + source + native bindings |
| otherwise | field conflict | B/L/R protected refs; no winner |

`Absent` is a field-state input, not deletion authority for an item. Without a base,
only strong native/global binding or a reviewed match pairs records; independently
created same-title records stay unpaired. Disjoint field edits may merge only through
these per-field decisions; no whole-record overwrite erases other current fields.
Root-private/recovery material is excluded from ordinary planner comparison tokens.

## Source-condition acceptance matrix (§20.4)

These thirteen source rows complement the lifecycle edges below. All successful
mutation rows require verified item checkpoint predicates P07; only a fully resolved,
complete declared scope may advance its watermark P09. All hold/conflict rows retain
the old item's base and scope watermark. `Create` is additive, never title-based upsert.

| Source row | Condition → permitted action | Required/forbidden effect | Tests |
|---|---|---|---|
| M01 / 1140 | new OP → create equivalent authorized BW/BWS target + strong link | complete fields/sidecars/scope verified; no guessed match | FI05,09,13 |
| M02 / 1141 | new BW/BWS → equivalent OP + link | preserve typed values/notes/restrictions; no overwrite by title | FI05,09,13 |
| M03 / 1142 | equal paired fields → no-op or typed metadata backfill | verified equivalence; no needless revision churn | FI06 |
| M04 / 1143 | one-sided metadata edit → fieldwise merge | preserve unknown/unrelated current fields; history | FI05–06,13 |
| M05 / 1144 | one-sided protected rotation → history both stores then update stale original ID | verified recoverable old value; native IDs/URL/autofill unchanged | FI08–13 |
| M06 / 1145 | divergent protected edits → explicit linked conflict | preserve both current encrypted envelopes; no LWW | FI06 |
| M07 / 1146 | same title/different identity → preserve both, disambiguate | no pair/title overwrite; `.op`/`.bws` display suffix not identity | FI05 |
| M08 / 1147 | independently verified deletion → mirrored dated history, guarded in-place retirement | no physical delete; omission alone not authority; prior value recoverable | FI03–04,14 |
| M09 / 1148 | existing authenticated zz.delete one side → missing required replica only | same logical history identity; verify existing snapshot/receipt, never overwrite/delete existing history | FI10–11,14 |
| M10 / 1149 | reappearance → history-aware resurrection/new-generation conflict | no silent undo of retirement | FI14 |
| M11 / 1150 | rename/move → mapping update; safe native rename | stable IDs/refs; scope move is not deletion | FI04–05,13 |
| M12 / 1151 | degraded provider → stop retirement/overwrite branches | independently safe observed-item work only by policy; run incomplete | FI02–03,17 |
| M13 / 1152 | API-inaccessible 2FA/passkey → untouched unsupported/unverified | no regenerate/overwrite or fabricated parity | FI02,05,22 |

Existing one-sided history backfill is an additive sub-saga: authenticate existing
copy against the independently protected receipt, retain its identity/date/reason/
replacement links, journal missing-replica intent with deterministic destination key,
create only the missing authorized copy, read back, append evidence. A tampered or
unverifiable source copy is an integrity incident, not a replication source. No
active-item update is implied by history backfill alone.

## State-transition matrix (normative guards, not implementation results)

A row is a permitted edge only if **all** its guards hold. Unlisted edges refuse and
append a validation failure. `hold` is a resumable item disposition, not a successful
checkpoint. Terminal run records are immutable: replay gets a new run ID and
`replay_of`, preserving operation IDs/keys for the same logical effects.

| ID | Machine / from → to | Guard and durable effect | Failure / next action | Tests / proof |
|---|---|---|---|---|
| T01 | run created → inventorying | exact scope/policy and prior base refs; sync_started durable | journal failure → blocked, no calls | FI01 / P01 |
| T02 | inventorying → planned | initial full inventory + verified backup/restore evidence; required typed observations; read-only plan digest | partial reads → incomplete; safe per-item planning only, no absence proof | FI02–04 / P02 |
| T03 | observed → matched/unpaired | prior native/global binding or reviewed strong match | same title alone → unpaired | FI05 / P03 |
| T04 | matched → unchanged/converged/planned/conflict | field truth table, same mapping/epoch | unknown field/mapping → hold; divergent edits → conflict | FI06 / P03 |
| T05 | observed_absent → missing_unverifiable | omitted/404 or visibility authority unknown | hold base; never retire/tombstone | FI03–04 / P02 |
| T06 | observed_absent → confirmed_deleted | prior binding AND deletion-authoritative same-scope evidence, or explicit reviewed confirmation | failed proof/scope move → hold/moved, not delete | FI04 / P02 |
| T07 | planned → approved | exact plan hash/scope/effects/bounds/expiry + reviewed initial backup gate | drift/expiry → replan affected item; changed scope → whole plan invalid | FI07 / P04 |
| T08 | approved → guard_checked | refreshed source AND target; capability proven; scope lock ownership | mismatch → conflict; unguarded sensitive → needs_review | FI08 / P04 |
| T09 | needs_review → weaker_mode_ready | separate named weaker-policy plan approval + residual race receipt | absent approval → no writes; never claim unseen edit preserved | FI08 / P04 |
| T10 | guarded_ready/weaker_mode_ready → history_intent | append+fsync per-destination deterministic operation/key and protected snapshot proof | fsync failure → blocked before provider call | FI01,09 / P01,P05 |
| T11 | history_intent → history_created | one create per required replica; durable returned/recovered receipt | ambiguous reply → unknown_outcome, reconcile by key/lookup | FI09–10 / P05 |
| T12 | history_created → history_verified | every required copy read back against authenticated protected snapshot | mismatch/missing → integrity_incident; no active write | FI10–11 / P06 |
| T13 | history_verified → write_intent | all required mirrored copies verified; preconditions/approval refreshed; intent fsync | drift → conflict; no blind overwrite | FI08,12 / P01,P06 |
| T14 | write_intent → write_accepted | exact original native ID, guarded conditional update or named weaker mode; no replace/delete | lost reply → unknown_outcome | FI12–13 / P04,P05 |
| T15 | write_accepted → readback_verified | exact ID + projected fields + unrelated native/autofill data + revision verified | unreadable/contradictory → unknown_outcome/hold | FI13 / P06 |
| T16 | confirmed_deleted → zz_delete_verified → retirement_verified | dated history mirrored/read back in both required stores before guarded in-place retirement; reason deletion differs from rotation | missing old value → unrecoverable hold, no fabricated payload; required replica down → partial | FI10,14 / P02,P06 |
| T17 | external intent → unknown_outcome → reconciled/hold | exact ID/key/marker lookup; classify not-attempted/accepted/verified/ambiguous; retry create only with atomic provider dedup/uniqueness or proven finality excluding late acceptance plus authoritative lookup | negative eventual lookup is NOT finality; no adequate primitive → hold, never blind retry | FI09,12–13 / P05 |
| T18 | readback_verified → event_durable | append verification + receipts fsync; required events present | journal outage → item not checkpointable; reconcile actual effect later | FI01,15 / P01,P07 |
| T19 | event_durable → item_checkpointed | encrypted artifact fsync→rename→directory fsync; local atomic checkpoint transaction refs durable event prefix | orphan artifact not authoritative; reverify before retry commit | FI15 / P07 |
| T20 | item_checkpointed → outbox_pending/delivered | local baseline stays committed; sink dedups event_id, receipt new event | SQL outage → pending only, no provider replay | FI16 / P08 |
| T21 | run checkpointing → completed | entire declared scope complete, all items resolved/verified, no unknowns; scope watermark commit | any unresolved → partial/incomplete; old global watermark | FI17 / P07,P09 |
| T22 | terminal run → new replay run | old run/events immutable; replay_of links, same logical operation keys | schema/integrity failure → blocked restore investigation | FI18 / P05,P10 |
| T23 | history_verified → integrity_incident | provider tamper/disappearance differs from protected receipt | preserve suspect evidence; stop retirement | FI11 / P06 |
| T24 | restore_planned → restore_tested | isolated synthetic copy; backup manifest/schema/keys/anchor verified independently; no live mutation | key unavailable/corrupt/rollback → fail closed | FI18–20 / P10,P11 |
| T25 | restored → correction_planned | new reviewed plan based on fresh provider observations, never old approval | mismatch/revocation → hold; correction is forward/additive | FI19 / P11 |
| T26 | summary_pending → summary_verified | one deterministic mirrored run-summary per policy; ledger counts; recursive-event exemption, size/sidecar proof | either mirror fails → summary partial, no false dual receipt | FI21 / P12 |
| T27 | guard_checked → guarded_ready | proven atomic-precondition or globally serialized-by-contract for the exact operation | unguarded → needs_review T09; mismatched revision → conflict | FI08 / P04 |
| T28 | run planned → awaiting_approval/plan_only | immutable plan persisted; no provider mutation | absent authority → plan_only terminal | FI07 / P04 |
| T29 | run awaiting_approval → applying | T07 approval predicates and initial verified backup gate; exclusive ownership | invalid approval → blocked/needs_review, no calls | FI07 / P04 |
| T30 | run applying → verifying → checkpointing | each attempted operation classified; verifying aggregates peer evidence, checkpointing attempts eligible item commits | incomplete/unknown/conflict → partial/incomplete; T21 alone advances full-scope watermark | FI15–17 / P07,P09 |
| T31 | approved new/unpaired addition → create_intent | explicitly reviewed new identity, authorized empty target binding, no title pairing; source full projection and deterministic key; durable intent | target ambiguity → conflict; incomplete projection → hold | FI05,07,09 / P01,P03,P05 |
| T32 | create_intent → created → readback_verified | accepted or recovered exact native-ID create; target full fidelity and source observation still valid | unknown response → T17; missing field → hold; no needless history for brand-new value | FI09,13 / P05,P06 |
| T33 | unchanged/converged → readback_verified | fresh complete observations on both bound peers; identical mapped values; no provider write | changed revision/mapping → replan/conflict; old base retained | FI06,13 / P03,P07 |
| T34 | conflict/hold → resolution_recorded → planned | explicit actor/reason/choice, refreshed observations, immutable new affected-item plan; append conflict_resolved | changed scope → whole plan invalid; terminal run requires T22 new run | FI06–08 / P03,P04 |
| T35 | approved history_backfill → history_intent | existing copy authenticated independently; only missing required destination selected, same logical identity/key | suspect source → integrity_incident; no active write implied | FI10–11,14 / P05,P06 |
| T36 | history_verified backfill → event_durable | T35 copies all verified; append receipt and verification; no active item operation | journal failure → hold; new base only if all item peer predicates hold | FI01,10 / P01,P06,P07 |
| T37 | retirement_verified → event_durable | exact-ID retirement/readback plus mirrored protected history proof; append verified event | no verified retirement receipt → hold, no item commit | FI13–15 / P06,P07 |
| T38 | unpaired → planned | full source projection, no established peer binding, explicit reviewed new-addition disposition/scope; preserve ambiguous existing same-title records rather than overwrite | unresolved pairing → hold; plan T07 approval before T31; complete-visible omission is not deletion proof | FI05,07,09,13 / P02–05 |

The initial first-run gate is full inventory → authenticated protected backup → isolated
restore verification → reviewed immutable plan → separate apply approval. An offline
restore cannot prove current provider state. Later synthetic runs may use a verified
backup manifest bound to their input schema/policy; production gate remains separate.

## Failure-injection test plan

Every row is a **required future implementation test**, not evidence it ran here.
Use fake providers and filesystem/sink seams; deterministic faults immediately before
and after every durable/external boundary, then restart after each prefix. All
fixtures are synthetic; never query an actual vault, broker or signer.

| ID | Injection / generated inputs | Decidable oracle / negative assertion | Owner |
|---|---|---|---|
| FI01 | WAL append/fsync fails before history or active request; after actual effect before receipt | fake call trace contains no pre-intent effect; actual accepted effect is reconciled, never claimed absent | REC-04,07a |
| FI02 | timeout, 429, 5xx, malformed row, duplicate/missing page, stale cursor, missing attachment | explicit completeness predicate rejects Complete/absence; unchanged global watermark | REC-01 |
| FI03 | 401/403/token revocation/per-item ACL shrink masked by 404, two complete-looking lists | always MissingUnverifiable without separate authority; zero tombstone/retirement calls | REC-06 |
| FI04 | scope epoch change, item moves, valid native deletion event, reviewed confirmation | independent deletion predicate; same token/hash or omission alone insufficient; move preserves binding | REC-06 |
| FI05 | duplicate titles, independent additions, rename/case/Unicode/unknown attributes | exact binding/round-trip oracle; no title merge, no lossless claim for missing fields | REC-02 |
| FI06 | exhaustive typed B/L/R; arbitrary clocks; equal concurrent/divergent/disjoint edits | independent field truth table; timestamp permutations identical; null/absent/empty distinct | REC-02 |
| FI07 | expired/hash-drifted approval, mapping/policy change, bound exceeded, partial initial backup | exact authorization predicate rejects before calls; no force bypass | REC-07a |
| FI08 | preflight→external edit→apply under each guard and explicit weaker mode | CAS rejects stale; Fleet-only lock not serialization; default unguarded no overwrite; weaker mode risk-labeled, no impossible recovery assertion | REC-03 |
| FI09 | crash after intent/before request; create accepted/reply lost; late acceptance after negative eventually consistent lookup; same key replay; unsupported lookup | one logical effect or honest hold; negative lookup alone cannot license retry without dedup/uniqueness or proven finality + authoritative lookup | REC-03,05a |
| FI10 | first history replica succeeds, second unavailable; then restart | retain first, resume second key; no active update until all required refs verify; no delete compensation | REC-05a |
| FI11 | native history edited/deleted; retained snapshot good/bad | integrity_incident + evidence; reviewed additive history repair only; never edit suspect or claim hosted WORM | REC-05a |
| FI12 | active update accepted/reply lost; second provider fails | first side retained; item base uncommitted; re-read/reconcile remaining side only; no distributed-ACID claim | REC-05b,07a |
| FI13 | changed ID/autofill/URL/native envelope; readback denied or contradictory | exact ID/fidelity and projection oracle; accepted != verified; old baseline retained | REC-05b |
| FI14 | confirmed deletion with old value only in peer/baseline or no prior value; reappearance | mirrored dated zz.delete before retirement; unrecoverable holds; reappearance conflicts/new generation, never silent resurrection | REC-05b,06 |
| FI15 | crash at artifact temp/fsync/rename/directory-fsync/checkpoint commit | referenced valid component only; orphan not authority; checkpoint after both readbacks + WAL durability | REC-01,07a |
| FI16 | duplicate/reordered outbox delivery, SQL down, after local checkpoint | projection dedup and lag explicit; local item commit retained, zero repeated provider/history writes | REC-04 |
| FI17 | 100 items; 99 verified, item100 conflict/inaccessible; restart | 99 bases unchanged/committed, no repeated effects; item100 old base, global watermark unchanged | REC-07b |
| FI18 | unknown schema, invalid interior chain, torn tail, valid-prefix rollback vs independent anchor | refuse corrupt/unsupported replay; anchored prefix rollback detected; unanchored model explicitly cannot prove it | REC-04,07b |
| FI19 | restore old backup, changed live-fake revision, revoked fake policy, unavailable peer | isolated restore only; fresh plan required; old approvals unusable; no write from stale restore | REC-07b |
| FI20 | backup key missing, artifact tamper, restore only one recovery channel | manifest/authenticated decryption/key independence oracle; fail closed, no fabricated complete restore | REC-07b |
| FI21 | huge notes, mirror summary timeout/retry, event recursion | exact ledger-derived counts; one logical summary per run/store; size/sidecar budget, no recursive summary storm | REC-08 |
| FI22 | synthetic canary value/token/low-entropy digests in provider error/unknown field | allowlist serializer + canary scan of journal/index/report/log/metrics; no raw errors, values or unhashed low-entropy material | REC-04,07b |

## Journal schema and partition contract

[reconciliation-event-v1.schema.json](reconciliation-event-v1.schema.json) is the
proposed closed JSON Schema envelope. Format checks must be enabled, duplicate JSON
keys rejected, UTF-8/UTC/canonical-number rules enforced, and unknown versions refused.
Schema validation alone is **not** a secrecy oracle: an opaque-looking string can
contain a secret. Only typed constructors may allocate refs; no provider-string
passthrough, arbitrary `metadata`, raw `error`, native paths, titles or field values.

| Partition | Permitted content | Authority / exclusion |
|---|---|---|
| encrypted baseline/history/evidence | exact native values, IDs/revisions, protected B/L/R, fields/attachments | authenticated encryption, separate keys/access; never generic SQL JSONB; root custody excluded |
| local encrypted restricted journal | encrypted frames containing schema envelopes; opaque refs, redacted enums; no raw values | replay authority with authenticated encryption AND 0600/0700/fsync; raw provider response only in separately protected evidence |
| restricted comparison repository | versioned eligible-field HMAC tokens | separate key; equality leakage acknowledged; no root/recovery/transient comparison tokens |
| metadata index/outbox | allowlist: event_id, run_id, operation_id, scope_epoch_id, sequence, occurred_at, action, outcome, policy_version, mapping_version, schema_version, sensitivity | unique event_id; no comparison tokens, native IDs/paths, credentials, payload values, raw errors or unrestricted JSONB |
| public metrics | provider/type aggregates and counters only | no item/scope/path/field labels; no restricted refs |

Before an exact plan exists, `plan_digest` is explicitly null and only the schema's
pre-plan observational action allowlist applies (`sync_started`, inventory/permission/
backup/error observations). A later immutable planned event binds its real digest;
never use zeros or a placeholder digest as approval evidence. Every effect/intent/
receipt requires a non-null plan digest plus semantic approval checks.

Envelope semantic validation additionally requires operation/key for intents and
receipts; source/target binding refs + guard evidence for writes; all mandatory
history proofs before `write_intent`; exact checkpoint ref and event-prefix proof for
checkpoint events; valid causal refs; stronger-class policy rejects ordinary apply.
Root/recovery/transient events may report policy refusal, not ordinary mutations.

**At-rest refinement:** source §36.4 explicitly requires an encrypted local journal.
Use authenticated encrypted frames with versioned key IDs and unique nonces through
#9158's encryption seam; the JSON schema describes the **decrypted event**, not a
plaintext on-disk journal. Permissions are additional protection, not encryption.
Only minimal framing/key-version/length information is outside authenticated
ciphertext; bind frame journal ID/sequence as authenticated associated data. No keys
in frames, index or backup manifest. REC-04 must test key/nonce/rollover behavior;
this design experiment neither implements nor proves cryptography.

**Encoding/integrity:** before frame encryption, UTF-8 one canonical JSON object per LF-terminated frame;
canonicalization RFC 8785 (reject duplicate keys/non-finite/unsafe integers). Compute
`event_digest = SHA256(canonical(envelope without event_digest))`; `previous_digest`
is predecessor's digest (64 zeros only for sequence 1 in a new journal). Sequence
and journal ID must be contiguous. Journal rollover links the last prior digest in
its first event and records a protected rollover receipt; a new segment is not a
new genesis. A torn final frame is quarantined, never silently discarded if an
independent durable head says it was committed. No event is updated/deleted; recovery
receipts, corrections, run-finalization and outbox acknowledgements append events.
Materialized operation/run/index state may be rebuilt and updated transactionally;
it is not the immutable ledger. Replay accepts a repeated identical event ID only as
an already-applied delivery (no new sequence/effect); the same ID with different
canonical bytes is corruption. Local journal sequences never repeat event IDs;
causal refs must refer to an earlier verified event or explicitly verified imported
journal. Scope/plan/policy joins are checked, never trusted from a standalone row.

**Tail anchor:** an independently protected monotonic `(journal_id,sequence,digest)`
receipt must acknowledge durability before claiming anti-rollback protection. The
implementation chooses the mechanism, documents its independent failure domain and
crash ordering. Without it, ordinary local replay may proceed on intact evidence but
reports **tail rollback unproven**, not tamper-proof. If an acknowledged anchor is
unavailable/mismatched, checkpoint/restore acceptance fails closed pending recovery;
no reset-to-zero. Hash chains are neither authorship nor host-compromise protection.
Metadata remote outbox is not implicitly the anchor. No deployment is authorized.

## Replay proof obligations (future implementation acceptance)

| ID | Obligation / induction boundary | Required witness / counterexample test |
|---|---|---|
| P01 | every external effect has a preceding durable intent | fake call trace ordered after fsync; crash at each prefix FI01 |
| P02 | absence never entails deletion without independent authority | deletion predicate + generated ACL/scope/error traces FI02–04 |
| P03 | planner deterministic, fieldwise, symmetric with direction swapped, no LWW | finite truth table plus Rust proptest reference-model comparison FI05–06 |
| P04 | stale/unguarded default apply cannot overwrite concurrent edits | native conditional fake, external edit interleaving and exact approval FI07–08 |
| P05 | same operation/key causes at most one logical effect, or explicit hold if provider cannot dedup/lookup | unknown-outcome classification table + restart trace FI09,12; no liveness promise without provider primitive |
| P06 | history mirrored/verified before active mutation; IDs preserved; no physical delete | authenticated snapshot equality + fake request trace + forbidden-call counter FI10–14 |
| P07 | item commit iff local evidence durable and all item's required peer readbacks verified | artifact/checkpoint crash-prefix model; no intermediate component becomes authority FI15 |
| P08 | remote projection loss never implies replay of an already committed provider effect | independent outbox state and event-ID uniqueness FI16 |
| P09 | partial item success independent; full-scope watermark iff completeness/no unresolved | 99/100 restart plus incomplete-scope variation FI17 |
| P10 | replay is append-only, causal and schema/integrity checked; rollback detection claim matches anchor | corrupt/torn/prefix cases FI18; no claim if anchor and log both rolled back |
| P11 | restore is read-only/isolated until fresh approval; backup channels actually reconstruct required state | restore manifest binds schema/keys/bases/WAL/mapping/policy/anchor; FI19–20 |
| P12 | run summary/index/report counts equal canonical ledger without recursive events | ledger fold golden + mirror/size/retry tests FI21; secrecy canaries FI22 |

Proof strategy is induction over durable event prefixes against an independent small
state model. Base case: verified backup + empty pending operations. Step case:
permitted transition preserves P01–P12; crash recovers the last verified prefix and
classifies any unacknowledged provider effect, never assuming failure. Eventual
convergence is conditional on reachable peers, stable scope, resolvable conflicts,
adequate guard/idempotency capabilities and authorization; safety is not a claim of
unconditional liveness. **These are specified proof obligations, not a completed
formal proof or executed filesystem/provider fault tests.**

## Safe restore procedure

1. Stop the executor/schedule (synthetic fixture switch here), acquire exclusive
   scope ownership; preserve original journal/anchor/baselines and suspect copies.
2. Restore into an isolated directory from authenticated backup manifest: encrypted
   item/history artifacts, journal segments, schema, mappings, policy, native-binding
   envelope, item checkpoints, separate scope cursor, operations/outbox, independent
   anchor receipt. Restore encryption/HMAC keys only from separate approved recovery
   channel; never embed keys in the manifest or index.
3. Verify schema/canonical chain/anchor, authenticated payloads, reachability and
   checkpoint/event cross-references. Missing key/artifact/anchor acknowledgement or
   newer acknowledged head makes restoration incomplete; never silently reset cursors.
4. Rebuild disposable local indexes from immutable events; dedup outbox by event ID;
   reconcile unknown outcomes against fake provider ID/key lookup. Do not resend
   acknowledged effects merely because an index receipt was lost.
5. Perform full fresh inventory and compare provider state against restored base;
   invalidate old approval/lease. Stale/cached/backup values are non-authoritative.
   Provider outage/permission change is unknown, not delete.
6. Emit restore_tested only after all manifest checks succeed; it proves local
   recovery, not provider convergence. Any repair is a new reviewed plan and
   additive/guarded forward correction. Never overwrite/delete suspect history.
7. Actual production restore/apply remains a separately approved operation, outside
   this dispatch and every synthetic implementation issue below.

## Chosen reversible defaults and ownership

| Question | Default in force / owner / reversal cost |
|---|---|
| no native CAS or globally enforced serialization? | refuse sensitive automatic apply; explicit weaker mode only with named plan approval/risk. REC-03 owns descriptor; changing it requires provider evidence, not optimistic readback |
| local transaction/AEAD implementation? | local atomic checkpoint + encrypted artifacts; REC-01 chooses existing typed secret encryption seam under #9158 before consumers. No new parallel credential store |
| independent tail anchor mechanism? | no unproven rollback claim; REC-04 chooses/test-describes mechanism before anchored restore acceptance REC-07b. Local-only implementation may deliver limited guarantee, must label it |
| retention/history provider cannot enforce WORM? | Fleet never mutates/purges; authenticated separate snapshot + incident/additive repair. REC-05a tests exact supported behavior |
| daily wall clock/surface? | plan-only scheduling policy tests, no actual timer. REC-08 coordinates #9165 and updates fleet schedule registry in any later activation pass |
| architectural/current-main drift? | add explicit native-ID/revision/guard inventory/update port under REC-01 and coordinate #9158; do NOT adapt name-only SecretStore::write_secret/dual_put as guarded update. Current-main BwsStore store_inner deletes/recreates by name, violating native-ID preservation. Reuse #17143 as prior art only; production adapter implementation is not settled/proven here |
| scheduling duplicates? | reuse #17142 multi-source runner/cadence/init (Drew's Nov30 multi-source direction); no duplicate laptop-only REC-08 timer. This plan's REC-08 slice owns ledger history/report/run-summary outputs, with runner wiring a soft integration edge |

## Delivery and evidence boundary

See [the granular implementation plan](../../../planning/plans/fleet-reconciliation-9159.md)
and dispatch receipt `../evidence/dispatch-26810.md`. The scoped executable
`../experiments/reconciliation_contract.py` checks only finite model properties and
artifact consistency. It does not exercise an adapter, crypto, fsync, outbox, real
backup or replay engine. Native children/queue receipts are recorded separately,
not forged into the unfinished global 157-proposal publisher manifest.
