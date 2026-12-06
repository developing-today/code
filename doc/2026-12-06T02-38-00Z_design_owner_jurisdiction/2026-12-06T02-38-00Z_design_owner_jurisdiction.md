# Bound coordinator owner assignment (#3898)

Lane oc-code-07 / task 13810. Follow-on to #20365: a bound coordinator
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
