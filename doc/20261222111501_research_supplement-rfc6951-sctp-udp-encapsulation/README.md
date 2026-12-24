# Research Supplement: RFC 6951 -- UDP Encapsulation of SCTP Packets

- **Track / Cells**: Track B (`B712-B714`)
- **Batch**: `21513-b536` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: M. Tuexen and R. Stewart, "UDP Encapsulation of Stream Control Transmission Protocol (SCTP) Packets for End-Host to End-Host Communication", IETF RFC 6951, May 2013 (`https://www.rfc-editor.org/rfc/rfc6951`, `https://datatracker.ietf.org/doc/html/rfc6951`)

## 1. Executive Summary

RFC 6951 defines a standardized mechanism for encapsulating SCTP packets inside UDP datagrams so SCTP associations can traverse legacy NAT devices, firewalls, and user-space stacks (such as WebRTC data channels) that drop or fail to translate raw IP protocol 132 packets. Encapsulation places the complete SCTP packet -- common header (including CRC32c checksum) plus all chunks -- directly as the UDP payload, using IANA-assigned UDP port **9899** as the default well-known encapsulation port.

## 2. Encapsulation Format and Checksum Semantics

```
+-------------------+-------------------+-------------------+-------------------+
|   IPv4 / IPv6     |    UDP Header     | SCTP Common Hdr   |   SCTP Chunks     |
|   Header          |   (8 bytes)       |   (12 bytes)      |   (variable)      |
+-------------------+-------------------+-------------------+-------------------+
```

- **UDP Ports**: Each endpoint configures a local UDP encapsulation port (default `9899`) and tracks a remote UDP encapsulation port per destination transport address (allowing multi-homed paths to use distinct remote UDP ports, e.g., behind different NATs).
- **SCTP CRC32c preserved**: The SCTP common header checksum (CRC32c) is still computed over the SCTP packet unchanged.
- **UDP checksum rules**:
  - Over **IPv4**, the sender MAY set the UDP checksum to zero (`0x0000`) because SCTP's CRC32c already protects the SCTP header and payload (though non-zero UDP checksums are permitted).
  - Over **IPv6**, RFC 6951 requires a non-zero UDP checksum per RFC 2460 (unless explicitly permitted by subsequent zero-checksum tunnel rules such as RFC 6935/6936 in controlled environments).
- **No SCTP-level NAT rewriting**: Because the SCTP source and destination ports remain inside the encrypted/checksummed payload, middleboxes rewrite only the outer IP/UDP 4-tuple. If a NAT rebinds the outer UDP source port, the receiver updates the peer's remote UDP encapsulation port upon receiving a valid packet matching the association's Verification Tag.

## 3. Path MTU, ICMP, and Socket API Implications

- **Path MTU reduction**: Adding an 8-byte UDP header reduces the effective SCTP Path MTU by 8 bytes per encapsulated path. Implementations MUST account for this overhead during PMTUD (RFC 4821 / RFC 8899) and fragmentation sizing.
- **ICMP handling**: Received ICMP Packet Too Big / Fragmentation Needed messages carry the outer IP + UDP header plus the beginning of the SCTP common header. Receivers MUST parse past the 8-byte UDP header to inspect the SCTP Verification Tag and ports before adjusting path state, defending against blind off-path ICMP spoofing.
- **Local port multiplexing**: All SCTP associations on a host can share a single local UDP encapsulation port (`9899`), demultiplexing incoming datagrams by the inner SCTP ports and Verification Tag.
- **Socket API (`SCTP_REMOTE_UDP_ENCAPS_PORT`)**: RFC 6951 defines the `SCTP_REMOTE_UDP_ENCAPS_PORT` socket option (`struct sctp_udpencaps`) to configure or disable (`port = 0`) UDP encapsulation per peer address or association.

## 4. Relevance to Peer-to-Peer and WebRTC Transport Stacks

- **WebRTC Data Channels (RFC 8261 / RFC 8831)**: WebRTC encapsulates SCTP over DTLS over UDP, building directly on the user-space SCTP-over-UDP architecture popularized alongside RFC 6951.
- **NAT Traversal**: Allows stateful NATs that only understand TCP/UDP 5-tuples to forward SCTP heartbeats and data packets without requiring SCTP-aware ALGs, provided heartbeat intervals stay below NAT UDP mapping timeouts (typically 30 seconds).

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 6951 URLs resolve and protocol details match the IETF specification.
