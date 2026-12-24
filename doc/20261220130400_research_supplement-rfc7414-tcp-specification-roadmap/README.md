# Research Supplement: RFC 7414 -- A Roadmap for TCP Specification Documents

- **Batch**: `21513-b444` (`code-producer-seat`)
- **Cells**: `B589-B591` (Track B -- TCP & Transport-Layer RFC Specifications)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [RFC 7414: A Roadmap for Transmission Control Protocol (TCP) Specification Documents](https://www.rfc-editor.org/info/rfc7414/) (M. Duke, R. Braden, W. Eddy, E. Blanton, A. Zimmermann; IETF Informational, February 2015; obsoletes RFC 4614)
  - [RFC 4614: A Roadmap for Transmission Control Protocol (TCP) Specification Documents](https://www.rfc-editor.org/info/rfc4614/) (September 2006; obsoleted by RFC 7414)

## 1. Role in the TCP Specification Ecosystem

Because the Internet's Transmission Control Protocol (TCP) evolved across dozens of RFCs rather than a single monolithic specification, RFC 7414 provides an authoritative, chronologically organized roadmap for TCP implementers and reviewers. Published as an Informational IETF consensus document obsoleting RFC 4614, it classifies TCP RFCs into core interoperability requirements, strongly recommended enhancements, experimental mechanisms, and ubiquitous implementation practices not yet captured in the RFC series.

## 2. Structural Taxonomy of TCP Documents

- **Core Functionality (Section 2)**: The minimal set of base documents governing TCP header parsing, connection state machine, congestion control, and retransmission timeout (RTO) computation that every interoperable implementation must satisfy.
- **Recommended Enhancements (Section 3)**:
  - High-performance extensions (including RFC 7323 updating RFC 1323 for Window Scale, Timestamps, and RTT estimation adjustments).
  - Selective Acknowledgment (SACK)-based loss detection and ACK-clock preservation under tail losses.
  - Spurious loss recovery detection (Section 3.4), including probing with previously unsent data after an RTO to detect spurious timeouts.
  - Path MTU Discovery (Section 3.5), TCP/IP header compression (Section 3.6), and defenses against forged segments and flooding attacks (Section 3.7).
- **Experimental & Optional Extensions (Section 4)**: Congestion control and loss recovery extensions where experimentation is encouraged but wide-scale deployment requires careful evaluation because full consensus on safety is not yet established.

## 3. Verification & Design Takeaways for Spec-Gen

- Transport-layer conformance matrices should separate **Section 2 core interoperability invariants** (mandatory pass) from **Section 3 recommended enhancements** (default-on modern profiles) and **Section 4 experimental options** (opt-in feature flags).
- When citing historical TCP RFCs (e.g., RFC 1323 vs RFC 7323), cross-check RFC 7414's chronological lineage so spec-gen profiles do not encode superseded RTT or SACK rules.
