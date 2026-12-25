# IETF RFC 8859: A Framework for Session Description Protocol (SDP) Attributes When Multiplexing

- **Batch**: `21513-b584` (`Track B`, cells `B775-B777`)
- **Primary References**:
  - IETF RFC 8859 (Proposed Standard, January 2021, Suhas Nandakumar): `https://www.rfc-editor.org/info/rfc8859/`
  - IETF Datatracker (`draft-ietf-mmusic-sdp-mux-attributes-17`): `https://datatracker.ietf.org/doc/draft-ietf-mmusic-sdp-mux-attributes/17/`
  - IANA Session Description Protocol (SDP) Parameters Registry: `https://www.iana.org/assignments/sdp-parameters`

## Scope and Role in WebRTC / BUNDLE Signaling

When multiple SDP media descriptions (`m=` sections) are multiplexed over a single transport 5-tuple using SDP BUNDLE (`RFC 8843`), attributes that were originally specified assuming one transport per `m=` line can conflict or become ambiguous. RFC 8859 establishes the normative framework and IANA registry column (**Mux Category**) classifying how every existing and newly registered SDP attribute behaves under transport-level multiplexing.

## Normative Multiplexing Categories

RFC 8859 defines nine normative multiplexing categories independent of informal semantic groupings:

| Mux Category       | Normative Semantics Under Multiplexing                                                                                                                                   | Representative SDP Attributes                                                                   |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| `NORMAL`           | Attributes may be specified independently per bundled `m=` section and retain their original semantics without transport conflict.                                       | `sendrecv`, `sendonly`, `recvonly`, `inactive`, `label`, `quality`, `orient`, `lang`, `sdplang` |
| `CAUTION`          | Multiplexing with these attributes is not advisable because shared transport can cause incorrect protocol behavior (e.g., connection-oriented DCCP on a single 5-tuple). | `dccp-service-code`, `3GPP-SRTP-Config`, `aal2CPS`                                              |
| `IDENTICAL`        | Attribute and its associated value (if any) MUST be identical across all bundled `m=` descriptions (explicitly or via RFC 8843 implicit application rules).              | `rtcp-mux`, `rtcp-mux-only`, `tls-id`, `3ge2ae`                                                 |
| `TRANSPORT`        | Attribute applies to the shared bundled transport; only the transport-bearing `m=` section's value governs the multiplexed flow.                                         | `altc` (and BUNDLE transport attributes)                                                        |
| `SUM`              | Numeric or resource-budget attributes whose effective value across the multiplexed transport is the sum of per-`m=` values.                                              | Bandwidth/resource-summable attributes per spec                                                 |
| `INHERIT`          | Attribute derives its multiplexing category from another attribute it references or modifies.                                                                            | `acap` (`RFC 5939` capability attributes)                                                       |
| `IDENTICAL-PER-PT` | Attribute value MUST be identical whenever the same RTP Payload Type (PT) is reused across bundled `m=` sections.                                                        | `rtpmap`, `fmtp`, `ptime`, `maxptime`, `framerate`                                              |
| `SPECIAL`          | Attribute requires custom specification-defined multiplexing rules that do not fit the standard categories.                                                              | `acfg` (`RFC 5939`)                                                                             |
| `TBD`              | Multiplexing behavior has not yet been analyzed; implementers must not assume safe multiplexing without explicit specification.                                          | `accept-types`, `accept-wrapped-types`, `3gpp.iut.replication`                                  |

## Interaction with RFC 8843 (SDP BUNDLE) and IANA Governance

1. **Implicit Application**: RFC 8859 notes that while `IDENTICAL` attributes must hold uniformly across all bundled `m=` descriptions, `RFC 8843` defines cases where an attribute need not be repeated verbatim on every `m=` line and is implicitly applied to the bundle.
2. **Payload-Type Alignment (`IDENTICAL-PER-PT`)**: For codec-bound attributes (`rtpmap`, `fmtp`, `ptime`, `maxptime`, `framerate`), two bundled `m=` descriptions sharing a payload type number must declare identical codec configurations so demultiplexing remains unambiguous.
3. **Registry Enforcement**: The IANA `sdp-parameters` registry tracks `Usage Level` (`session`, `media`, `dcsa`) alongside `Mux Category` for every registered attribute, requiring new SDP attribute specifications to declare their multiplexing category up front.

## Implementation Takeaways

Signaling parsers and SDP validators implementing BUNDLE should treat the IANA Mux Category table as a normative policy matrix: reject or downgrade offers with mismatched `IDENTICAL` attributes or conflicting `IDENTICAL-PER-PT` codec mappings, and avoid multiplexing `CAUTION` or `TBD` attributes without explicit bilateral extension support.
