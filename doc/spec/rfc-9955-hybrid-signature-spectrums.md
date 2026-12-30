# RFC 9955: Hybrid Signature Spectrums

## Document Metadata

- **RFC Number:** 9955
- **Title:** Hybrid Signature Spectrums
- **Category:** Informational (IETF Stream)
- **Working Group / Area:** Post-Quantum Use In Protocols (PQUIP) / Security Area (SEC)
- **Published:** July 2026
- **Authors:** N. Bindel (SandboxAQ), B. Hale (Naval Postgraduate School), D. Connolly (SandboxAQ), F. Driscoll (UK NCSC)
- **DOI:** `10.17487/RFC9955`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9955/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9955 provides a taxonomy, design-goal framework, and security trade-off analysis for **single-signer, single-verifier hybrid digital signature schemes** (typically combining a traditional signature algorithm with a post-quantum signature algorithm). It does **not** standardize a single concrete combiner; instead, it equips protocol designers and standards working groups with precise terminology (building on RFC 9794 and RFC 9954) and maps the inherent tensions between non-separability, backwards compatibility, cryptographic approval, and unforgeability.

## 2. Core Design Goals (Section 1.3)

RFC 9955 catalogues ten primary design goals that hybrid signature constructions trade off:

1. **Hybrid Authentication / Hybrid Unforgeability:** The hybrid signature achieves EUF-CMA security as long as at least one component algorithm remains unforgeable.
2. **Proof Composability:** Security proofs remain modular and composable across protocols.
3. **Weak Non-Separability (WNS):** Stripping a component signature leaves detectable evidence (an artifact) that a hybrid signature was originally produced.
4. **Strong Non-Separability (SNS):** Stripping a component signature causes standalone verification of the remaining component to fail algorithmically.
5. **Backwards Compatibility:** Legacy verifiers unaware of the new algorithm can still verify the traditional component.
6. **Forwards Compatibility:** Future verifiers can deprecate the legacy component cleanly.
7. **Simultaneous Verification (SV):** Verification of all components is cryptographically entangled so both succeed or fail together, preventing early-exit or fault-injection bypasses.
8. **Hybrid Generality:** Combiner works across arbitrary component signature schemes without bespoke algebraic structure.
9. **High Performance:** Minimal CPU and latency overhead beyond summing component costs.
10. **High Space Efficiency and Minimal Duplicate Information:** Compact keys, signatures, and certificates without redundant metadata.

## 3. The Non-Separability Spectrum (Section 2, Figure 1)

RFC 9955 orders hybrid signature schemes along a four-level **Non-Separability Spectrum**:

| Level | Category                                    | Stripping Behavior                                                                                                   | Typical Mechanism                                                                                   |
| ----- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| 1     | **No Non-Separability**                     | Component signature can be stripped cleanly with zero evidence                                                       | Bare concatenation `(sig_1, sig_2)` over raw message                                                |
| 2     | **Weak Non-Separability (WNS)**             | Stripping leaves detectable metadata/policy evidence, but standalone verification of one component may still succeed | Artifact embedded in message, signature metadata, certificate, protocol negotiation, or policy      |
| 3     | **Strong Non-Separability (SNS)**           | Stripping a component causes standalone verification to **fail**                                                     | Algorithmic binding inside the signed payload/combiner (e.g., nesting or domain-separated pre-hash) |
| 4     | **SNS with Simultaneous Verification (SV)** | Verification is fused/entangled; neither component can be verified or bypassed independently                         | Fused combiner such as shared Fiat-Shamir challenge `c = Hash((comm_1                               |     | comm_2) |     | Hash2(message))` |

## 4. Artifact Locations and Construction Categories (Section 3, Tables 1-2)

Hybridization artifacts (evidence binding components together) can reside at three layers:

- **Algorithm Layer:** Inside the signature value itself.
- **Protocol Layer:** Inside the certificate, key format, or protocol handshake negotiation.
- **Policy Layer:** Inside the signed message content or domain-separation prefix.

RFC 9955 compares **11 canonical construction cases** grouped into three structural families:

1. **Concatenation (Cases 1-4):** Both component algorithms sign the message (optionally with policy/protocol/signature artifacts) and their outputs are concatenated.
2. **Nesting (Cases 5-7):** The outer component algorithm signs the message together with the inner component signature (and optional artifacts), achieving SNS for the inner component.
3. **Fused Hybrid (Cases 8-11):** Internal cryptographic steps of the two algorithms are intertwined -- for example, computing a shared Fiat-Shamir challenge `c = Hash((comm_1 || comm_2) || Hash2(message))` -- enabling SNS with Simultaneous Verification (SV) at the cost of reduced generality and higher approval burden.

## 5. The Need-for-Approval Spectrum (Section 4, Figure 2)

Regulatory regimes (such as NIST FIPS 140 "FIPS mode") impose constraints on cryptographic modules. RFC 9955 maps four points along the **Need for Approval Spectrum**:

1. **New Algorithm:** Requires full standardization and independent validation as a brand-new signature primitive (typical of fused hybrids).
2. **No Approved Software Module:** Combiner modifies internals of component algorithms so existing validated modules cannot be invoked unmodified.
3. **1-out-of-n Approved Software Module:** At least one component runs inside an unmodified, approved cryptographic module (aligned with NIST FIPS 140 transitional guidance).
4. **All Approved Software Modules:** Every component runs inside an unmodified approved module, with the combiner acting strictly as an outer wrapper.

## 6. EUF-CMA Security and Fundamental Trade-Offs (Sections 5, 6)

### Component Algorithm Message Forgery (Section 5)

Concatenated and nested hybrid constructions are vulnerable to **component algorithm message forgery** and cross-protocol attacks if the same signing key pair is reused across both hybrid and standalone single-algorithm contexts. **WNS alone is insufficient** to prevent this attack; protocols MUST either:

- Strictly prohibit key reuse between hybrid and single-algorithm contexts (key separation), **or**
- Use a construction providing **Strong Non-Separability (SNS)**.

### Mutual Exclusions (Section 6)

RFC 9955 proves three fundamental mutual exclusions that protocol architects cannot satisfy simultaneously:

1. **Backwards Compatibility vs. Strong Non-Separability (Section 6.1):** If a legacy verifier must be able to strip the post-quantum component and validate the traditional component alone, SNS is impossible by definition.
2. **Backwards Compatibility (when exercised) vs. Hybrid Unforgeability (Section 6.2):** Any deployment path that falls back to verifying only the traditional component forfeits hybrid unforgeability against a quantum adversary.
3. **Simultaneous Verification vs. Low Need for Approval (Section 6.3):** Achieving true Simultaneous Verification requires fusing internal cryptographic states (e.g., shared challenges), which precludes treating the components as unmodified, pre-approved black-box modules.

## 7. IANA Considerations (Section 8)

RFC 9955 requires **no IANA actions**.

## 8. Implementation and Protocol Design Checklist

- [ ] Explicitly classify target protocol requirements on the Non-Separability Spectrum (None / WNS / SNS / SNS+SV) before selecting a combiner.
- [ ] Enforce strict key separation so keys generated for hybrid signing are never reused in standalone single-algorithm contexts.
- [ ] Document whether NIST FIPS 140 1-out-of-n unmodified module execution is required (which rules out fused SV combiners).
- [ ] Avoid claiming hybrid unforgeability on code paths that permit backwards-compatible single-component fallback verification.

## 9. Normative and Informative References

- RFC 9794: Terminology for Post-Quantum Traditional Hybrid Schemes
- RFC 9954: Hybrid Key Exchange in TLS 1.3
- NIST FIPS 140-3: Security Requirements for Cryptographic Modules
