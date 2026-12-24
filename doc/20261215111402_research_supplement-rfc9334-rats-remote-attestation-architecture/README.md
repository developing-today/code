# RFC 9334: Remote ATtestation procedureS (RATS) Architecture

- **Track / Cells**: Track B (`B268`, `B269`, `B270`)
- **Batch**: `21513-b203` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Core Roles and Conceptual Messages

RFC 9334 defines a protocol-neutral architecture for **remote attestation**, enabling a Relying Party to appraise the trustworthiness of a remote peer (such as a TEE, hardware root of trust, or network device) via cryptographic **Claims**:

- **Roles** (an implementation may combine multiple roles into one entity):
  1. **Attester**: Collects system measurements and produces signed **Evidence** about its own state.
  2. **Verifier**: Appraises incoming **Evidence** against **Endorsements** (statements from an **Endorser**, e.g., device manufacturer) and **Reference Values** (known-good measurements from a **Reference Value Provider**) using an **Appraisal Policy for Evidence**, emitting **Attestation Results**.
  3. **Relying Party**: Evaluates **Attestation Results** under its **Appraisal Policy for Attestation Results** to make authorization or admission decisions.

## 2. Topological Patterns and Trust Model

RFC 9334 formalizes two primary message-flow topologies:

1. **Passport model**: The Attester sends **Evidence** directly to the Verifier, receives back signed **Attestation Results** (the "passport"), and later presents those Attestation Results to one or more Relying Parties.
2. **Background-Check model**: The Attester sends **Evidence** directly to the Relying Party, which forwards it to a trusted Verifier for appraisal and receives **Attestation Results** back before admitting the Attester.
3. **Trust Anchor Stores & Freshness**: A Relying Party grounds trust in a Verifier by storing the Verifier's public key, certificate, or CA path in a **trust anchor store** (RFC 6024). Freshness mechanisms (nonces, synchronized epochs, or channel bindings such as TLS exporters) prevent replay of stale Evidence or Attestation Results.

## 3. Primary Sources

- RFC 9334 -- Remote ATtestation procedureS (RATS) Architecture: https://www.rfc-editor.org/info/rfc9334/
