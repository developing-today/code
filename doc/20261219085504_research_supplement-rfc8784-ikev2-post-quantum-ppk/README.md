# Research Supplement: RFC 8784 Mixing Preshared Keys in IKEv2 for Post-quantum Security

- **Batch**: `21513-b387` (Track B, cells `B514-B516`)
- **Primary Source**: S. Fluhrer, P. Kampanakis, D. McGrew, V. Smyslov, "Mixing Preshared Keys in the Internet Key Exchange Protocol Version 2 (IKEv2) for Post-quantum Security," RFC 8784, June 2020 (<https://www.rfc-editor.org/info/rfc8784/>)
- **IANA Registry**: IKEv2 Parameters (<https://www.iana.org/assignments/ikev2-parameters>)

## 1. Motivation and Scope

Classic Diffie-Hellman key exchange in IKEv2 (RFC 7296) is vulnerable to "harvest now, decrypt later" attacks by a future cryptanalytically relevant quantum computer (CRQC), whereas symmetric primitives retain quantum resistance with sufficient key length. RFC 8784 defines a minimal extension to IKEv2 that mixes an out-of-band Post-quantum Preshared Key (PPK) into key derivation during `IKE_AUTH` so resulting IPsec Child SA traffic keys (and subsequent rekeyed IKE SAs) are protected against passive quantum adversaries without replacing existing IKEv2 peer authentication.

## 2. Protocol Notifications and Wire Mechanics

RFC 8784 registers three IKEv2 Status Notify Message Types with IANA:

- **`USE_PPK` (16435)**: Exchanged in `IKE_SA_INIT` to negotiate PPK support between initiator and responder.
- **`PPK_IDENTITY` (16436)**: Sent by the initiator in `IKE_AUTH` carrying `PPK_ID` (first octet is `PPK_ID` Type: `PPK_ID_OPAQUE` = 1 or `PPK_ID_FIXED` = 2; 0 reserved, 3-127 IANA reserved, 128-255 private use) so the responder can look up the matching PPK.
- **`NO_PPK_AUTH` (16437)**: Optional initiator fallback payload containing an AUTH value computed without PPK, allowing graceful fallback to non-PPK authentication if the responder lacks the referenced `PPK_ID` and policy permits fallback.

## 3. Key Mixing and Security Properties

- **Key Derivation**: When PPK is active, the PPK is mixed via `prf+` into `SK_d`, `SK_pi`, and `SK_pr` (while `SK_ei`, `SK_er`, `SK_ai`, `SK_ar` of the initial IKE SA remain unchanged to keep `IKE_AUTH` changes minimal). Because Child SA keys and subsequent IKE SA rekeys derive from `SK_d`, IPsec traffic gains post-quantum confidentiality; immediately rekeying the initial IKE SA extends protection to the new IKE SA.
- **Parallel Check**: PPK mixing runs alongside, rather than replacing, standard IKEv2 authentication.
- **Operational Guidance**: Sharing a single group PPK across many peers increases theft exposure and compromises all group traffic if leaked; RFC 8784 marks group PPKs as NOT RECOMMENDED. (Later RFC 9867 extends PPK usage to `IKE_INTERMEDIATE` and rekeys to protect initial IKE SA traffic as well.)

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that RFC 8784 and IANA registry URLs resolve.
