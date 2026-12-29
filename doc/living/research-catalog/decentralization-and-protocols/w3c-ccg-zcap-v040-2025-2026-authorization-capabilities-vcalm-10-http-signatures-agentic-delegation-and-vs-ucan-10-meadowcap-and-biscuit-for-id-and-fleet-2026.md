# W3C CCG Authorization Capabilities (`zcap` `v0.4.0`, 2025–2026): Root/Delegated Chains, `VCALM 1.0`, HTTP Signatures & Agentic Delegation vs. UCAN 1.0, Meadowcap & Biscuit for `id` and `fleet`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Program Alignment**: Research Library (`#20785`), `id`, `fleet`, `super`, `launchpad`
- **Audit Date**: 2026-12-28
- **Status**: Active reference (object-capability authorization & decentralized/agentic delegation)

## Executive Summary

**W3C CCG Authorization Capabilities (`zcap`)**—formerly styled `ZCAP-LD` and standardized to lowercase `zcap` in July 2026 (`w3c-ccg/zcap-spec#62`, now at **[`v0.4.0`, October 20, 2026](https://w3c-ccg.github.io/zcap-spec/)**) —is the W3C Credentials Community Group's object-capability (ocap) specification built over JSON-LD, Decentralized Identifiers (DIDs), and W3C [Verifiable Credential Data Integrity 1.0](https://www.w3.org/TR/vc-data-integrity/).

In late 2026, `zcap` sits at the center of two converging ecosystems:

1. **Standardized Verifiable Credential Lifecycle APIs**: W3C **[VCALM v1.0](https://www.w3.org/TR/vcalm-1.0/)** (December 15, 2026) uses `zcap`'s `invocationTarget` and `allowedAction` semantics to enforce least-privilege HTTP access without ambient bearer tokens.
2. **Cross-Organizational Agentic Delegation**: DIF's [_Delegated Authority Evaluations v1.0 Preview_](https://identity.foundation/delegated-authority-evaluations/) and IETF [`draft-helixar-hdp-agentic-delegation-02`](https://datatracker.ietf.org/doc/draft-helixar-hdp-agentic-delegation/02/) (September 11, 2026) evaluate `zcap` alongside **UCAN 1.0**, **Cedar**, and **AuthZEN** for bounded, attenuated, confused-deputy-resistant delegation to autonomous agents.

For `id`, `fleet`, and `launchpad`, `zcap` illuminates a concrete architectural trade-off against **UCAN 1.0** (DAG-CBOR/CID proof graphs), **Meadowcap** (Willow namespace/path/time capabilities), and **Biscuit** (Datalog-attenuated tokens): `zcap` carries the **entire delegation chain inline** and binds natively to HTTP Signatures and W3C DIDs, at the cost of JSON-LD canonicalization overhead and online revocation checks.

## Architecture & Wire Model (`zcap` `v0.4.0`)

### 1. Root Capabilities vs. Delegated Capabilities

Authority in `zcap` starts with a **Root Capability** (`urn:zcap:root:<percent-encoded-target-URL>`) that represents the target resource's own root of trust ([zcap v0.4.0](https://w3c-ccg.github.io/zcap-spec/)):

```json
{
  "@context": "https://w3id.org/zcap/v1",
  "id": "urn:zcap:root:https%3A%2F%2Fexample.com%2Ffoo",
  "controller": "did:key:example",
  "invocationTarget": "https://example.com/foo"
}
```

- **Local Trusted Dereferencing**: A root `zcap` carries **no** delegation proof; verifiers MUST dereference it locally from trusted state rather than trusting a caller-supplied root document.
- **Pinned JSON-LD Context**: Every `zcap` requires `@context: "https://w3id.org/zcap/v1"` (SHA-256 digest `4c0bd364bf3a5215779c0b636e14bcdf1d6818dae002bc7580237bcf8d2a72e0`).
- **Delegation Chains & Attenuation**: A controller delegates a subset of authority by signing a child document referencing `parentCapability`, narrowing `invocationTarget` (including URL path-prefix or query-based attenuation), restricting `allowedAction`, and attaching `caveat` constraints—signed with the W3C Data Integrity proof purpose **`capabilityDelegation`**.

### 2. Dual Invocation Surfaces & 2026 Proof-Rule Clarification (`#103`)

`zcap` is transport-agnostic (applicable to HTTP, DHTs, or P2P envelopes) and defines two invocation encodings:

- **Invocation HTTP Requests**: Attaching `capability-invocation` and HTTP Signature headers directly to an HTTP request (used by `VCALM v1.0`).
- **Invocation JSON Objects**: Attaching an embedded `capabilityInvocation` proof to a JSON-LD document's proof set.

In September 2026 ([`w3c-ccg/zcap-spec#103`](https://github.com/w3c-ccg/zcap-spec/issues/103)), editors clarified and unified root vs. delegated invocation verification: an invocation MUST carry a `capabilityInvocation` proof whose verification method either matches the invoked capability's `controller` URI directly or is explicitly authorized for `capabilityInvocation` in the identifier document resolved from that `controller`.

## Comparative Matrix: `zcap v0.4.0` vs. `UCAN 1.0`, `Meadowcap` & `Biscuit`

| Dimension                  | W3C CCG `zcap v0.4.0`                                                                          | `UCAN 1.0`                                                          | Willow `Meadowcap`                                                      | `Biscuit`                                        |
| :------------------------- | :--------------------------------------------------------------------------------------------- | :------------------------------------------------------------------ | :---------------------------------------------------------------------- | :----------------------------------------------- |
| **Wire Encoding**          | JSON-LD (`https://w3id.org/zcap/v1`) + Data Integrity / HTTP Signatures                        | DAG-CBOR + `varsig` (binary, compact)                               | Binary capability chain over Willow `(namespace, subspace, path, time)` | Protobuf + Datalog blocks (Ed25519)              |
| **Proof Chain Resolution** | **Full chain carried inline** in invocation                                                    | Proofs referenced by **CID** (resolved from local store or network) | Linear delegation chain carried with sync/read/write ops                | Self-contained multi-block token                 |
| **Offline Verification**   | Offline if all controllers use self-certifying DIDs (`did:key`); otherwise needs DID doc cache | Offline with `did:key` + cached CID proof closure                   | Fully offline / local-first P2P                                         | Fully offline against root public key            |
| **Attenuation Model**      | URL path/query prefix narrowing, `allowedAction` subset, extensible `caveat` vocabulary        | Structured policy predicates (`not`, `and`, `or`, `==`, `<=`)       | Strict 3D area narrowing (`subspace`, `path` prefix, `time` range)      | Expressive Datalog facts & checks                |
| **Revocation**             | Online verifier check (no universal in-band revocation)                                        | Online / separate revocation message propagation                    | Out-of-band / epoch rotation                                            | Online revocation-ID list                        |
| **Ecosystem Fit (2026)**   | W3C `VCALM 1.0`, DID ecosystems, HTTP APIs, agentic delegation evals                           | IPFS/Iroh/Storacha, local-first RPC, cross-org services             | Willow P2P data sync (`id` local-first sync)                            | Microservices, `fleet`/`launchpad` edge gateways |

_Sources: [zcap v0.4.0](https://w3c-ccg.github.io/zcap-spec/), [W3C VCALM v1.0](https://www.w3.org/TR/vcalm-1.0/), [DIF Delegated Authority Evaluations v1.0 Preview](https://identity.foundation/delegated-authority-evaluations/), [IETF draft-helixar-hdp-agentic-delegation-02](https://datatracker.ietf.org/doc/draft-helixar-hdp-agentic-delegation/02/), and [arXiv:2605.11487v1](https://arxiv.org/html/2605.11487v1)._

## Failure Modes & Design Trade-Offs

1. **JSON-LD & Canonicalization Complexity**: Unlike DAG-CBOR (`UCAN 1.0`) or Protobuf (`Biscuit`), JSON-LD Data Integrity proofs rely on RDF Dataset Canonicalization (URDNA2015/RDFC-1.0), adding parser/bundle weight in constrained Wasm or Android runtimes unless restricted to a fixed static `@context`.
2. **Unknown Caveat Semantics**: As noted in DIF's [_Delegated Authority Evaluations_](https://identity.foundation/delegated-authority-evaluations/), verifiers MUST fail closed on unrecognized `caveat` types and enforce monotonic attenuation at every hop so an unrestricted intermediate delegation cannot widen earlier restrictions.
3. **Header Bloat on Deep Chains**: Carrying full JSON-LD chains inside HTTP headers hits reverse-proxy / Cloudflare Workers header-size limits quickly (4–16 KiB) on multi-hop agentic delegations—favoring short chain depths or body/CID indirection.
4. **Revocation Latency Across Partitions**: Every delegated capability system (`zcap`, `UCAN`, `Biscuit`) shares the fundamental CAP trade-off: verification can be 100% offline with `did:key`, but **revocation is always online** (or bounded by short capability TTLs).

## Cross-Platform, Wasm & Android Implications

- **Android & Wasm (`id` / `launchpad`)**: Prefer self-certifying `did:key` controllers with short TTLs for offline mobile/Wasm verification so clients avoid network DID resolution during sporadic connectivity. If HTTP API interoperability with W3C `VCALM` or external enterprise identity providers is required, expose `zcap` at the HTTP gateway edge (Cloudflare Workers / `fleet` ingress) rather than embedding RDFC-1.0 canonicalization inside lightweight Wasm/Roc bundles.

## Concrete Relevance for `developing-today/code` (`id`, `fleet`, `launchpad`)

1. **Keep Internal P2P/Sync on `UCAN 1.0` / `Meadowcap` & Edge Service Auth on `Biscuit` / `SPIFFE`**: For `id`'s local-first Iroh/Willow sync and `fleet` internal RPC, binary `UCAN 1.0` (DAG-CBOR) and `Meadowcap` avoid JSON-LD canonicalization and HTTP header bloat.
2. **Use `zcap v0.4.0` Only as an Interop Adapter for W3C / Agentic HTTP APIs**: When `launchpad` or `fleet` integrates with W3C `VCALM 1.0` services or external agentic-delegation gateways expecting `capabilityInvocation` HTTP Signatures, translate incoming `zcap` invocations at the edge into internal short-lived capabilities, enforcing fail-closed caveat validation and strict URL-prefix attenuation.
3. **Enforce Short TTLs + Explicit Chain-Depth Caps**: Regardless of whether `zcap`, `UCAN 1.0`, or `Biscuit` is used for autonomous agents in `fleet`, cap delegation depth and require short expirations to bound the online-revocation window.

## Related Research Catalog Entries

- [UCAN 1.0 Delegation & Invocation (2025–2026): DAG-CBOR, `varsig`, Policy Attenuation & Offline Capabilities](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md)
- [Meadowcap Capabilities vs. Keyhive & UCAN for `id`](./meadowcap-capabilities-vs-keyhive-and-ucan-for-id.md)
- [Biscuit vs. UCAN vs. Macaroons Capability Tokens](./biscuit-vs-ucan-vs-macaroons-capability-tokens-starter.md)
- [IETF WIMSE (2025–2026): WIT, WPT, HTTP Signatures, AIMS & GNAP (`RFC 9635`/`RFC 9767`) vs. SPIFFE & UCAN for `id` and `fleet`](./ietf-wimse-2025-2026-wit-wpt-http-signatures-aims-and-gnap-rfc9635-rfc9767-vs-spiffe-and-ucan-for-id-and-fleet-2026.md)
- [SD-JWT (`RFC 9901`), SD-CWT & `did:webvh` 1.0–2.0-alpha (2025–2026): Selective Disclosure, Verifiable History & Witnesses vs. `did:plc` and UCAN](./sd-jwt-rfc9901-sd-cwt-and-did-webvh-10-to-20-alpha-2025-2026-selective-disclosure-verifiable-history-and-witnesses-vs-did-plc-and-ucan-for-id-and-launchpad-2026.md)
- [ActivityPub FEP-8b32, FEP-ef61, FEP-fe34 & Fedify 2.4 (2025–2026): EdDSA/ML-DSA-44 Object Integrity Proofs & Portable `did:key` Objects vs. ATProto & Willow](./activitypub-fep-8b32-fep-ef61-fep-fe34-and-fedify-24-2025-2026-eddsa-mldsa44-object-integrity-proofs-portable-did-key-objects-vs-atproto-and-willow-for-id-2026.md)
