# Cedar `4.16.0` & OPA `1.23.3` (Dec 16, 2026) Security & Soundness Delta: Three OPA Advisories (incl. Wasm Memory Corruption), Vendored `chrono`, `tpe` IPv4-Mapped IPv6 Fix & Feature Deprecations

**Last verified:** 2027-01-01
**Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b236-v1`)
**Repository base:** `e5eca3d741a9cde274e672cf3ac276a8b8a411d3`
**Scope:** Strictly additive catalog entry closing the `b235` follow-up queue item on the **December 16, 2026** releases of **`OPA v1.23.3`** (three security advisories, including Wasm-module memory corruption requiring bundle recompilation) and **`cedar-policy v4.16.0`** (Cedar Language `4.7`, planned feature deprecations, `chrono` vendoring, `tpe` IPv4-mapped IPv6 soundness fix, DoS/stack-overflow guards, and smaller `symcc` SMT footprints).

## Why This Additive Entry Exists

Our earlier AuthZ baseline ([LINBIT Q4 2026 roadmap & Dec 2026 AuthZ release baseline](linbit-drbd-linstor-q4-2026-roadmap-rdma-ring-buffer-cbt-controller-hardening-and-dec-2026-authz-release-baseline-2026.md)) recorded version numbers (`Cedar 4.16.0` and `OPA 1.23.3`) and queued a delta check against [Cedar v4–v4.12](cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md) and [OPA v1–v1.23](opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md). Neither the **three `OPA v1.23.3` GHSAs** nor the **`Cedar 4.16.0` PR-level fixes and deprecations** were recorded on `BASE_SHA`.

## OPA `v1.23.3` Security Advisories (Dec 16, 2026)

Sources: [open-policy-agent/opa releases](https://github.com/open-policy-agent/opa/releases), [pkg.go.dev `github.com/open-policy-agent/opa/v1@v1.23.3`](https://pkg.go.dev/github.com/open-policy-agent/opa/v1) (Apache-2.0, published Dec 16, 2026).

| Advisory                  | Affected Versions            | Surface                                                                                                | Failure Mode & Impact                                                                                                                                                                                                                                                                                                                                               | Remediation / Workaround                                                                                         |
| ------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **`GHSA-5g9p-48c5-fv9h`** | `>= 0.13.0` through `1.23.2` | Indexed Rego eval (Wasm and `--disable-indexing` **unaffected**)                                       | Rule index split values passed to `glob.match` as if `\` escaped the next character, whereas `glob.match` treats `\` as literal. An input such as `"setup\.exe"` caused the index to skip `deny if glob.match("*.exe", [], input.filename)`, enabling a **deny-rule bypass**.                                                                                       | Upgrade to `1.23.3`; interim: reject backslashes in matched input values or run with `--disable-indexing`.       |
| **`GHSA-7f3v-xhx9-r8wj`** | `>= 0.37.0` through `1.23.2` | **Wasm-compiled policies** (Rego & IR evaluators **unaffected**)                                       | Calling `json.is_valid` on a string parsing to a JSON boolean (e.g., `"true"`) **freed the interned boolean value**, corrupting the Wasm module's memory. Hosts reusing a module instance across evaluations (`opa run` with Wasm bundle, Node.js/Java SDKs) can return wrong or undefined results for unrelated later requests (host memory itself is unaffected). | **Recompile all affected Wasm modules** using `OPA >= 1.23.3` — upgrading only the host runtime is insufficient. |
| **`GHSA-3vxw-p2w9-mgrj`** | `>= 1.8.0` through `1.23.2`  | Object comprehensions with **array/set/object keys** (string keys, sets, partial rules **unaffected**) | Overwriting a duplicate key in an object comprehension dropped other keys sharing the same hash bucket (composite values hash as the sum of element hashes, so `["db", "delete"]` collides with `["delete", "db"]`). Crafted input `[decoy, key, decoy]` can cause lookups like `deny if requested[["db", "delete"]]` to **fail open**.                             | Upgrade to `1.23.3` and avoid untrusted composite-keyed object comprehensions on older builds.                   |

## Cedar `v4.16.0` (Dec 16, 2026 — Language `4.7`)

Sources: [cedar-policy/cedar releases](https://github.com/cedar-policy/cedar/releases), [docs.rs `cedar-policy 4.16.0`](https://docs.rs/crate/cedar-policy/latest) (Apache-2.0, `cedar-policy-core = 4.16.0`, `cedar-policy-formatter = 4.16.0`).

### Planned Feature Deprecations

The `4.16.0` release notes explicitly announce plans to deprecate four Cargo features in upcoming Cedar versions:

- `partial-eval`
- `permissive-validate`
- `partial-validate`
- `entity-manifest`

### Dependency, Validation & Soundness Changes

- **Dropped unmaintained `chrono` crate (`#2714`):** Vendored only the required portions of `chrono 0.4.45` directly into `cedar-policy-core`. Datetime extension behavior is unchanged, eliminating an unmaintained transitive dependency from Rust/Wasm/Android policy builds.
- **Validation rejects unknown entities when `partial-eval` is off (`#2771`)** and **rejects invalid enumerated `eid` slots in template-linked policies (`#2715`)** (previously warned and produced a policy that never applied).
- **Experimental `tpe` soundness fix (`#2743`):** Fixed `TpeResponse::reauthorize` (and other TPE residual paths) returning wrong decisions when a policy or entity contains an IPv4-mapped IPv6 address such as `::ffff:ff00:1`. The residual previously serialized in mixed notation (`::ffff:255.0.0.1`), which `ip()` rejects—causing the policy to error and be skipped.
- **Stack-overflow & exponential-blowup DoS guards (`#2718`, `#2739`):** Added `stacker` guards on deep entity-hierarchy transitive closures (`#2718`), and eliminated exponential time/space blowup when validating, parsing, or formatting schemas with chained common types (`T1 = { a: T0, b: T0 }; T2 = { a: T1, b: T1 }; ...`), capping printed type constructors at `1000` (`#2739`).
- **Partial schema & developer ergonomics (`#2713`, `#1254`, `#944`, `#833`, `#2598`):** `Schema::schema_link` permits matching enumerated entity types across partial schemas regardless of declaration order; external entity types may declare enum ancestors; `Debug` prints Cedar syntax instead of internal ASTs; parse errors suggest `&&`/`||` for `and`/`or`/`&`/`|`; faster validation hashing on large error sets.

### Symbolic Compiler (`cedar-policy-symcc`) Improvements

- **Smaller SMT footprints (`#2708`, `#2709`, `#2703`, `#2595`):** Constant-valued terms are dropped and `in` contributes only its left operand, producing substantially fewer transitivity and acyclicity constraints.
- **Set literal encoding (`#2717`):** Encoded as `set.union` of singletons rather than nested `set.insert` (verification semantics unchanged).
- **`CompiledSchema` reuse (`#2467`):** Precomputes symbolic entities once when compiling multiple policies or policy sets against the same schema.

## Concrete Relevance to `id`, `fleet`, `launchpad` & Wasm Runtimes

1. **Audit & recompile any OPA-compiled Wasm bundles:** Because `GHSA-7f3v-xhx9-r8wj` lives in OPA's **Wasm compiler**, any policy bundle compiled with OPA `0.37.0–1.23.2` that invokes `json.is_valid` on user input remains vulnerable inside Node.js, Java, or Cloudflare/edge Wasm hosts until **recompiled** with `OPA >= 1.23.3`. Compare pure-Rust Rego alternatives in [Microsoft Regorus 0.15](microsoft-regorus-015-2025-2026-rust-opa-rego-rvm-bytecode-vm-lean4-formalization-causality-partial-eval-wasm-no-std-and-vs-opa-cedar-cerbos-for-id-fleet-and-launchpad-2026.md).
2. **Plan migrations off deprecated Cedar features early:** Any Rust crate or CLI pipeline enabling `partial-eval`, `permissive-validate`, `partial-validate`, or `entity-manifest` should track Cedar's `4.17+` migration path toward strict validation and `tpe`.
3. **Prefer `cedar-policy 4.16.0` for Rust/Wasm/Android policy evaluation:** Dropping unmaintained `chrono` (`#2714`), adding `stacker` closure guards (`#2718`), capping recursive schema printing (`#2739`), and fixing `tpe` IPv4-mapped IPv6 handling (`#2743`) materially harden embedded policy evaluation against untrusted inputs.

## Related Catalog Entries

- [LINBIT Q4 2026 roadmap & Dec 2026 AuthZ release baseline](linbit-drbd-linstor-q4-2026-roadmap-rdma-ring-buffer-cbt-controller-hardening-and-dec-2026-authz-release-baseline-2026.md)
- [Cedar Policy v4–v4.12 CNCF Sandbox, Cedarling, Wasm & Android](cedar-policy-v4-to-v412-2025-2026-cncf-sandbox-cedarling-wasm-android-symcert-and-hybrid-rebac-vs-opa-spicedb-2026.md)
- [OPA v1–v1.23 Rego v1, Wasm compiler, partial eval & 2026 advisories](opa-v1-to-v123-rego-v1-wasm-compiler-partial-eval-and-2026-advisories-2026.md)
- [OPA v1.23 Wasm & partial eval vs Cedar and Cerbos (starter)](opa-v123-wasm-and-partial-eval-vs-cedar-and-cerbos-for-fleet-and-id-starter.md)
- [Aserto Topaz v0.33.32 (OPA v1.23.2 BoltDB ReBAC)](aserto-topaz-v03332-2025-2026-post-aserto-oss-monorepo-opa-v1232-boltdb-rebac-authzen-10-and-vs-spicedb-openfga-oso-cedar-for-fleet-and-id-2026.md)
- [Microsoft Regorus 0.15 Rust OPA/Rego RVM bytecode VM](microsoft-regorus-015-2025-2026-rust-opa-rego-rvm-bytecode-vm-lean4-formalization-causality-partial-eval-wasm-no-std-and-vs-opa-cedar-cerbos-for-id-fleet-and-launchpad-2026.md)

## Follow-Up Queue

1. **Aserto Topaz OPA bump check:** Track when Topaz bumps past `OPA v1.23.2` to pick up `GHSA-5g9p-48c5-fv9h` and `GHSA-3vxw-p2w9-mgrj`.
2. **Cedar `4.17+` deprecation timeline:** Monitor removal dates for `partial-eval`, `permissive-validate`, `partial-validate`, and `entity-manifest`.
3. **OPA `GHSA-7f3v-xhx9-r8wj` check on Regorus:** Confirm whether Microsoft Regorus (`0.15+`) has an equivalent `json.is_valid` interned-boolean issue or regression test.
