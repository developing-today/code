# Research Supplement: IETF RFC 8840 -- SIP Usage for Trickle ICE

- **Track / Cells**: Track B (`B805-B807`)
- **Batch**: `21513-b608` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - IETF RFC 8840 (January 2021, Standards Track): _A Session Initiation Protocol (SIP) Usage for Incremental Provisioning of Candidates for the Interactive Connectivity Establishment (Trickle ICE)_: https://www.rfc-editor.org/info/rfc8840/

## 1. Role in the ICE Specification Family

While RFC 8838 defines the transport-agnostic Trickle ICE state machine, RFC 8840 specifies the concrete Session Initiation Protocol (SIP) and SDP protocol binding required to carry trickled candidates and end-of-candidates signals inside SIP dialogs without triggering full SDP Offer/Answer renegotiations for every newly discovered candidate.

## 2. Protocol Extensions Registered by RFC 8840

RFC 8840 defines four coordinated protocol elements:

1. **Media Type `application/trickle-ice-sdpfrag` (Section 9 / 12.2)**: A compact SDP fragment format used exclusively as the payload for incremental candidate updates (carrying `ice-ufrag`, `ice-pwd`, `m=`/`a=mid:` stream identifiers, `candidate` lines, and `end-of-candidates` markers). SIP INFO requests carrying trickled candidates MUST set their Content-Type to `application/trickle-ice-sdpfrag`.
2. **SIP Info Package `trickle-ice` (Section 12.3)**: Registers the `trickle-ice` Info Package so SIP User Agents can exchange `application/trickle-ice-sdpfrag` payloads mid-dialog via `SIP INFO` without colliding with Offer/Answer glare rules.
3. **SIP Option Tag `trickle-ice` (Section 12.4)**: Enables SIP endpoints to advertise and require Trickle ICE support in `Supported` / `Require` headers during dialog establishment.
4. **SDP Attribute `end-of-candidates`**: Signals that candidate gathering has finished for a media stream or session, allowing the remote ICE agent to evaluate checklist completion under RFC 8838.

## 3. Interoperability and Session Binding Notes

- **Avoiding Offer/Answer glare**: Transporting incremental candidates in `SIP INFO` (`trickle-ice`) decouples candidate trickling from `INVITE`/`UPDATE` Offer/Answer transactions, eliminating glare collisions when both peers discover server-reflexive or relayed candidates simultaneously.
- **Session correlation**: Including the active `ice-ufrag` and `ice-pwd` inside each `application/trickle-ice-sdpfrag` payload allows receivers to discard stale trickled candidates belonging to a superseded ICE generation after an ICE restart.
