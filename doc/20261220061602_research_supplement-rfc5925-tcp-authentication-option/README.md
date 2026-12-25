# Research Supplement: RFC 5925 -- The TCP Authentication Option (TCP-AO)

- **Batch / Track**: `21513-b446` / Track B (`B592-B594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Touch, A. Mankin, R. Bonica, _The TCP Authentication Option_, RFC 5925 (Proposed Standard, June 2010), `https://www.rfc-editor.org/info/rfc5925/` (text: `https://www.rfc-editor.org/rfc/rfc5925.txt`)

## 1. Purpose and Wire Format

RFC 5925 specifies the TCP Authentication Option (TCP-AO) to replace the legacy TCP MD5 Signature Option (RFC 2385) with stronger message authentication algorithms, per-connection traffic key derivation, and coordinated in-band key rollover for long-lived TCP sessions (such as BGP).

- **Option Kind**: `29`
- **Length**: `>= 4` bytes (consistent with the overall TCP header length)
- **KeyID (1 byte)**: Identifies the sender's Master Key Tuple (MKT) via its `SendID`, telling the receiver which traffic key to use when verifying the segment.
- **RNextKeyID (1 byte)**: Signals the receiver's preferred incoming MKT (`RecvID`) to coordinate hitless key rollover. `RNextKeyID` carries no cryptographic properties of its own.
- **MAC (variable length)**: Message Authentication Code computed over the pseudo-header, TCP header, selected options, and payload using algorithms and KDFs defined in RFC 5926.

## 2. Master Key Tuples (MKTs) and Key Derivation

- **Master Key Tuples**: Each MKT binds a connection identifier (local/remote addresses and ports, with optional wildcards), `SendID`, `RecvID`, master key, KDF, MAC algorithm, and option-coverage flag.
- **Traffic Keys**: Per-connection traffic keys are derived from the MKT via a Key Derivation Function (KDF) incorporating connection parameters and initial sequence numbers (ISNs), preventing replay across distinct connections that share a master key.
- **Immutability During Connection**: MKT parameters must not be mutated in place for an active connection; key rotation is performed by installing a new MKT and coordinating transition through `KeyID` and `RNextKeyID`.

## 3. MAC Coverage and Strict Validation Rules

- **Zeroed Fields During MAC Computation**: Both the TCP checksum field and the TCP-AO MAC field are set to zero while computing the MAC (the TCP-AO Kind, Length, `KeyID`, and `RNextKeyID` bytes remain included).
- **Option Coverage Flag**: The MKT specifies whether other TCP options are covered by the MAC (excluding the TCP-AO MAC bytes themselves); disabling option coverage permits middleboxes to modify options while still authenticating the core header and payload.
- **Mutual Exclusion with TCP MD5**: TCP-AO and TCP MD5 are mutually exclusive on the same connection. If both options appear in the same segment, the segment must be silently discarded.
- **Single Option Limit**: At most one TCP-AO option may appear per TCP segment; segments carrying multiple TCP-AO options must be silently discarded.

## 4. Specification and Implementation Relevance

- **State-Machine Hygiene**: Implementers must track `Current_key` and `RNext_key` per connection and maintain Sequence Number Extensions (SNEs) so 32-bit sequence wraparound does not break MAC verification or allow replay on high-throughput links.
- **Silent Discard Discipline**: Authentication failures, duplicate TCP-AO options, or TCP-AO/MD5 collisions must silently drop segments without emitting TCP RSTs that could leak oracle information or enable reset attacks.
