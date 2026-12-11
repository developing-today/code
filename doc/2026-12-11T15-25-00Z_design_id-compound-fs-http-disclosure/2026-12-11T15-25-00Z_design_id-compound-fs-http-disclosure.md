# Compound scoped-filesystem + HTTP preflight disclosure (#21498)

Lane code-j; route workhorse. Slice 3, IDEA-0582.

## Intent and decision

Track D §4.3 calls for honest disclosure when scoped file access composes
with outbound HTTP. Add a typed advisory to the existing flat and expression
preflight reports, not a disconnected filesystem helper. This does not grant,
revoke, deny or enforce anything, nor certify a filesystem/HTTP provider.
Consumers must render the warning before consent; this slice does not wire a
new UI or assert a user's acknowledgement.

The flat checker sees prospective capabilities: (declared ∪ scanned) ∩ offered.
The expression checker sees actual satisfied grants (including granted optional
requirements), not all referenced alternatives. Emit exactly one warning iff
both exact names `fs.scoped` and `http.fetch` occur in that set. Keep warnings
separate from disagreements and pass/refusal logic. Uncertified scans still
fail closed; their known composed capabilities can still be disclosed.

The warning says scoped file contents can leave via outbound HTTP, even GET
query parameters, subject to granted scopes/HTTP restrictions. It does not
claim all scoped files are cross-world personal files. Track D's elevated
`compound.exfiltration.user_fs_plus_http` warning needs scope/host details and
consent rendering; that refinement remains open rather than mislabelling all
scoped filesystem access as per-user access.

## Criterion census at c7f2772

- Storage-needs declaration: checked, #21623; `storage_needs.rs`.
- Operator binding and shortfalls: checked, #21898; `storage_binding.rs`.
- Isolated fs.scoped provider: unchecked; no provider delivered by this slice.
- fs.host.explicit: unchecked.
- Scoped HTTP platform/provider: unchecked for this issue's complete criterion.
- Compound FS+HTTP disclosure: partial after this slice (preflight report);
  scope-aware escalation, rendered consent and composition-ledger integration remain.

## Verified when

`cargo test -p id-caps --lib preflight::tests` reports a warning for co-present
scoped filesystem + HTTP capabilities without changing pass/fail behavior.
Oracle: exact-set conjunction, tested with arbitrary capability subsets,
duplicates/order/irrelevant names and independently varied declarations,
scans, and offers. Expression fixtures cover chosen alternatives, dropped
optional grants and unsatisfied requirements. The failing-first smoke uses the
existing report's Debug output, so baseline fails on missing disclosure, not
missing API or compilation. Typed assertions follow implementation.

## Sources

- [Track D §4.3](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md#43-example-3-combined-file--http-composition-non-escalation--exfiltration-honesty)
- [Live issue](https://github.com/developing-today/code/issues/21498)
- `pkgs/id/crates/id-caps/src/preflight.rs`
- Atlas public-surface query `"fs.scoped" "http.fetch"`, query_id
  `01a265b2-6924-73cf-9ed2-202197a21594`: no disclosed hits
  (193 candidates withheld); repo design is primary evidence.

---

## 2026-12-11T15-40-00Z Update: executed failing-first evidence

At `e3839ae52ec8c68c5a9d54c2a0026fc57fc689f8`, remote Linux Fleet
[run 48814572000](https://github.com/dezren39/fleet/actions/runs/48814572000)
compiled and executed the smoke test:

```text
test preflight::tests::test_compound_fs_http_disclosure_smoke ... FAILED
assertion failed: format!("{report:?}").contains("ScopedFsPlusHttp")
test result: FAILED. 0 passed; 1 failed; 667 filtered out
```

Command: `cd pkgs/id && cargo test -p id-caps --lib preflight::tests::test_compound_fs_http_disclosure_smoke`.
Initial run 48813134128 used an abbreviated ref, failed during checkout, and
is not counted as test evidence; the successful checkout used the full SHA.

## 2026-12-11T15-46-00Z Update: executed green verification

At `84c227bfe325e6387071d6bcd16e543bde1611d6`, remote Linux Fleet
[run 48815053571](https://github.com/dezren39/fleet/actions/runs/48815053571)
completed **Execute target command: success** for
`cd pkgs/id && cargo test -p id-caps --lib preflight::tests`.
The completed run's command log reports **16 passed; 0 failed; 654 filtered out**,
including the exact-set property and expression-grant regression tests.
No local build or broad suite was run. Formatting and `git diff --check` passed.

The parent reviewed the complete PR diff and requested no code changes. Main
was merged without touching either changed code/book file; tested code is
unchanged by that merge. This remains only a typed preflight reporting seam,
not complete IDEA-0582 or the whole #21498 feature.
