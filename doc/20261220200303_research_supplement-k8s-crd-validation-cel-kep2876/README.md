# Research Supplement: Kubernetes KEP-2876 -- CRD Validation Expression Language (CEL)

- **Track / Cells**: Track F (`F607-F609`)
- **Batch**: `21513-b458` (`code-producer-seat`)
- **Primary Source**: Kubernetes SIG API Machinery, "KEP-2876: CRD Validation Expression Language" ([GitHub KEP-2876](https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/2876-crd-validation-expression-language/README.md))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Self-Contained CRD Validation

Prior to KEP-2876, CustomResourceDefinitions (CRDs) supported structural OpenAPI v3 schema checks (types, regex `pattern`, numeric `minimum`/`maximum`, `minItems`/`maxItems`), but any cross-field or state-transition validation required deploying and operating a separate ValidatingAdmissionWebhook.

KEP-2876 embeds **Common Expression Language (CEL)** validation rules directly inside CRD OpenAPI v3 schemas via the `x-kubernetes-validations` extension (feature gate `CustomResourceValidationExpressions`, graduated to Stable/GA in Kubernetes 1.29):

- **Self-contained APIs**: Validation logic lives alongside the CRD schema rather than in an external webhook service, eliminating webhook availability failure modes for pure schema/cross-field invariants.
- **Explicit non-goals**: Does not eliminate webhooks when validation requires external network calls or recursive data structures not expressible in CEL.

## 2. Compile-Time Type Checking, Transition Rules, and `messageExpression`

- **Compile-time compilation & caching**: When a CRD is written to `kube-apiserver`, all CEL expressions are parsed, statically type-checked against the CRD OpenAPI v3 schema, and compiled into cached, thread-safe, side-effect-free programs. Parse or type errors reject the CRD write immediately.
- **Transition rules (`oldSelf`)**: Rules referencing `oldSelf` apply strictly to **update** operations on existing objects (never `create`), enabling declarative immutability and monotonic-transition constraints.
- **`messageExpression` rules**:
  - Must statically evaluate to a `string` and takes priority over static `message` when both are specified.
  - Constant `string.format` format strings and literal argument arrays are checked at compile time for syntax, argument cardinality, and per-argument type compatibility.
  - Execution counts toward the per-evaluation runtime cost budget; if `messageExpression` fails at runtime, `kube-apiserver` falls back to `message` (or a default error message) and logs the CEL error.

## 3. Verification Checklist for Integrator Review

- Verify that `https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/2876-crd-validation-expression-language/README.md` resolves to SIG API Machinery KEP-2876.
- Confirm `x-kubernetes-validations`, compile-time typecheck/caching, update-only transition rules, and `messageExpression` fallback/cost-limit semantics match KEP-2876.
