# Audit — Rust `#[track_caller]` Coverage for Internal Wrapper Helpers

Issue: developing-today/code#25213 · Source: batch 21513-b126, Track I (I163–I165) follow-up; supplement `research-supplement-rustc-track-caller-panic-location-propagation-abi-21513-b126-v1` · Refs #21513, #18437, #20785

## Purpose

When a helper that wraps an assertion, an indexing operation, or an invariant
check panics, the panic location should name the **user's call site**, not the
inside of the helper. `#[track_caller]` (stable since Rust 1.46) is the
mechanism: it propagates `core::panic::Location` through the annotated
function so `panic!`, `assert!`, indexing failures, and `unwrap`/`expect`
inside the helper report the caller's file/line/column. Every internal
wrapper that can panic on behalf of its caller and lacks the annotation is a
diagnosability bug: production panic reports point at a line in a utility
module shared by hundreds of call sites, and the actual failing call has to
be reconstructed from context instead of read off the report.

## What counts as a wrapper helper (audit population)

A function is in scope when **all** of the following hold:

1. It is internal/shared infrastructure (a `util`, `check`, `assert`,
   `index`, `prelude`-style helper, or a domain crate's common guard), not a
   leaf computation.
2. It can panic — directly (`panic!`, `assert!`, `debug_assert!` in release-
   reachable paths, slice/vec indexing, arithmetic that can overflow in
   debug) or transitively through a panicking operation it performs on the
   caller's behalf (`unwrap`, `expect`, `[]` indexing, `unreachable!` on
   caller-supplied data).
3. Its callers would be the actionable location — i.e. the panic means
   "the caller violated a precondition", not "the helper's own internal
   state is corrupt". A helper whose panic indicates its _own_ bug should
   keep pointing at itself; annotating it would misdirect the report.

## Audit method

1. **Enumerate candidates.** Search each crate for functions whose bodies
   contain a panicking construct and that are called from more than one
   module, plus every public function in assertion/invariant helper modules:
   `rg -n 'pub fn' --type rust` over helper modules, cross-referenced with
   `rg -n 'panic!|assert!|\.unwrap\(\)|\.expect\(|unreachable!'`.
2. **Classify each candidate:**
   - `annotate` — caller-precondition wrapper; add `#[track_caller]`.
   - `exempt-internal` — panic signals the helper's own invariant; record
     the reason next to the function (a one-line comment) so the audit does
     not re-litigate it.
   - `exempt-abi` — function is `extern "C"`, a trait method whose trait
     cannot carry the annotation compatibly, a `const fn` context where the
     annotation is not permitted, or a closure (closures cannot be
     `#[track_caller]`; the enclosing function must be).
3. **Check the chain.** `#[track_caller]` only propagates one frame per
   annotation: if wrapper A calls wrapper B and both can panic for the
   caller, **both** need the annotation or the location stops at A. Audit
   wrapper-to-wrapper call chains as units.
4. **Verify with a probe test.** For each annotated chain, a test that
   triggers the panic from a known line and asserts
   `#[should_panic(expected = …)]` plus — where the harness supports it — a
   `std::panic::Location` capture via a panic hook confirming the reported
   file/line is the test's call site, not the helper's body.

## Rules for applying the annotation

- Add `#[track_caller]` to the function definition, above any other
  attributes that affect codegen ordering conventions in the crate.
- Generic wrappers and trait-impl methods: the annotation is permitted on
  trait method _implementations_ and on free generic functions; where a
  trait declaration itself should promise caller-location behaviour,
  annotate the declaration and every impl.
- `async fn` wrappers: `#[track_caller]` is supported; the location is
  captured at the call that creates the future — confirm the probe test
  reports the `.await`-ing caller's spawn site expectations before
  annotating async helpers whose futures migrate across tasks.
- Do **not** annotate `#[no_mangle]` / FFI-exported functions, `Drop`
  impls, or functions whose panic path is unreachable from any caller
  input (record as `exempt-internal` instead).
- Never annotate to silence this audit: an annotation on a function whose
  panics are internal-state reports actively harms debugging.

## Findings record

| Crate               | Helper | Panicking construct | Classification | Chain annotated? | Probe test |
| ------------------- | ------ | ------------------- | -------------- | ---------------- | ---------- |
| _(fill per helper)_ |        |                     |                |                  |            |

A crate passes the audit when every in-scope helper is classified, every
`annotate` chain carries the annotation end-to-end, and one probe test per
chain demonstrates the caller location in the panic output.

## References

- Rust reference: `#[track_caller]` and `core::panic::Location::caller`
- RFC 2091 (track_caller stabilisation rationale)
- Supplement: `research-supplement-rustc-track-caller-panic-location-propagation-abi-21513-b126-v1`
