# RFC 9794: Terminology for Post-Quantum Traditional Hybrid Schemes

- **Track / Cells:** Track A (`A922-A924`), Batch `21513-b696`
- **Primary Source:** [RFC 9794](https://www.rfc-editor.org/info/rfc9794/) (F. Driscoll, M. Parsons, B. Hale; IETF PQUIP WG; June 2025; Informational)
- **Refs:** `#21513`, `#18437`, `#20785`

## 1. Scope and Disambiguation (Section 1)

RFC 9794 establishes a shared vocabulary across IETF protocols and external standards bodies for asymmetric cryptographic constructions that combine **post-quantum** algorithms (designed against both classical adversaries and a Cryptographically Relevant Quantum Computer, CRQC) with **traditional** asymmetric algorithms (integer factorization, finite-field discrete log, elliptic-curve discrete log). It explicitly disambiguates this usage from symmetric/asymmetric "hybrid encryption" (e.g., HPKE, RFC 9180) and distinguishes:

- **Cryptographic algorithm:** Well-defined computational procedure (e.g., RSA, ECDH, ML-KEM, ML-DSA).
- **Cryptographic scheme:** Construction achieving a cryptographic outcome via one or more functions (e.g., a KEM with KeyGen, Encaps, Decaps).
- **Cryptographic protocol:** System combining schemes (e.g., TLS 1.3 key agreement, record layer, and authentication).

## 2. Primitives and Scheme Taxonomy (Section 2)

- **Component asymmetric algorithm:** An individual algorithm inside a scheme.
- **Single-algorithm scheme vs. Multi-algorithm scheme:** One vs. multiple component algorithms serving the **same** cryptographic purpose.
- **PQ/T hybrid scheme:** Multi-algorithm scheme with at least one post-quantum and at least one traditional component operating on the same input (serially or in parallel), designed so breaking the hybrid requires breaking all components.
  - **PQ/T hybrid KEM:** Combines key-establishment components providing IND-CCA security (preferred over IND-CPA **PQ/T hybrid PKE** for Internet protocols).
  - **PQ/T hybrid digital signature:** Combines signature components (parallel, composite, or nested).
- **PQ/T hybrid composite scheme (`PQ/T composite`):** Exposes the combined algorithms as a **singular interface** of the same type as its components, via a **PQ/T hybrid combiner**.
- **PQ/PQ hybrid scheme:** Multi-algorithm scheme whose components are all post-quantum algorithms (e.g., distinct mathematical assumptions).

## 3. Cryptographic Elements (Section 3)

- **Cryptographic element:** Public or private input/output data (public keys, private keys, plaintexts, ciphertexts, shared secrets, signatures).
- **Component cryptographic element:** Element belonging to one component algorithm (e.g., one keyshare in hybrid TLS).
- **Composite cryptographic element / PQ/T hybrid composite cryptographic element:** Combines multiple same-type component elements behind a single element interface using a **cryptographic element combiner** (from concatenation to a `dualPRF`).

## 4. Protocol Constructions (Section 4)

A **PQ/T hybrid protocol** uses two or more component algorithms for the **same** cryptographic functionality (at least one PQ and one traditional). A protocol that negotiates _either_ traditional _or_ PQ (never both), or pairs different functionalities (e.g., PQ KEM + PSK), is **not** a PQ/T hybrid protocol.

| Protocol Class                                        | Wire / Library Impact                                                                                                      | Examples                                                                                   |
| :---------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| Composite key establishment / data auth / entity auth | Changes concentrate in cryptographic element formats and crypto libraries; protocol fields and message flow stay unchanged | Hybrid TLS 1.3 KEM keyshare; PQ/T composite signatures; PQ/T Composite Hybrid certificates |
| Non-composite key establishment / authentication      | Changes concentrate in protocol fields, message flows, and protocol libraries; element formats stay single-algorithm       | IKEv2 multiple key exchanges (RFC 9370); PQ/T parallel PKI with separate chains            |
| PQ/T hybrid composite protocol                        | Uses _only_ composite constructions across its hybrid functions                                                            | Protocol with composite key establishment and composite data auth                          |
| PQ/T hybrid non-composite protocol                    | Uses at least one non-composite hybrid construction (may mix composite key agreement with non-composite auth)              | Composite KEM + parallel PKI                                                               |

## 5. Security and Migration Properties (Section 5)

- **PQ/T hybrid confidentiality / authentication:** Security holds as long as **at least one** component algorithm for that property remains secure (also dependent on combiner security and attacker model; a protocol can provide hybrid confidentiality without hybrid authentication).
- **PQ/T hybrid interoperability:** Operation succeeds if both parties share support for at least one component algorithm.
  - **Fundamental Trade-off:** A standalone scheme cannot simultaneously achieve hybrid interoperability and hybrid confidentiality/authentication; achieving both requires protocol-level negotiation with external **downgrade protection** (e.g., TLS supported-groups downgrade protection).
- **PQ/T hybrid backwards compatibility:** Succeeds when both parties support the traditional component, while using both when mutually supported.
- **PQ/T hybrid forwards compatibility:** Succeeds when both parties support the PQ component, while retaining the option to use both.

## 6. Certificates and PKI Models (Section 6)

- **PQ/T hybrid certificate:** Holds public keys for at least one traditional and one PQ algorithm (composite or separate). Does not alone guarantee hybrid identity authentication -- that depends on the chain of trust.
- **Certificate chain types:**
  - **Traditional / Post-quantum certificate chain:** Homogeneous single-algorithm keys and signatures throughout.
  - **PQ/T hybrid certificate chain:** Every certificate is a PQ/T hybrid certificate signed by both traditional and PQ components.
  - **PQ/T mixed certificate chain:** Mixes at least two of the three certificate types (e.g., traditional leaf under PQ intermediate/root); requires case-by-case security analysis.
  - **PQ/T parallel PKI:** One PQ chain and one traditional chain used together (a form of **multi-certificate authentication**).

## 7. Security and IANA Notes (Sections 7-8)

- Terminology-only informational RFC: no direct protocol security impact and **no IANA actions**.
