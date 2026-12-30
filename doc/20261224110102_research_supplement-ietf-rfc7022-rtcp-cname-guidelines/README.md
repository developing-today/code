# IETF RFC 7022: Guidelines for Choosing RTCP Canonical Names (CNAMEs)

- **Batch / Cell**: `21513-b629` / Track B (`B832-B834`)
- **Primary Source**: [RFC 7022 -- Guidelines for Choosing RTP Control Protocol (RTCP) Canonical Names (CNAMEs)](https://www.rfc-editor.org/info/rfc7022/)
- **Metadata**: Standards Track, published September 2013; Authors: A. Begen, C. Perkins, D. Wing, E. Rescorla; Obsoletes RFC 6222; Updates RFC 3550
- **Scope**: Additive research supplement (`Refs #21513`, `Refs #18437`, `Refs #20785`)

## 1. Motivation: Why Legacy RFC 3550 CNAMEs Failed

In RTP (RFC 3550), the RTCP SDES `CNAME` item binds multiple Synchronization Sources (SSRCs) from the same endpoint across related RTP sessions (for example, synchronizing audio and video streams for lip-sync). Legacy RFC 3550 recommended forming `user@host` strings using local usernames and IPv4 addresses or hostnames.

In modern deployments, that legacy guidance breaks down in two ways:

1. **NAT and Private Address Collisions**: Hosts behind NATs frequently share identical RFC 1918 addresses (`192.168.1.2`), causing distinct endpoints in a multiparty conference to collide on the same `CNAME`.
2. **Privacy and Cross-Session Tracking**: Static, long-lived `user@host` or hardware-derived identifiers (such as MAC-derived values from RFC 6222) allow passive observers or remote peers to correlate a user across unrelated calls and networks.

## 2. Short-Term Persistent vs. Long-Term Persistent CNAMEs

RFC 7022 obsoletes RFC 6222 and standardizes two primary classes of RTCP CNAMEs, strongly favoring **short-term persistent CNAMEs** for privacy-sensitive applications such as WebRTC (RFC 8834) and CLUE (RFC 8849):

| CNAME Class               | Lifetime                                                                                                                           | Primary Use Case                                                                              | Privacy Property                                                        |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| **Short-Term Persistent** | Constant across all RTP sessions belonging to the same synchronization context / call; regenerated for each new session or context | WebRTC, CLUE, conferencing, general RTP endpoints                                             | Untraceable across unrelated calls; prevents long-term user correlation |
| **Long-Term Persistent**  | Stable across sessions on a fixed host                                                                                             | Managed enterprise or broadcast infrastructure requiring stable identity across reconnections | Must avoid leaking private PII or colliding RFC 1918 addresses          |

## 3. Generation Requirements and Cryptographic Hygiene

- **Cryptographically Random Short-Term CNAMEs**: RFC 7022 directs endpoints generating short-term persistent CNAMEs to produce at least 96 bits of output from a cryptographically secure pseudorandom number generator (CSPRNG), encoded (for example via Base64) into a compact ASCII string without a `user@` prefix.
- **Immutability Within a Session**: Per RFC 3550, an endpoint's RTCP CNAME MUST remain fixed for the lifetime of an RTP session and MUST be identical across all streams sharing a synchronization context (even if an SSRC changes due to collision).
- **Avoid IPv4 Literals**: Using numeric IPv4 addresses as the host part of a CNAME is explicitly NOT RECOMMENDED.

## 4. Verification Checklist

- Confirm WebRTC/RTP endpoints generate fresh CSPRNG-backed short-term persistent CNAMEs per call/synchronization context rather than reusing a static device ID or `user@ip` string.
- Verify audio and video SSRCs belonging to the same synchronization context share the exact same CNAME value.
- Confirm CNAME strings remain strictly within the 255-octet RTCP SDES item length limit and omit unrequested PII.

## 5. References

- [RFC 7022 -- Guidelines for Choosing RTCP Canonical Names (CNAMEs)](https://www.rfc-editor.org/info/rfc7022/)
- [RFC 8834 -- Media Transport and Use of RTP in WebRTC](https://www.rfc-editor.org/info/rfc8834/)
