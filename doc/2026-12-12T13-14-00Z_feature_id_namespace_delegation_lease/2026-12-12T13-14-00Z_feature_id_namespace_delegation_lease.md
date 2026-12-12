# Graph-native namespace delegation leases

## Intent

Issue [#21508](https://github.com/developing-today/code/issues/21508) and IDEA-0561 call for finite renewable leases on graph-native `id.ns.delegation/v1` records alongside leased namespace bindings. The binding record (`id.ns.binding/v1`) and its resolution adapter have landed; this slice adds the verified delegation primitive without putting storage, network retrieval, cache freshness, or resolution policy in `id-core`.

## Contract

A canonical, signed `id.ns.delegation/v1` payload names one namespace graph, one non-empty typed path prefix, the namespace's declared comparison profile, one delegate publisher key, a finite positive Unix-second lease expiry, and an optional superseded delegation envelope. The envelope graph and predecessor must agree with the payload. The delegator's signature authenticates the grant record; downstream trust in the delegator remains a separate policy decision.

The delegated prefix covers a binding only if the namespace graph and comparison profile match, the binding path has the delegated prefix as a component-wise prefix under that comparison profile, the binding envelope signer equals the delegate key, and both delegation and binding leases are live at the caller-supplied time (`now < expiry`). String-prefix matches are never used.

Renewal is append-only. Only the verified delegator signer may renew, only while the prior delegation is live, and only to a strictly later expiry. Renewal preserves namespace, prefix, comparison profile, and delegate key and names the old envelope as predecessor/supersedes. Expired delegation requires a new grant.

## Decisions and rationale

- Use a minimal record (single delegate key and one prefix) rather than importing the existing space/action delegation chain. This keeps the namespace record's authority scope explicit and makes chain admission a later consumer policy.
- Store the prefix as original UTF-8 components and compare it component-wise. `Exact` compares bytes; `NfkcCaseFold` applies the same NFKC then Unicode lowercase key used by `id-store::NamePath`.
- Make the prefix non-empty in this version. An empty prefix grants the whole namespace and is too broad for this first bounded primitive.
- Keep the clock caller-supplied and keep delegator trust out of this record verifier; a valid signature is not itself authorization to delegate.

## Verified when

The focused `id-core` integration test `namespace_delegation` passes. Its oracles are: canonical signed round-trip and graph/predecessor binding; exact lease boundary and same-signer renewal; and component-prefix containment (equal/descendant accepted, sibling/ancestor/other graph/profile rejected) plus delegate-key matching. Malformed, unknown-field, wrong-domain/profile/graph/predecessor, expired and unauthorized-renewal cases fail closed.

## Change log

- 2026-12-12: Initial contract for the bounded `id.ns.delegation/v1` record and prefix-containment slice, before implementation.
