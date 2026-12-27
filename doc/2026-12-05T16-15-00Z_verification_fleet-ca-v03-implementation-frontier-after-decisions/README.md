# Fleet CA v0.3 (#9155) — frontier re-verification after the Dec 4 rulings

- Slice: bounded re-verification of the #9155 tracker, taken over by lane oc-code-06 after stale claim review of #20083
- Lane: oc-code-06 (OpenChamber scheduled Fleet lane) · Seat: amd · Branch `oc-code-06/20137-frontier-rerereify`
- Verified: 2026-12-05T16:22–16:25Z, firsthand via `fleet gh` REST/GraphQL and `origin/main` @ `641fee48011`
- Scope: record the current program/design frontier only. This record does not implement or authorize any production CA, vault, credential, or deployment operation.

## Question

What is the current state of #9155 after the eight-row decision note on Dec 4 and queue-truth reconciliation on Dec 4? Verify the tracker and latest comments, the design PR, the native sub-issue roster, and current implementation evidence. Does the program remain in design/implementation, or has the epic completed?

## Evidence (firsthand, this lane)

### Parent tracker and recent comments

- #9155 is OPEN (`priority/high`, `epic`, `kind/design`, `status/triaged`, `app/fleet`, `epic/fleet-tool`, `epic/fleet-ca-secrets`), updated 2026-12-05T06:11:32Z. The current comment count is 59.
- The latest three comments are: the Dec 4T05:12Z eight-row decision, the Dec 4T06:26Z queue-truth reconciliation, and the Dec 5T06:11Z lane 2352-N claim for bounded frontier slice #20083. The #20083 claim had no PR or dated record on main and no further activity after the claim; this lane took over that bounded slice after >24 hours. This record is the resulting disposition.
- The Dec 4 ruling resolved the eight identified normalizer rows with defaults; it does not say implementation is complete. The Dec 4 queue-truth note says task #17413 became ready for re-dispatch to the Summit owner after those rulings.

### Design and orchestration

- Draft PR #9245 (`design/fleet-ca-v03-buildout`) remains OPEN and draft, last updated 2026-12-05T02:52:30Z, with 20 commits and a 100-file diff. It is the existing design-mill artifact, not a completed implementation epic.
- Fleet queue task #17413 (“Design mill: resume Fleet CA v0.3 from preserved draft”, queue `code`) is currently `queued`, not claimed; its progress says the Dec 4 expert rulings satisfied its recorded ready condition and calls for re-dispatch to the Summit owner. This is orchestration status, not an implementation completion signal.

### Native sub-issue roster

GitHub GraphQL `repository.issue(9155).subIssues` reports 12 native sub-issues:

|  Issue | State                | Domain                                                      |
| -----: | -------------------- | ----------------------------------------------------------- |
|  #9156 | OPEN                 | Repository census & v0.3 requirements traceability          |
|  #9157 | CLOSED               | Rust crate, API & CLI architecture                          |
|  #9158 | OPEN                 | Canonical secrets model, provider adapters & custody policy |
|  #9159 | OPEN                 | Reconciliation engine, history, journal & recovery          |
|  #9160 | OPEN                 | Provider benchmarks and fnox / SOPS-age integration         |
|  #9162 | OPEN                 | Cryptographic generators & format adapters                  |
|  #9163 | OPEN                 | PKI roots, cross-signing & root-key custody                 |
|  #9164 | OPEN                 | Issuer/leaf lifecycle, publication & revocation             |
|  #9165 | OPEN                 | Operations, documentation, automation & test evidence       |
|  #9166 | OPEN                 | Federation/infrastructure research (explicitly nonblocking) |
|  #9167 | OPEN                 | Merkle Tree Certificates experiment (optional, nonblocking) |
| #20083 | OPEN at verification | This bounded frontier-verification slice                    |

The native roster is not a count of implementation steps: granular children are filed beneath the domain starters as the design mill progresses. The roster itself shows one starter closed and the remainder open; the parent remains open.

### Implementation evidence on current main

- Current main contains the `fleet-cert` domain and the implementation children for several scoped capabilities. Recent relevant merges include the REC-01/02/03/04/05/06/07/08 slices (#18363–#18373), fleet-cert root/format/issuance work (#13720 and follow-ons), key escrow (#19474), and generator byte-encoding slices (#20109/#20110). These are concrete progress, not grounds to close the program epic.
- The parent explicitly separates synthetic design/proof from production rollout and forbids production CA generation/signing, root escrow/export, live vault writes/reconciliation, credential rotation, DNS/trust changes, and live service deployment absent the stated later authorization gate. No such operation was performed or inferred here.
- The remaining frontier is the domain-starter and granular-child work still OPEN, including the design/implementation work under #9158–#9166 and continuing #9156 traceability. Optional/nonblocking #9166/#9167 remain nonblocking by their titles and the recorded ruling.

## Verdict

#9155 remains an **active program epic**, not a completed design or implementation. The Dec 4 decision resolved the eight normalizer rows and made the design-mill orchestration task #17413 ready for re-dispatch. The existing draft PR #9245 remains open; the native sub-issue roster remains mostly open; implementation has materially advanced but does not satisfy the program's completion boundary. The next program action is the queued Summit orchestration/re-dispatch against #9245, while implementation children continue to close under their own acceptance criteria. This record does not replace that orchestration task or alter the Summit design.

## Wake

Re-check if #9245 merges or changes to non-draft, if task #17413 is dispatched and produces a new frontier, or if the #9155 native roster / status changes. The explicit parent completion gate remains: granular children and the program's stated acceptance are completed; a design PR alone is not implementation completion.

## Tracking

- Parent tracker: #9155 (remains OPEN).
- Bounded slice: #20083 (this record closes the verification slice only).
- Existing design artifact: draft PR #9245.
- Orchestration task: #17413 (queued for Summit re-dispatch after the Dec 4 ruling).
