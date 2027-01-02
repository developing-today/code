# Track H (H907-H909): Optional Processing of Stateful PCEP Objects (RFC 9753)

- Batch: `21513-b687` (`offset-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9753: Extension for Stateful PCE to Allow Optional Processing of PCEP Objects](https://www.rfc-editor.org/info/rfc9753/) (C. Li, H. Zheng, S. Litkowski, IETF PCE WG, April 2025, Proposed Standard; updates RFC 8231)

## 1. H907: Capability Negotiation via the RELAX (R) Bit

RFC 9753 updates RFC 8231 so PCEP speakers can mark entire objects (not individual TLVs) as optional to process during stateful PCE exchanges (`PCRpt`, `PCUpd`, `PCInitiate`).

- **STATEFUL-PCE-CAPABILITY TLV Flag Bit 17 (`R` / `RELAX`)**: Allocated in the IANA `STATEFUL-PCE-CAPABILITY TLV Flag Field` registry.
- **Mutual Advertisement Requirement**: Both PCC and PCE MUST set the `R` flag in their `OPEN` messages to activate `P` and `I` flag processing on stateful PCEP messages.
- **Fallback Rule**: If a PCEP speaker does not set `R=1` but receives stateful PCEP objects with `P` or `I` bits set, it MUST ignore those flags.

## 2. H908: P Flag (Processing-Rule) and I Flag (Ignore) Semantics

- **P Flag in `PCRpt`, `PCUpd`, and `PCInitiate` (Section 3.2)**:
  - `P=1` requires the peer to process the object; `P=0` marks the object optional (may be ignored/relaxed).
  - Mandatory objects (`LSP` and `ERO` in `PCRpt`; `SRP`, `LSP`, and `ERO` in `PCUpd`/`PCInitiate`) MUST set `P=1`. Receiving a mandatory object with `P=0` MUST trigger `PCErr` with `Error-Type=10` (`Reception of an invalid object`), `Error-value=1` (`Reception of an object with P flag not set`).
  - On `R=1` sessions, speakers SHOULD set `P=1` by default unless local policy marks a constraint relaxable or informational.
  - For delegated LSPs, a PCE may override `P` flag intent in `PCUpd`; the PCC MUST reflect the PCE's expectation in `PCRpt` or reject via RFC 8231 Section 5.8.3.
- **I Flag Reporting (Section 3.3)**:
  - In `PCUpd`, the PCE MAY echo an ignored optional object with `I=1` (`I=0` indicates processed). On failure to satisfy `P=1` constraints, `PCUpd` MAY include the failing objects with an empty `ERO`.
  - In `PCRpt` responding to `PCUpd`/`PCInitiate` (i.e., carrying an `SRP` object), the PCC MAY set `I=1` on ignored optional objects (`I` has no meaning without `SRP`). On setup failure for `P=1` objects, `PCRpt` MAY include the failing objects alongside `LSP-ERROR-CODE TLV`.
  - In `PCInitiate`, the `I` flag has no meaning and MUST be set to `0` on transmission and ignored on receipt.

## 3. H909: Unknown Object Handling and Security

- **Unknown/Unsupported Object Rejection (Section 3.4)**: Updates RFC 8231 to mirror RFC 5440: if an unknown or unsupported object arrives with `P=1`, the receiver MUST reject the entire stateful PCEP message and send `PCErr` (`Error-Type="Unknown Object"` or `"Not supported object"`). If `P=0`, the receiver may ignore the object and continue processing.
- **Transport Security (Section 4)**: RECOMMENDED only on authenticated, encrypted sessions within a single administrative domain using PCEPS TLS (RFC 8253) per RFC 9325 (BCP 195).

## 4. Conformance Checklist

1. Negotiate bit 17 (`RELAX`) in `STATEFUL-PCE-CAPABILITY TLV` on both peers before interpreting stateful `P`/`I` flags.
2. Emit `PCErr (Error-Type=10, Error-value=1)` if mandatory objects (`SRP`, `LSP`, `ERO`) arrive with `P=0`.
3. Clear `I=0` on all `PCInitiate` transmissions and ignore `I` on `PCRpt` messages lacking an `SRP` object.
4. Reject entire stateful messages when unknown objects carry `P=1`, while safely skipping unknown objects carrying `P=0`.

## 5. Related Living Specifications

- [`fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) — Surface 6 (`17/17` PM-stack interval rows; `14/14` literal repo paths verified) and Surface 9 statically audited at `e5322563d6b0` (`compiled_by_producer: false`).
- [`patch-series-exchange.md`](../../patch-series-exchange.md) — Flat `r3` producer exchange contract.
