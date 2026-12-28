# RFC 9515: Revision to Registration Procedures for Multiple BMP Registries

- **RFC**: [RFC 9515](https://www.rfc-editor.org/info/rfc9515/)
- **Title**: Revision to Registration Procedures for Multiple BMP Registries
- **Published**: December 2023
- **Status**: Proposed Standard (Updates RFC 7854)
- **Stream / Working Group**: IETF / Global Routing Operations (GROW) Working Group (Operations and Management Area)
- **Author**: J. Scudder
- **DOI**: `10.17487/RFC9515`

## 1. Scope and Motivation

RFC 7854 ("BGP Monitoring Protocol (BMP)") established multiple IANA registries that partitioned code points into a `Standards Action` range and a `32768-65530` range governed by `Specification Required` (RFC 8126). Operational experience showed two practical problems:

1. In practice, `Specification Required` created nearly as high a registration barrier as `Standards Action` because RFC publication is commonly treated as the default way to satisfy it.
2. High registration friction encourages implementers and operators to deploy unregistered code points ("code point squatting"), increasing the risk of interoperability collisions across BMP implementations.

RFC 9515 updates RFC 7854 by lowering the registration bar for the `32768-65530` range in six BMP registries from `Specification Required` to `First Come First Served` (RFC 8126).

## 2. Revised IANA BMP Registries

Within the IANA `BGP Monitoring Protocol (BMP) Parameters` registry group, the following six registries have their `32768-65530` range revised from `Specification Required` to `First Come First Served`:

| Registry Name                                 | Affected Range | Previous Policy        | New Policy (RFC 9515)   |
| --------------------------------------------- | -------------- | ---------------------- | ----------------------- |
| `BMP Statistics Types`                        | `32768-65530`  | Specification Required | First Come First Served |
| `BMP Initiation and Peer Up Information TLVs` | `32768-65530`  | Specification Required | First Come First Served |
| `BMP Termination Message TLVs`                | `32768-65530`  | Specification Required | First Come First Served |
| `BMP Termination Message Reason Codes`        | `32768-65530`  | Specification Required | First Come First Served |
| `BMP Route Mirroring TLVs`                    | `32768-65530`  | Specification Required | First Come First Served |
| `BMP Route Mirroring Information Codes`       | `32768-65530`  | Specification Required | First Come First Served |

All other ranges (including the `Standards Action` ranges and reserved/experimental values defined in RFC 7854) remain unchanged.

## 3. Security Considerations

Changing the IANA registration policy for these BMP ranges from `Specification Required` to `First Come First Served` does not alter the wire protocol or the underlying security properties and threat model of BMP defined in RFC 7854.

## 4. References

- [RFC 9515](https://www.rfc-editor.org/info/rfc9515/): Revision to Registration Procedures for Multiple BMP Registries
- RFC 7854: BGP Monitoring Protocol (BMP)
- RFC 8126: Guidelines for Writing an IANA Considerations Section in RFCs
