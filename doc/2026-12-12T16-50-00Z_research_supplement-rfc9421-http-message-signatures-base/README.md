# Track C Supplement (C91-C93): RFC 9421 HTTP Message Signatures, Derived Components & Signature Base

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track C (HTTP, Networking & Web Standards) -- `C91`, `C92`, `C93`
- **Created**: 2026-12-12T16:50:00Z

## 1. Scope & Motivation

TLS protects HTTP messages hop-by-hop, but reverse proxies, API gateways, and
multi-party webhooks often terminate TLS before the origin receives the
request. RFC 9421 (February 2024) standardizes end-to-end cryptographic
signing and verification of selected HTTP message components using Structured
Field Values, replacing ad-hoc header-signing schemes that suffered from
ambiguous canonicalization.

## 2. `Signature-Input` and `Signature` Structured Fields (`C91`)

| HTTP Header           | Structured Field Type        | Role in RFC 9421                                                                                                                                                                                 |
| --------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`Signature-Input`** | Dictionary of Inner Lists    | Declares one or more labeled signatures (e.g., `sig1=(...)`), the ordered list of covered component identifiers, and signature parameters (`created`, `expires`, `keyid`, `alg`, `nonce`, `tag`) |
| **`Signature`**       | Dictionary of Byte Sequences | Carries the raw binary signature bytes keyed by the exact same label (`sig1=:...:`), enabling multiple independent signers to attach coexisting signatures to one message                        |

- **Multiple Signers & Verifiers**: Because both headers are Structured Field
  Dictionaries keyed by label, an intermediary can append a second signature
  (`sig2`) without invalidating the origin client's `sig1`.

## 3. Derived Components & Signature Base Canonicalization (`C92`)

- **Derived Components (`@`-Prefixed)**: Beyond regular HTTP header fields
  (normalized to lowercase field names), RFC 9421 defines `@`-prefixed derived
  components including `@method`, `@target-uri`, `@authority`, `@scheme`,
  `@request-target`, `@path`, `@query`, `@query-param`, and `@status`.
- **Deterministic Signature Base**: Both signer and verifier construct an
  identical multi-line ASCII _signature base_ string:
  1. One line per covered component identifier in the exact order listed in
     `Signature-Input`: `"<component-id>": <canonical-value>`.
  2. A final mandatory `"@signature-params": <inner-list-with-params>` line
     (with no trailing newline), binding the covered-component list and
     metadata (`created`, `expires`, `keyid`, `alg`) cryptographically into the
     signed bytes so an attacker cannot strip parameters or reorder components.
- **No Duplicate Identifiers**: Every component identifier in a single
  signature's covered list must be unique, preventing ambiguous multi-header
  concatenation attacks.

## 4. Body Integrity Composition & Security Checklist (`C93`)

- **Binding Payload Integrity**: RFC 9421 signs HTTP metadata and header fields
  directly; to protect the HTTP message body, pair it with RFC 9530
  `Content-Digest` and include `"content-digest"` inside the covered components
  list of `Signature-Input`.
- **Replay & Downgrade Hardening**:
  - Always cover `@method`, `@authority`, and `@path` (or `@target-uri`) so a
    signed request cannot be replayed against a different endpoint or HTTP
    method.
  - Enforce bounded `created` and `expires` timestamps plus optional `nonce`
    tracking for state-changing requests.
  - Never infer the verification key's algorithm solely from the untrusted
    `alg` parameter; bind each `keyid` to a pinned algorithm on the verifier.

## 5. Primary References

- RFC 9421 -- HTTP Message Signatures (IETF Standards Track, February 2024):
  https://www.rfc-editor.org/info/rfc9421/
