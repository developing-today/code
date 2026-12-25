# Research Supplement: RFC 9383 -- SPAKE2+, an Augmented Password-Authenticated Key Exchange (PAKE)

- **Track / Cells**: Track B (`B346`-`B348`)
- **Batch**: `21513-b261`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

RFC 9383 (Independent Submissions Stream Informational RFC, published September 2023; authors Tim Taubert and Christopher A. Wood) specifies **SPAKE2+**, an **augmented** (asymmetric) Password-Authenticated Key Exchange protocol split out from the balanced SPAKE2 work (RFC 9382). Unlike balanced SPAKE2 where both peers hold password-equivalent material, SPAKE2+ separates the **Prover** (who knows the password) from the **Verifier** (who stores only a password-derived registration record `w0` and group element `L = w1*P`), preventing immediate impersonation from a leaked verifier database without an offline dictionary attack.

## 2. Protocol Mechanics and Confirmation Ordering

1. **Roles and Offline Registration**:
   - In a prime-order subgroup of order `p` inside group `G` of order `p*h` (cofactor `h`, identity element `I`), offline registration derives two scalars `(w0, w1)` from the password via a memory-hard KDF/PBKDF.
   - The Verifier stores `(w0, L)` where `L = w1*P` (never storing `w1` or the plaintext password).
2. **Online Authentication Shares**:
   - **Prover**: picks uniform `x` in `[0, p-1]`, computes `shareP = X = x*P + w0*M`, and sends `shareP` to the Verifier.
   - **Verifier**: picks uniform `y` in `[0, p-1]`, computes `shareV = Y = y*P + w0*N`, and sends `shareV` to the Prover. (Security proofs hold even if `N = I`, the identity element.)
   - **Mandatory Cofactor Subgroup Check**: Both Prover and Verifier MUST validate that received public elements belong to the large prime-order subgroup and MUST abort immediately if multiplying a received element `V` by cofactor `h` yields `I` (`V*h = I`), preventing small-subgroup confinement attacks.
3. **Transcript (`TT`), Context Binding, and Key Schedule**:
   - The transcript begins with an application-specific `Context` string (for example, protocol name, version, ciphersuite, and PBKDF parameters), followed by length-prefixed `idProver` and `idVerifier` (which SHOULD be non-empty unless implicit to prevent unknown key-share attacks), shares, and derived group elements.
   - Both sides derive `K_main`, `K_shared`, `K_confirmP`, and `K_confirmV`.
4. **Strict Confirmation Ordering**:
   - The **Verifier MUST send `confirmV` first** (`HMAC(K_confirmV, shareP)`).
   - After verifying `confirmV`, the **Prover responds with `confirmP`** (`HMAC(K_confirmP, shareV)`).
   - The Verifier MUST NOT transmit application data until it has received and verified `confirmP`.

## 3. Standards Positioning (RFC 9383 vs. CFRG PAKE Selection)

- RFC 9383 explicitly notes that SPAKE2+ was published on the **Independent Submissions Stream** (not IETF/IRTF endorsed) and was **not** selected by the CFRG PAKE competition (which selected **CPace** for balanced PAKE and **OPAQUE** for augmented PAKE). SPAKE2+ remains widely deployed in constrained ecosystems (such as Matter/IoT provisioning) due to its minimal group-operation footprint and official RFC 9383 Appendix C test vectors.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216175503_research_supplement-rfc9383-spake2-plus-augmented-pake/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- RFC 9383: SPAKE2+, an Augmented Password-Authenticated Key Exchange (PAKE) Protocol (`https://www.rfc-editor.org/info/rfc9383/`)
- RFC Editor SPAKE2 subject index: `https://www.rfc-editor.org/subjects/spake2/`
- IETF Datatracker history (`draft-bar-cfrg-spake2plus`): `https://datatracker.ietf.org/doc/draft-bar-cfrg-spake2plus/history/`
