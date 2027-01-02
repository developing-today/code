# RFC 9758: Updates to the 'ipn' URI Scheme (Track C, C910-C912)

- **Batch:** `21513-b688` (Track C: `C910`, `C911`, `C912`)
- **Primary Source:** RFC 9758, _Updates to the 'ipn' URI Scheme_ (R. Taylor, E. Birrane III, IETF DTN WG, May 2025, Proposed Standard; updates RFC 6260, RFC 7116, RFC 9171) - https://www.rfc-editor.org/info/rfc9758/
- **Issue References:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Data Model (C910)

RFC 9758 formalizes every `ipn` URI as a canonical 3-tuple:

`(Allocator Identifier, Node Number, Service Number)`

1. **Allocator Identifier:** Unsigned 32-bit integer (`0..2^32-1`) identifying the numbering authority responsible for assigning Node Numbers.
2. **Node Number:** Unsigned 32-bit integer (`0..2^32-1`) uniquely identifying a Bundle Protocol (BP) node within the scope of its Allocator Identifier.
3. **Fully Qualified Node Number (FQNN):** The pair `(Allocator Identifier, Node Number)`. Every `ipn` node identity is globally unambiguous only as an FQNN.
4. **Service Number:** Unsigned 64-bit integer identifying a specific service/application endpoint on the node. Service Number `0` MUST identify the Administrative Endpoint defined in RFC 9171.

### 1.1 Default Allocator and Reserved Values

| Construct                | Tuple `(Allocator, Node, Service)` | Normative Rules                                                                                                                                                                                                                             |
| :----------------------- | :--------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Default Allocator        | `(0, *, *)`                        | IANA is the Default Allocator (`0`). Omitting the Allocator Identifier in text form defaults to `0`.                                                                                                                                        |
| Null `ipn` URI           | `(0, 0, 0)`                        | Canonical text `ipn:0.0` or `ipn:0.0.0`, semantically equivalent to `dtn:none`. Any `(0, 0, non-zero)` tuple is invalid and MUST be treated as the Null `ipn` URI.                                                                          |
| LocalNode `ipn` URI      | `(0, 4294967295, s)`               | Node Number `2^32-1` (`0xFFFFFFFF`). Recommended text form is `ipn:!.s` (for example `ipn:!.7`). MUST NOT leave the local node, MUST NOT appear as a BPSec security source, and MUST NOT be advertised in discovery or TCPCLv4 `SESS_INIT`. |
| Private Use Node Numbers | `(0, 1..0x3FFF, *)`                | Allocated for local/private administrative use under the Default Allocator. MUST NOT cross administrative domain boundaries.                                                                                                                |
| Administrative Endpoint  | `(a, n, 0)`                        | Service Number `0` MUST identify the BP Administrative Endpoint per RFC 9171.                                                                                                                                                               |

## 2. Text Syntax and BPv7 CBOR Encoding (C911)

### 2.1 Text Syntax (Section 4.1)

The ABNF grammar defines:

`ipn:[<allocator-identifier>.]<node-number>.<service-number>`

- Integer components MUST NOT contain leading zeros (a single `0` is valid).
- The `!` shorthand represents the LocalNode FQNN `(0, 4294967295)` in text form (`ipn:!.<service-number>`).
- Allocator ranges are power-of-2 aligned (`S = 2^N` with `N` trailing zero bits) to support prefix/mask delegation without fragmentation.

### 2.2 BPv7 CBOR Encoding (Section 6)

In Bundle Protocol version 7 (BPv7, RFC 9171), `ipn` Endpoint Identifiers use `uri-code = 2` and support two CBOR array encodings for the scheme-specific part:

1. **2-element encoding:** `[fqnn_uint64, service-number]`, where the upper 32 bits of `fqnn_uint64` encode `Allocator Identifier` and the lower 32 bits encode `Node Number`. This form is backwards-compatible with RFC 9171 and is RECOMMENDED whenever `Allocator Identifier == 0`.
2. **3-element encoding:** `[allocator-id, node-number, service-number]`. This form is RECOMMENDED for non-default allocators (`allocator-id != 0`) unless interoperability with legacy BPv7 receivers requires 2-element encoding.

### 2.3 EID Matching, Late Binding, and BPv6 Restrictions

- **EID Matching (Section 6.4):** Implementations MUST compare decoded 3-tuples `(Allocator Identifier, Node Number, Service Number)` regardless of whether an EID arrived in 2-element or 3-element CBOR encoding.
- **Late Binding (Section 7.5):** `ipn` URI components are pure names, never topological routing locators; routing resolution MUST occur via late binding.
- **BPv6 Interoperability (Section 7.4):** Non-default Allocator Identifiers (`allocator-id != 0`) MUST NOT be used with BPv6.

## 3. IANA Registries and Conformance Checklist (C912)

RFC 9758 Section 9 establishes and updates three IANA registries:

1. **`'ipn'` Scheme URI Allocator Identifiers:**
   - `0..0xFFFF`: Expert Review (single-ID allocations only).
   - `0x10000..0x3FFFFFFF`: Expert Review.
   - `0x40000000..0x7FFFFFFF`: Experimental Use.
   - `0xEE000..0xEEFFF`: Example Range.
2. **`'ipn'` Scheme URI Default Allocator Node Numbers** (renamed from `CBHE Node Numbers`):
   - `0`: Null `ipn` URI.
   - `1..0x3FFF`: Private Use.
   - `0x4000..0xFFFFFFFE`: Expert Review.
   - `4294967295` (`0xFFFFFFFF`): LocalNode.
3. **`'ipn'` Scheme URI Well-Known Service Numbers for BPv7:**
   - `0`: Administrative Endpoint.
   - `1..127`: Private Use.
   - `128..255`: Standards Action.
   - `0x0100..0x7FFF`: Private Use.
   - `0x8000..0xFFFF`: Specification Required.
   - `0xEEE0..0xEEEF`: Example Range.

### 3.1 Verification Assertions

- Parser rejects leading zeros on any numeric component while accepting `0` and `!` shorthand.
- Decoder normalizes 2-element `[fqnn_uint64, svc]` and 3-element `[alloc, node, svc]` CBOR representations to identical 3-tuples before EID equality comparison.
- `(0, 0, non-zero)` normalizes to Null `(0, 0, 0)` without raising an unhandled exception.
- Outbound bundle forwarding, BPSec security source checks, and TCPCLv4 `SESS_INIT` reject LocalNode `(0, 4294967295, *)`.
- Domain-boundary egress policy blocks Default Allocator Private Use node numbers (`1..0x3FFF`).

## Fleet Schedule Registry Cross-Reference

- Registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (canonical inventory of scheduled jobs and verification commands; audited at `base_sha` `fa7052e9f50c04833019754ad60ee6a9b466543d` during run `20270102-1714z`).
- Seeded slice `#1`: `## Surface 4 — GitHub Actions schedules (98 entries)` (L792-L912, `sha256[:12]=a404d15ad084`) under seed `Gemini|2027-01-02T17:14:38Z`.
- Surface 4 parity check (L792-L912): `106/107` `on.schedule` workflows matched across `202` workflow files (including quoted `"on":` in `branch-cleanup.yml`; `missing=['tofu-cloudflare.yml']`, `extra=['github-backup-archive.yml', 'pm-console-edge-deploy.yml', 'workflow-lint.yml']`).
- Scope note: Strictly additive doc cross-reference linking the RFC 9758 `ipn` URI scheme note to the central fleet schedule registry (`Refs #8805`, `Refs #20785`, `Refs #21513`).
