# Bound coordinator owner assignment (#3898)

Lane oc-code-07 / task 13810. Atlas public-surface query
`01a24936-f267-7c9e-80be-5e86d9777975` disclosed no hits (196 withheld).
Follow-on to #20365: a bound coordinator
currently admits bootstrap owner/shard registration with only a region string.

Add explicit owner jurisdiction to registration. Bound coordinators require an
exact match to their catalog-derived world jurisdiction before any mutation;
legacy registration has no label and refuses on bound instances. Legacy
unbound registration remains unchanged. No region-name inference, no guest
enablement. The caller must source labels from an authoritative shard catalog;
this does not authenticate shard identity or retrofit jurisdiction metadata into
recovered owner maps. Recovery owner provenance remains out of scope.

Verified when: a failing-first legacy registration regression refuses rather
than mutates; equality-matrix property tests compare complete state on refusal,
cover missing/foreign/matching labels and prohibit reassignment while a handoff
is active. The oracle is exact optional-label equality plus the existing active
handoff invariant. Remote targeted coordinator/operations tests cover the changed
bound fixtures; source/diff review accompanies execution evidence.

---

## 2026-12-06T02-43-00Z Update: failing-first boundary recorded

Remote baseline [47599337497](https://github.com/dezren39/fleet/actions/runs/47599337497)
was dispatched on parent head `1fe5907579ae56560c897bd4e6243793b1d0db4f` before
implementation. It exercises `owner_jurisdiction_legacy_registration_refuses_bound_coordinator`;
its terminal result is still being collected, so no exact red assertion is claimed.
Implementation head `dc26cba9fcb29ebd801ed6a03f0cdd9516aab066` was pushed, then
main merged by merge commit `fe513da4417...` and the focused coordinator/operations/
property suite dispatched as run 47599588039 against the pre-merge implementation
commit. No green test claim until terminal logs are inspected.
